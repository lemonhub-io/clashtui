use crate::{
    config::{CONFIG, CoreType},
    functions::restful,
};
use anyhow::{Context, Result, bail, ensure};
use serde_json::Value;
use std::{
    path::Path,
    process::{Command, Output},
    time::{Duration, Instant},
};

#[derive(Clone, Copy, clap::ValueEnum, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum Mode {
    Rule,
    Global,
    Direct,
}

pub(crate) fn set_mode(mode: Mode) -> Result<()> {
    let core = CONFIG.core_type();
    let mode = match (mode, core) {
        (Mode::Rule, _) => "rule",
        (Mode::Global, CoreType::Mihomo) => "global",
        (Mode::Global, CoreType::Singbox) => "proxy",
        (Mode::Direct, _) => "direct",
    };
    restful::config::patch(serde_json::json!({ "mode": mode }).to_string())?;
    Ok(())
}

pub(crate) fn live_config() -> Result<Value> {
    Ok(restful::get_json("/configs")?)
}

pub(crate) fn output(command: &mut Command) -> Result<Output> {
    let result = command
        .output()
        .with_context(|| format!("Could not run {:?}", command.get_program()))?;
    if !result.status.success() {
        let text = String::from_utf8_lossy(&result.stderr);
        let detail = text.trim();
        if detail.is_empty() {
            bail!(
                "{} exited with {}",
                command.get_program().to_string_lossy(),
                result.status
            );
        }
        bail!("{detail}");
    }
    Ok(result)
}

fn unit(core: CoreType) -> Result<String> {
    let service = match core {
        CoreType::Mihomo => &CONFIG.cfg_file.mihomo.core_service,
        CoreType::Singbox => &CONFIG.cfg_file.singbox.core_service,
    };
    ensure!(
        service.is_user,
        "A systemd user service is required. See the Zorin installation guide"
    );
    ensure!(
        !service.service_name.starts_with('-') && !service.service_name.is_empty(),
        "Invalid service name"
    );
    let mut name = service.service_name.clone();
    if !name.ends_with(".service") {
        name.push_str(".service");
    }
    Ok(name)
}

pub(crate) fn configuration(core: CoreType) -> (&'static str, &'static str, &'static str) {
    let config = match core {
        CoreType::Mihomo => &CONFIG.cfg_file.mihomo.core,
        CoreType::Singbox => &CONFIG.cfg_file.singbox.core,
    };
    (&config.bin_path, &config.config_dir, &config.config_path)
}

pub(crate) fn installed(core: CoreType) -> bool {
    Path::new(configuration(core).0).is_file()
}

pub(crate) fn check_configuration(core: CoreType, path: &Path) -> Result<()> {
    let (bin, directory, _) = configuration(core);
    let mut command = Command::new("timeout");
    command.args(["--kill-after=2", "20", bin]);
    match core {
        CoreType::Mihomo => command.args(["-t", "-d", directory, "-f"]),
        CoreType::Singbox => command.args(["check", "-D", directory, "-c"]),
    };
    let result = command
        .arg(path)
        .output()
        .context("Could not validate the core configuration")?;
    ensure!(
        result.status.success(),
        "The core rejected the configuration. Check the local configuration and service logs"
    );
    Ok(())
}

pub(crate) fn control(core: CoreType, action: &str) -> Result<()> {
    output(Command::new("systemctl").args(["--user", action, "--", &unit(core)?]))?;
    Ok(())
}

pub(crate) fn state(core: CoreType, query: &str) -> Result<String> {
    let result = Command::new("systemctl")
        .args(["--user", query, "--", &unit(core)?])
        .output()?;
    Ok(String::from_utf8_lossy(&result.stdout).trim().to_owned())
}

pub(crate) fn version(core: CoreType) -> Result<String> {
    let response = restful::request_for_core(core, minreq::Method::Get, "/version", None)?;
    let version: Value = response.json()?;
    let version = version["version"]
        .as_str()
        .context("Invalid version response")?;
    ensure!(
        version.to_ascii_lowercase().contains("sing-box") == (core == CoreType::Singbox),
        "A different core is responding on the configured address"
    );
    Ok(version.to_owned())
}

fn wait_until_ready(core: CoreType) -> Result<()> {
    let deadline = Instant::now() + Duration::from_secs(8);
    loop {
        if version(core).is_ok() {
            return Ok(());
        }
        if Instant::now() >= deadline || state(core, "is-active")? == "failed" {
            bail!("The core did not become ready. Check its service logs");
        }
        std::thread::sleep(Duration::from_millis(200));
    }
}

pub(crate) fn start(core: CoreType) -> Result<()> {
    ensure!(installed(core), "Install the core in Settings first");
    output(Command::new("systemctl").args(["--user", "daemon-reload"]))?;
    control(core, "start")?;
    wait_until_ready(core)
}

pub(crate) fn restart(core: CoreType) -> Result<()> {
    ensure!(installed(core), "Install the core in Settings first");
    control(core, "restart")?;
    wait_until_ready(core)
}

pub(crate) fn journal(core: CoreType) -> Result<String> {
    let result = output(Command::new("journalctl").args([
        "--user",
        "--unit",
        &unit(core)?,
        "--lines=150",
        "--no-pager",
        "--output=short-iso",
    ]))?;
    Ok(String::from_utf8_lossy(&result.stdout).into_owned())
}
