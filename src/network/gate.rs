use super::state_dir;
use anyhow::{Context, Result, bail};
use std::{
    fs,
    io::{self, Read, Write},
    net::{Ipv4Addr, SocketAddr, TcpListener, TcpStream},
    os::unix::process::CommandExt,
    process::Command,
    sync::{Arc, Condvar, Mutex},
    thread,
    time::Duration,
};

// AnyTLS keeps one TLS session per in-flight stream, and Mihomo cancels that
// dial after five seconds. A browser opens dozens of streams at once, so some
// sessions never finish and Chromium reports a reset handshake. This gate holds
// the extra handshakes locally and lets the core start one dial at a time. The
// slot ends when the core answers, so an open tunnel does not block the next site.
const SLOTS: usize = 1;
const LISTEN_PORT: u16 = 7892;

pub(crate) fn ensure(upstream: SocketAddr) -> Result<SocketAddr> {
    let listen = SocketAddr::from((Ipv4Addr::LOCALHOST, LISTEN_PORT));
    if upstream == listen {
        bail!("The proxy gate cannot forward to itself");
    }
    if probe(listen) {
        return Ok(listen);
    }
    let mut child = Command::new(std::env::current_exe().context("Missing LemonRoute executable")?);
    child
        .arg("proxy")
        .arg("gate")
        .arg(listen.to_string())
        .arg(upstream.to_string())
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null());
    unsafe {
        child.pre_exec(|| {
            if libc::setsid() == -1 {
                return Err(io::Error::last_os_error());
            }
            Ok(())
        });
    }
    child.spawn().context("Could not start the proxy gate")?;
    for _ in 0..40 {
        if probe(listen) {
            return Ok(listen);
        }
        thread::sleep(Duration::from_millis(50));
    }
    bail!("The proxy gate did not become ready")
}

pub(crate) fn stop() {
    let Ok(path) = state_dir().map(|dir| dir.join("proxy-gate.pid")) else {
        return;
    };
    let Ok(text) = fs::read_to_string(&path) else {
        return;
    };
    let Ok(pid) = text.trim().parse::<i32>() else {
        return;
    };
    let command = fs::read(format!("/proc/{pid}/cmdline")).unwrap_or_default();
    if command.windows(5).any(|part| part == b"proxy")
        && command.windows(4).any(|part| part == b"gate")
    {
        unsafe { libc::kill(pid, libc::SIGTERM) };
    }
    let _ = fs::remove_file(path);
}

pub(crate) fn serve(listen: SocketAddr, upstream: SocketAddr) -> Result<()> {
    let listener =
        TcpListener::bind(listen).with_context(|| format!("Could not listen on {listen}"))?;
    fs::write(
        state_dir()?.join("proxy-gate.pid"),
        std::process::id().to_string(),
    )?;
    let slots = Arc::new(Slots::new());
    for stream in listener.incoming() {
        let Ok(stream) = stream else { continue };
        if !stream.peer_addr().is_ok_and(|peer| peer.ip().is_loopback()) {
            continue;
        }
        let slots = Arc::clone(&slots);
        thread::spawn(move || {
            let _ = forward(stream, upstream, slots);
        });
    }
    Ok(())
}

fn probe(address: SocketAddr) -> bool {
    TcpStream::connect_timeout(&address, Duration::from_millis(200)).is_ok()
}

fn forward(mut client: TcpStream, upstream: SocketAddr, slots: Arc<Slots>) -> io::Result<()> {
    let header = read_header(&mut client)?;
    let permit = slots.acquire();
    let mut remote = TcpStream::connect_timeout(&upstream, Duration::from_secs(5))?;
    client.set_nodelay(true).ok();
    remote.set_nodelay(true).ok();
    remote.write_all(&header)?;
    let response = read_header(&mut remote)?;
    client.write_all(&response)?;
    drop(permit);
    splice(client, remote)
}

fn splice(mut client: TcpStream, mut remote: TcpStream) -> io::Result<()> {
    let mut from_client = client.try_clone()?;
    let mut to_remote = remote.try_clone()?;
    let copied = thread::spawn(move || {
        io::copy(&mut from_client, &mut to_remote).ok();
        to_remote.shutdown(std::net::Shutdown::Write).ok();
    });
    io::copy(&mut remote, &mut client).ok();
    client.shutdown(std::net::Shutdown::Write).ok();
    copied.join().ok();
    Ok(())
}

fn read_header(stream: &mut TcpStream) -> io::Result<Vec<u8>> {
    stream.set_read_timeout(Some(Duration::from_secs(10)))?;
    let mut header = Vec::new();
    let mut byte = [0; 1];
    while header.len() < 65_536 {
        if stream.read(&mut byte)? == 0 {
            break;
        }
        header.push(byte[0]);
        if header.ends_with(b"\r\n\r\n") {
            stream.set_read_timeout(None)?;
            return Ok(header);
        }
    }
    Err(io::Error::new(
        io::ErrorKind::InvalidData,
        "proxy request is incomplete",
    ))
}

struct Slots {
    used: Mutex<usize>,
    ready: Condvar,
}

impl Slots {
    fn new() -> Self {
        Self {
            used: Mutex::new(0),
            ready: Condvar::new(),
        }
    }

    fn acquire(self: &Arc<Self>) -> Permit {
        let mut used = self.used.lock().unwrap();
        while *used == SLOTS {
            used = self.ready.wait(used).unwrap();
        }
        *used += 1;
        Permit(Arc::clone(self))
    }
}

struct Permit(Arc<Slots>);

impl Drop for Permit {
    fn drop(&mut self) {
        let mut used = self.0.used.lock().unwrap();
        *used -= 1;
        self.0.ready.notify_one();
    }
}
