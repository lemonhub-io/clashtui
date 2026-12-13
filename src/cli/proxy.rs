use std::ffi::OsString;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr, TcpStream};
use std::os::unix::process::CommandExt;
use std::process::Command;
use std::time::Duration;

use anyhow::{Context, ensure};

use crate::{
    config::{CONFIG, CoreType},
    network::gate,
};

#[derive(clap::Subcommand)]
#[cfg_attr(debug_assertions, derive(Debug))]
pub(crate) enum ProxyCommand {
    /// set proxy variables for this program and its children
    Run {
        #[arg(last = true, required = true, value_name = "COMMAND")]
        command: Vec<OsString>,
    },
    #[command(hide = true)]
    Brave {
        #[arg(last = true, required = true, value_name = "COMMAND")]
        command: Vec<OsString>,
    },
    #[command(hide = true)]
    Gate {
        listen: SocketAddr,
        upstream: SocketAddr,
    },
}

pub(crate) fn run(command: Vec<OsString>) -> anyhow::Result<()> {
    let endpoint = proxy_endpoint()?;
    let mut child = Command::new(&command[0]);
    child.args(&command[1..]);
    set_proxy_env(&mut child, endpoint);
    Err(child.exec()).with_context(|| format!("Could not start {}", command[0].to_string_lossy()))
}

pub(crate) fn set_proxy_env(child: &mut Command, endpoint: SocketAddr) {
    let proxy = format!("http://{endpoint}");
    for key in [
        "http_proxy",
        "https_proxy",
        "all_proxy",
        "HTTP_PROXY",
        "HTTPS_PROXY",
        "ALL_PROXY",
    ] {
        child.env(key, &proxy);
    }
    let mut bypass = std::env::var("no_proxy")
        .or_else(|_| std::env::var("NO_PROXY"))
        .unwrap_or_default();
    if !bypass.is_empty() {
        bypass.push(',');
    }
    bypass.push_str("localhost,127.0.0.1,::1");
    child.env("no_proxy", &bypass).env("NO_PROXY", bypass);
}

pub(crate) fn proxy_endpoint() -> anyhow::Result<SocketAddr> {
    let core = CONFIG.core_type();
    let config_path = match core {
        CoreType::Mihomo => &CONFIG.cfg_file.mihomo.core.config_path,
        CoreType::Singbox => &CONFIG.cfg_file.singbox.core.config_path,
    };
    published_endpoint(core, std::path::Path::new(config_path))
}

pub(crate) fn published_endpoint(
    core: CoreType,
    path: &std::path::Path,
) -> anyhow::Result<SocketAddr> {
    let upstream = endpoint_for_config(core, path)?;
    ensure!(
        TcpStream::connect_timeout(&upstream, Duration::from_secs(1)).is_ok(),
        "{core} is not listening on {upstream}. Start the core in LemonRoute."
    );
    match core {
        CoreType::Mihomo => gate::ensure(upstream),
        CoreType::Singbox => Ok(upstream),
    }
}

pub(crate) fn endpoint_for_config(
    core: CoreType,
    path: &std::path::Path,
) -> anyhow::Result<SocketAddr> {
    let config = std::fs::read_to_string(path)
        .with_context(|| format!("Could not read {core} configuration at {}", path.display()))?;
    match core {
        CoreType::Mihomo => {
            #[derive(serde::Deserialize)]
            #[serde(rename_all = "kebab-case")]
            struct Ports {
                mixed_port: Option<u16>,
                port: Option<u16>,
            }
            let ports: Ports =
                serde_yml::from_str(&config).context("Invalid Mihomo configuration")?;
            ports
                .mixed_port
                .filter(|port| *port != 0)
                .or_else(|| ports.port.filter(|port| *port != 0))
                .map(|port| SocketAddr::from((Ipv4Addr::LOCALHOST, port)))
        }
        CoreType::Singbox => {
            let config: serde_json::Value =
                serde_json::from_str(&config).context("Invalid sing-box configuration")?;
            config["inbounds"].as_array().and_then(|inbounds| {
                inbounds.iter().find_map(|inbound| {
                    if !matches!(inbound["type"].as_str(), Some("mixed" | "http")) {
                        return None;
                    }
                    let port = u16::try_from(inbound["listen_port"].as_u64()?).ok()?;
                    let ip = match inbound["listen"].as_str()?.parse::<IpAddr>().ok()? {
                        IpAddr::V4(ip) if ip.is_unspecified() => Ipv4Addr::LOCALHOST.into(),
                        IpAddr::V6(ip) if ip.is_unspecified() => Ipv6Addr::LOCALHOST.into(),
                        ip if ip.is_loopback() => ip,
                        _ => return None,
                    };
                    (port != 0).then(|| SocketAddr::new(ip, port))
                })
            })
        }
    }
    .with_context(|| format!("{core} needs a local HTTP or mixed inbound"))
}
