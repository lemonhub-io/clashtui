use super::{gate, read_state, state_dir, write_state};
use crate::cli::proxy;
use anyhow::{Context, Result, ensure};
use gio::{
    glib::{Variant, variant::ToVariant},
    prelude::*,
};
use serde::{Deserialize, Serialize};
use std::{
    fs::{File, OpenOptions},
    net::{SocketAddr, TcpStream},
    path::PathBuf,
    time::Duration,
};

const SCHEMA: &str = "org.gnome.system.proxy";

// Install the endpoints before enabling manual mode. When a lease ends the
// original mode is written first so its clients can stop using our endpoints.
const KEYS: &[(&str, &str)] = &[
    ("org.gnome.system.proxy.http", "host"),
    ("org.gnome.system.proxy.http", "port"),
    ("org.gnome.system.proxy.http", "use-authentication"),
    ("org.gnome.system.proxy.https", "host"),
    ("org.gnome.system.proxy.https", "port"),
    ("org.gnome.system.proxy.socks", "host"),
    ("org.gnome.system.proxy.ftp", "host"),
    (SCHEMA, "ignore-hosts"),
    (SCHEMA, "mode"),
];

#[derive(Serialize, Deserialize)]
struct Lease {
    owner: String,
    endpoint: SocketAddr,
    original: Vec<String>,
    applied: Vec<String>,
}

pub(crate) fn enabled() -> bool {
    state_dir()
        .and_then(|path| read_state(&path.join("system-proxy-enabled.json")))
        .unwrap_or(None)
        .unwrap_or(true)
}

fn lock() -> Result<(PathBuf, File)> {
    let path = state_dir()?;
    let file = OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(path.join("system-proxy.lock"))?;
    file.lock()?;
    Ok((path, file))
}

fn settings() -> Result<Vec<gio::Settings>> {
    let source = gio::SettingsSchemaSource::default().context("桌面系统代理设置不可用")?;
    KEYS.iter()
        .map(|(schema, _)| {
            let schema = source
                .lookup(schema, true)
                .context("桌面系统代理设置不可用")?;
            Ok(gio::Settings::new_full(
                &schema,
                gio::SettingsBackend::NONE,
                None,
            ))
        })
        .collect()
}

fn snapshot(settings: &[gio::Settings]) -> Vec<String> {
    settings
        .iter()
        .zip(KEYS)
        .map(|(settings, (_, key))| settings.value(key).print(true).into())
        .collect()
}

fn apply(settings: &[gio::Settings], values: &[String], reverse: bool) -> Result<()> {
    ensure!(values.len() == KEYS.len(), "无效的系统代理设置备份");
    let mut changes = Vec::new();
    for ((settings, (_, key)), value) in settings.iter().zip(KEYS).zip(values) {
        let current = settings.value(key);
        let desired = Variant::parse(Some(current.type_()), value)?;
        if current != desired {
            ensure!(settings.is_writable(key), "桌面系统代理设置已被锁定");
            changes.push((settings, key, desired));
        }
    }
    if reverse {
        changes.reverse();
    }
    for (settings, key, desired) in changes {
        settings.set_value(key, &desired)?;
    }
    gio::Settings::sync();
    Ok(())
}

fn restore(path: &std::path::Path, lease: Lease) -> Result<()> {
    let settings = settings()?;
    // Preserve changes made by another desktop proxy manager while we were active.
    if snapshot(&settings) == lease.applied {
        apply(&settings, &lease.original, true)?;
    }
    std::fs::remove_file(path)?;
    Ok(())
}

pub(crate) fn release(owner: &str) -> Result<()> {
    let (path, _lock) = lock()?;
    let path = path.join("system-proxy-lease.json");
    if let Some(lease) = read_state::<Lease>(&path)?
        && lease.owner == owner
    {
        restore(&path, lease)?;
        gate::stop();
    }
    Ok(())
}

pub(crate) fn set_enabled(enable: bool) -> Result<()> {
    let (dir, _lock) = lock()?;
    if !enable {
        let path = dir.join("system-proxy-lease.json");
        if let Some(lease) = read_state(&path)? {
            restore(&path, lease)?;
        }
        gate::stop();
    }
    write_state(&dir.join("system-proxy-enabled.json"), &enable)
}

pub(crate) fn activate(owner: &str, endpoint: SocketAddr) -> Result<bool> {
    let (path, _lock) = lock()?;
    if !enabled() {
        return Ok(false);
    }
    let path = path.join("system-proxy-lease.json");
    let lease: Option<Lease> = read_state(&path)?;
    let settings = settings()?;
    let current = snapshot(&settings);
    if let Some(lease) = &lease
        && lease.owner == owner
        && lease.endpoint == endpoint
    {
        return Ok(current == lease.applied);
    }
    let original = match lease {
        Some(lease) if current == lease.applied => lease.original,
        _ => current.clone(),
    };
    let mut bypass: Vec<String> = settings[7]
        .strv("ignore-hosts")
        .iter()
        .map(ToString::to_string)
        .collect();
    for host in ["localhost", "127.0.0.0/8", "::1"] {
        if !bypass.iter().any(|entry| entry == host) {
            bypass.push(host.to_owned());
        }
    }
    let host = endpoint.ip().to_string().to_variant();
    let port = i32::from(endpoint.port()).to_variant();
    let applied = [
        host.clone(),
        port.clone(),
        false.to_variant(),
        host,
        port,
        "".to_variant(),
        "".to_variant(),
        bypass.to_variant(),
        "manual".to_variant(),
    ]
    .into_iter()
    .map(|variant| variant.print(true).into())
    .collect();
    let lease = Lease {
        owner: owner.into(),
        endpoint,
        original,
        applied,
    };
    if let Err(error) =
        apply(&settings, &lease.applied, false).and_then(|()| write_state(&path, &lease))
    {
        apply(&settings, &current, true)?;
        return Err(error);
    }
    Ok(true)
}

pub(crate) fn active_endpoint() -> Result<Option<(SocketAddr, Vec<String>)>> {
    let (dir, _lock) = lock()?;
    if !enabled() {
        return Ok(None);
    }
    let Some(lease) = read_state::<Lease>(&dir.join("system-proxy-lease.json"))? else {
        return Ok(None);
    };
    let settings = settings()?;
    if !lease.endpoint.ip().is_loopback() || snapshot(&settings) != lease.applied {
        return Ok(None);
    }
    let bypass = settings[7]
        .strv("ignore-hosts")
        .iter()
        .map(ToString::to_string)
        .collect();
    Ok(Some((lease.endpoint, bypass)))
}

pub(crate) fn on_start(
    owner: &str,
    core: crate::config::CoreType,
    config: &std::path::Path,
) -> Result<()> {
    if !enabled() {
        return Ok(());
    }
    let upstream = proxy::endpoint_for_config(core, config)?;
    for _ in 0..16 {
        if TcpStream::connect_timeout(&upstream, Duration::from_millis(100)).is_ok() {
            let endpoint = match core {
                crate::config::CoreType::Mihomo => gate::ensure(upstream)?,
                crate::config::CoreType::Singbox => upstream,
            };
            activate(owner, endpoint)?;
            return Ok(());
        }
        std::thread::sleep(Duration::from_millis(150));
    }
    anyhow::bail!("The local proxy did not become ready")
}
