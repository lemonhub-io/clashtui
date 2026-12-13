use super::{home, state_dir};
use crate::{
    config::{CoreType, write_atomic},
    service,
};
use anyhow::{Context, Result, bail, ensure};
use std::{
    io::Write,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    thread,
    time::Duration,
};

const DEVICE: &str = "lemonroute0";

pub(crate) fn unit() -> String {
    format!("lemonroute-tun@{}.service", unsafe { libc::getuid() })
}

fn launch_request() -> Result<PathBuf> {
    Ok(state_dir()?.join("tun-launch"))
}

pub(crate) fn state(core: CoreType) -> Option<String> {
    let (requested, _) = requested_config().ok()?;
    if requested != core {
        return None;
    }
    let result = Command::new("systemctl")
        .args(["is-active", "--", &unit()])
        .output()
        .ok()?;
    let state = String::from_utf8_lossy(&result.stdout);
    match state.trim() {
        "active" | "activating" | "reloading" | "deactivating" => Some(state.trim().to_owned()),
        _ => None,
    }
}

pub(crate) fn requested_config() -> Result<(CoreType, PathBuf)> {
    let request = std::fs::read_to_string(launch_request()?)?;
    let (core, brand) = request
        .trim()
        .split_once(' ')
        .context("Invalid TUN launch request")?;
    let core = match core {
        "mihomo" => CoreType::Mihomo,
        "sing-box" => CoreType::Singbox,
        _ => bail!("Invalid TUN core"),
    };
    ensure!(
        matches!(brand, "lemonroute" | "clashtui"),
        "Invalid TUN directory"
    );
    let directory = home()?
        .join(".local")
        .join(brand)
        .join(core.to_string())
        .join("config");
    Ok((core, directory.join(overlay_file(core))))
}

fn overlay_file(core: CoreType) -> &'static str {
    match core {
        CoreType::Mihomo => ".lemonroute-tun.yaml",
        CoreType::Singbox => ".lemonroute-tun.json",
    }
}

pub(crate) fn prepare(core: CoreType, source: &Path) -> Result<PathBuf> {
    let directory = source
        .parent()
        .context("Missing core configuration directory")?;
    let destination = directory.join(overlay_file(core));
    let input = std::fs::File::open(source)?;
    let content = match core {
        CoreType::Mihomo => {
            use serde_yml::{Mapping, Value, to_value};
            let mut config: Mapping = serde_yml::from_reader(input)?;
            let tun = config
                .entry("tun".into())
                .or_insert_with(|| Value::Mapping(Mapping::new()))
                .as_mapping_mut()
                .context("Invalid Mihomo TUN settings")?;
            tun.insert("enable".into(), true.into());
            tun.insert("device".into(), DEVICE.into());
            tun.insert("auto-route".into(), true.into());
            tun.entry("auto-detect-interface".into())
                .or_insert(true.into());
            tun.entry("stack".into()).or_insert("system".into());
            if let Some(dns) = config.get("dns").and_then(Value::as_mapping)
                && dns.get("enable").and_then(Value::as_bool) == Some(true)
            {
                config
                    .get_mut("tun")
                    .and_then(Value::as_mapping_mut)
                    .unwrap()
                    .entry("dns-hijack".into())
                    .or_insert(to_value(["any:53"])?);
            }
            serde_yml::to_string(&config)?.into_bytes()
        }
        CoreType::Singbox => {
            use serde_json::{Value, json};
            let mut config: Value = serde_json::from_reader(input)?;
            let root = config
                .as_object_mut()
                .context("Invalid sing-box configuration")?;
            let inbounds = root
                .entry("inbounds")
                .or_insert_with(|| json!([]))
                .as_array_mut()
                .context("Invalid sing-box inbounds")?;
            if let Some(existing) = inbounds.iter_mut().find(|inbound| inbound["type"] == "tun") {
                existing["interface_name"] = json!(DEVICE);
                existing["auto_route"] = json!(true);
            } else {
                inbounds.push(json!({
                    "type": "tun", "tag": "lemonroute-tun", "interface_name": DEVICE,
                    "address": ["172.19.0.1/30", "fdfe:dcba:9876::1/126"],
                    "auto_route": true, "stack": "system",
                }));
            }
            let route = root
                .entry("route")
                .or_insert_with(|| json!({}))
                .as_object_mut()
                .context("Invalid sing-box routing configuration")?;
            if !route.contains_key("default_interface") {
                route.insert("auto_detect_interface".into(), json!(true));
            }
            serde_json::to_vec_pretty(&config)?
        }
    };
    write_atomic(&destination, |mut file| Ok(file.write_all(&content)?))?;
    service::check_configuration(core, &destination)?;
    Ok(destination)
}

pub(crate) fn admin(action: &str) -> Result<()> {
    let status = Command::new("/usr/bin/pkexec")
        .args(["/usr/lib/lemonroute/tun-service", action])
        .stdin(Stdio::null())
        .status()
        .context("无法启动系统授权")?;
    match status.code() {
        Some(0) => Ok(()),
        Some(126) => bail!("已取消 TUN 授权"),
        Some(127) => bail!("无法获取 TUN 授权"),
        _ => bail!("TUN 服务操作失败，请查看服务日志"),
    }
}

pub(crate) fn switch(core: CoreType, enable: bool) -> Result<()> {
    let active = state(core).is_some();
    if active == enable {
        return Ok(());
    }
    if !enable {
        admin("stop")?;
        return service::start(core);
    }

    ensure!(service::installed(core), "请先安装代理核心");
    ensure!(Path::new("/dev/net/tun").exists(), "系统未提供 TUN 设备");
    let (_, directory, path) = service::configuration(core);
    let local = home()?.join(".local");
    let brand = ["lemonroute", "clashtui"]
        .into_iter()
        .find(|brand| {
            let core_dir = local.join(brand).join(core.to_string()).join("config");
            let name = if core == CoreType::Mihomo {
                "config.yaml"
            } else {
                "config.json"
            };
            Path::new(directory) == core_dir && Path::new(path) == core_dir.join(name)
        })
        .context("TUN 需要使用安装包管理的核心配置目录")?;
    prepare(core, Path::new(path))?;
    write_atomic(&launch_request()?, |mut file| {
        Ok(writeln!(file, "{core} {brand}")?)
    })?;

    let running = service::state(core, "is-active")? == "active";
    if running {
        service::control(core, "stop")?;
    }
    if let Err(error) = admin("start") {
        if running {
            service::start(core)?;
        }
        return Err(error);
    }
    if let Err(error) = ready(core) {
        admin("stop")?;
        if running {
            service::start(core)?;
        }
        return Err(error);
    }
    Ok(())
}

pub(crate) fn ready(core: CoreType) -> Result<()> {
    for _ in 0..30 {
        if Path::new("/sys/class/net").join(DEVICE).exists() && service::version(core).is_ok() {
            return Ok(());
        }
        if state(core).is_none() {
            break;
        }
        thread::sleep(Duration::from_millis(250));
    }
    bail!("TUN 接口未就绪，请查看服务日志")
}
