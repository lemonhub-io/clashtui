use super::state_dir;
use anyhow::{Context, Result, bail};
use std::{
    fs,
    io::{self, Read, Write},
    net::{Ipv4Addr, Shutdown, SocketAddr, TcpListener, TcpStream},
    os::unix::process::CommandExt,
    process::Command,
    sync::{Arc, Condvar, Mutex},
    thread,
    time::Duration,
};

// Queue browser connection attempts to avoid a burst of AnyTLS dials. Mihomo
// acknowledges CONNECT before dialing, so keep the slot until tunneled data
// arrives. Bound the wait for destinations that send no data during setup.
const SLOTS: usize = 1;
const SETUP_TIMEOUT: Duration = Duration::from_secs(6);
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
    let mut permit = Some(slots.acquire());
    let mut remote = TcpStream::connect_timeout(&upstream, Duration::from_secs(5))?;
    client.set_nodelay(true).ok();
    remote.set_nodelay(true).ok();
    remote.write_all(&header)?;
    if header.starts_with(b"CONNECT ") {
        let response = read_header(&mut remote)?;
        client.write_all(&response)?;
        let status = response.split(|&byte| byte == b' ').nth(1);
        if !matches!(status, Some([b'2', b'0'..=b'9', b'0'..=b'9'])) {
            drop(permit.take());
        }
    }
    splice(client, remote, permit)
}

fn splice(mut client: TcpStream, mut remote: TcpStream, permit: Option<Permit>) -> io::Result<()> {
    let mut from_client = client.try_clone()?;
    let mut to_remote = remote.try_clone()?;
    let copied = thread::spawn(move || {
        let how = if io::copy(&mut from_client, &mut to_remote).is_ok() {
            Shutdown::Write
        } else {
            Shutdown::Both
        };
        to_remote.shutdown(how).ok();
    });
    let result = (|| {
        if let Some(permit) = permit {
            remote.set_read_timeout(Some(SETUP_TIMEOUT))?;
            let first_byte = remote.peek(&mut [0]);
            drop(permit);
            remote.set_read_timeout(None)?;
            match first_byte {
                Ok(_) => {}
                Err(error)
                    if matches!(
                        error.kind(),
                        io::ErrorKind::TimedOut | io::ErrorKind::WouldBlock
                    ) => {}
                Err(error) => return Err(error),
            }
        }
        io::copy(&mut remote, &mut client).map(|_| ())
    })();
    if result.is_err() {
        remote.shutdown(Shutdown::Both).ok();
        client.shutdown(Shutdown::Both).ok();
    } else {
        client.shutdown(Shutdown::Write).ok();
    }
    copied.join().ok();
    result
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

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc;

    #[test]
    fn connect_acknowledgment_does_not_release_the_dial_slot() -> io::Result<()> {
        let gate = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
        let core = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
        let upstream = core.local_addr()?;
        let slots = Arc::new(Slots::new());
        let timeout = Some(Duration::from_secs(2));
        let request = b"CONNECT example.test:443 HTTP/1.1\r\n\r\n";
        let acknowledgment = b"HTTP/1.1 200 Connection established\r\n\r\n";

        let first_slots = Arc::clone(&slots);
        let mut first_browser = TcpStream::connect(gate.local_addr()?)?;
        let (first_client, _) = gate.accept()?;
        let first_relay = thread::spawn(move || forward(first_client, upstream, first_slots));
        first_browser.write_all(request)?;
        let (mut first_core, _) = core.accept()?;
        assert_eq!(read_header(&mut first_core)?, request);
        first_core.write_all(acknowledgment)?;
        assert_eq!(read_header(&mut first_browser)?, acknowledgment);

        let mut second_browser = TcpStream::connect(gate.local_addr()?)?;
        let (second_client, _) = gate.accept()?;
        let second_relay = thread::spawn(move || forward(second_client, upstream, slots));
        second_browser.write_all(request)?;

        first_browser.write_all(b"C")?;
        first_core.set_read_timeout(timeout)?;
        let mut byte = [0];
        first_core.read_exact(&mut byte)?;
        assert_eq!(byte, [b'C']);

        let (accepted, pending) = mpsc::channel();
        thread::spawn(move || accepted.send(core.accept()).ok());
        assert!(matches!(
            pending.recv_timeout(Duration::from_millis(200)),
            Err(mpsc::RecvTimeoutError::Timeout)
        ));

        first_core.write_all(b"S")?;
        first_browser.set_read_timeout(timeout)?;
        first_browser.read_exact(&mut byte)?;
        assert_eq!(byte, [b'S']);
        let (mut second_core, _) = pending
            .recv_timeout(Duration::from_secs(2))
            .expect("the second dial should start while the first tunnel is still open")?;
        assert_eq!(read_header(&mut second_core)?, request);
        second_core.write_all(acknowledgment)?;
        assert_eq!(read_header(&mut second_browser)?, acknowledgment);

        drop((first_browser, first_core, second_browser, second_core));
        first_relay.join().unwrap()?;
        second_relay.join().unwrap()?;
        Ok(())
    }
}
