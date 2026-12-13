use crate::{
    cli::proxy,
    config::{
        self, CONFIG, CoreType,
        database::{Profile, ProfileType},
    },
    functions::{
        file::{profile, template, template_dir},
        restful,
    },
    network::{brave, system_proxy, tun},
    service::{self, Mode},
};
use anyhow::{Context, Result, bail, ensure};
use serde::{Deserialize, Serialize};
use std::{
    ffi::OsString,
    io::Write,
    path::{Component, Path, PathBuf},
    process::{Command, Stdio},
    time::Instant,
};
use tauri::{
    Emitter, Manager,
    menu::{Menu, MenuItem},
    tray::TrayIconBuilder,
};

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Overview {
    core: CoreType,
    installed: bool,
    state: String,
    version: Option<String>,
    mode: Option<String>,
    port: Option<String>,
    profile: Option<String>,
    auto_start: bool,
    tun: bool,
    system_proxy: bool,
    system_proxy_active: bool,
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
struct TrafficTotals {
    download_total: u64,
    upload_total: u64,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct ProfileRow {
    name: String,
    kind: &'static str,
    source: Option<String>,
    updated_at: Option<u64>,
    with_proxy: bool,
    inline: bool,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Library {
    profiles: Vec<ProfileRow>,
    templates: Vec<String>,
    current: Option<String>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Node {
    name: String,
    kind: String,
    delay: Option<u64>,
}

#[derive(Serialize)]
struct Group {
    name: String,
    kind: String,
    current: Option<String>,
    members: Vec<Node>,
}

#[derive(Deserialize)]
#[serde(
    tag = "type",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
enum Action {
    Power {
        enable: bool,
    },
    Restart,
    SwitchCore {
        core: CoreType,
    },
    InstallCore {
        path: Option<String>,
    },
    AutoStart {
        enable: bool,
    },
    SetMode {
        mode: Mode,
    },
    ProxyTerminal,
    SystemProxy {
        enable: bool,
    },
    Tun {
        enable: bool,
    },
    AddSubscription {
        name: String,
        url: String,
    },
    ImportProfile {
        path: String,
    },
    RefreshProfile {
        name: String,
    },
    RefreshAll,
    ActivateProfile {
        name: Option<String>,
    },
    DeleteProfile {
        name: String,
    },
    ProfileOptions {
        name: String,
        with_proxy: bool,
        inline: bool,
    },
    ImportTemplate {
        path: String,
    },
    ApplyTemplate {
        template: String,
        name: String,
    },
    DeleteTemplate {
        name: String,
    },
    SelectNode {
        group: String,
        name: String,
    },
    TestNode {
        name: String,
    },
    TestGroup {
        name: String,
    },
    Disconnect {
        id: Option<String>,
    },
    OpenFolder,
    OpenReleases,
}

type CommandResult<T> = std::result::Result<T, String>;

async fn worker<T: Send + 'static>(
    work: impl FnOnce() -> Result<T> + Send + 'static,
) -> CommandResult<T> {
    tauri::async_runtime::spawn_blocking(work)
        .await
        .map_err(|error| error.to_string())?
        .map_err(|error| format!("{error:#}"))
}

#[tauri::command]
async fn overview() -> CommandResult<Overview> {
    worker(|| {
        let (core, profile) = {
            let data = CONFIG.data.lock().unwrap();
            (data.core_type, data.get_current().map(|item| item.name))
        };
        let installed = service::installed(core);
        let mut state = if installed {
            service::state(core, "is-active")?
        } else {
            "missing".into()
        };
        let version = if state == "active" {
            service::version(core).ok()
        } else {
            None
        };
        if state == "active" && version.is_none() {
            state = "unavailable".into();
        }
        let live = version.as_ref().and_then(|_| service::live_config().ok());
        let mode = live
            .as_ref()
            .and_then(|config| config["mode"].as_str())
            .map(str::to_owned);
        let endpoint = version.as_ref().and_then(|_| proxy::proxy_endpoint().ok());
        let port = endpoint.map(|addr| addr.to_string());
        let tun = tun::state(core).as_deref() == Some("active");
        let system_proxy = system_proxy::enabled();
        let system_proxy_active = if let Some(endpoint) = endpoint
            && system_proxy
            && let Ok(owner) = service::proxy_owner(core)
        {
            system_proxy::activate(&owner, endpoint).unwrap_or(false)
        } else {
            false
        };
        let auto_start = installed && service::state(core, "is-enabled")? == "enabled";
        Ok(Overview {
            core,
            installed,
            state,
            version,
            mode,
            port,
            profile,
            auto_start,
            tun,
            system_proxy,
            system_proxy_active,
        })
    })
    .await
}

#[tauri::command]
async fn library() -> CommandResult<Library> {
    worker(|| {
        let core = CONFIG.core_type();
        let (_, extension) = format_for(core);
        let current = CONFIG
            .data
            .lock()
            .unwrap()
            .get_current()
            .map(|item| item.name);
        let mut profiles: Vec<_> = profile::db::get_all()
            .into_iter()
            .map(|profile| {
                let source = match &profile.dtype {
                    ProfileType::Url(url) => url::Url::parse(url)
                        .ok()
                        .and_then(|url| url.host_str().map(str::to_owned)),
                    ProfileType::Template { template } => Some(template.clone()),
                    _ => None,
                };
                let kind = match &profile.dtype {
                    ProfileType::Url(_) => "subscription",
                    ProfileType::Template { .. } => "template",
                    _ => "file",
                };
                let updated_at = std::fs::metadata(
                    profile_dir(core).join(format!("{}.{extension}", profile.name)),
                )
                .and_then(|metadata| metadata.modified())
                .ok()
                .and_then(|stamp| stamp.duration_since(std::time::UNIX_EPOCH).ok())
                .map(|age| age.as_secs());
                ProfileRow {
                    name: profile.name,
                    kind,
                    source,
                    updated_at,
                    with_proxy: profile.update_with_proxy,
                    inline: profile.no_pp,
                }
            })
            .collect();
        profiles.sort_by(|left, right| left.name.cmp(&right.name));
        let mut templates = template::get_all_templates()?;
        templates.retain(|name| {
            template_dir().join(name).is_file() && valid_extension(Path::new(name), core)
        });
        templates.sort();
        Ok(Library {
            profiles,
            templates,
            current,
        })
    })
    .await
}

#[tauri::command]
async fn groups() -> CommandResult<Vec<Group>> {
    worker(|| {
        let catalog = restful::proxies::fetch_proxies()?;
        let mut groups: Vec<_> = catalog
            .primary
            .values()
            .filter(|proxy| !proxy.hidden && proxy.all.is_some())
            .map(|proxy| {
                let members = proxy
                    .all
                    .iter()
                    .flatten()
                    .map(|name| {
                        let resolved = catalog.resolve(name).ok();
                        Node {
                            name: name.clone(),
                            kind: resolved
                                .as_ref()
                                .map(|item| item.proxy.proxy_type.clone())
                                .unwrap_or_default(),
                            delay: resolved
                                .and_then(|item| item.proxy.history.last().map(|item| item.delay)),
                        }
                    })
                    .collect();
                Group {
                    name: proxy.name.clone(),
                    kind: proxy.proxy_type.clone(),
                    current: proxy.now.clone(),
                    members,
                }
            })
            .collect();
        groups.sort_by(|left, right| {
            (left.name == "GLOBAL")
                .cmp(&(right.name == "GLOBAL"))
                .then_with(|| left.name.cmp(&right.name))
        });
        Ok(groups)
    })
    .await
}

#[tauri::command]
async fn connections() -> CommandResult<serde_json::Value> {
    worker(|| Ok(restful::get_json("/connections")?)).await
}

#[tauri::command]
async fn traffic_totals() -> CommandResult<TrafficTotals> {
    worker(|| Ok(restful::request(minreq::Method::Get, "/connections", None)?.json()?)).await
}

#[tauri::command]
async fn test_connection() -> CommandResult<u64> {
    worker(|| {
        let endpoint = proxy::proxy_endpoint().context("本地代理端口不可用")?;
        let start = Instant::now();
        let result = Command::new("curl")
            .args([
                "--disable",
                "--silent",
                "--output",
                "/dev/null",
                "--write-out",
                "%{http_connect} %{http_code}",
                "--connect-timeout",
                "5",
                "--max-time",
                "12",
                "--noproxy",
                "",
                "--proxy",
                &format!("http://{endpoint}"),
                "https://www.gstatic.com/generate_204",
            ])
            .output()
            .context("无法启动代理测试")?;
        match result.status.code() {
            Some(0) => {}
            Some(28) => bail!("代理请求超时"),
            Some(7) => bail!("无法连接本地代理"),
            Some(35 | 60) => bail!("测试地址的 TLS 连接失败"),
            _ => bail!("测试地址请求失败"),
        }
        let mut codes = std::str::from_utf8(&result.stdout)?.split_ascii_whitespace();
        ensure!(codes.next() == Some("200"), "本地代理未能建立隧道");
        let status = codes.next().unwrap_or("000");
        ensure!(status == "204", "测试地址返回 HTTP {status}");
        Ok(start.elapsed().as_millis() as u64)
    })
    .await
}

#[tauri::command]
async fn logs() -> CommandResult<String> {
    worker(|| service::journal(CONFIG.core_type())).await
}

#[tauri::command]
async fn perform(action: Action) -> CommandResult<serde_json::Value> {
    worker(move || {
        let test = match action {
            Action::TestNode { ref name } | Action::TestGroup { ref name } => Some(name),
            _ => None,
        };
        // Probe requests are read-only and can run alongside unrelated actions.
        if let Some(name) = test {
            return if matches!(action, Action::TestGroup { .. }) {
                let delays = restful::proxies::test_group_delay(name, None, 4000)?;
                Ok(serde_json::to_value(delays)?)
            } else {
                let catalog = restful::proxies::fetch_proxies()?;
                let node = catalog
                    .resolve(name)
                    .map_err(|err| anyhow::anyhow!(err.message(name)))?;
                Ok(serde_json::to_value(restful::proxies::test_proxy_delay(
                    &node.target(),
                    node.test_url,
                    4000,
                )?)?)
            };
        }
        let _lock = config::operation_lock()?;
        let core = CONFIG.core_type();
        let runtime = tokio::runtime::Handle::current();
        match action {
            Action::Power { enable: true } => service::start(core)?,
            Action::Power { enable: false } => service::control(core, "stop")?,
            Action::Restart => service::restart(core)?,
            Action::AutoStart { enable } => {
                ensure!(service::installed(core), "Install the core first");
                let other = other_core(core);
                if enable {
                    let other_enabled = service::state(other, "is-enabled")? == "enabled";
                    service::control(core, "enable")?;
                    if other_enabled && let Err(error) = service::control(other, "disable") {
                        service::control(core, "disable")?;
                        return Err(error);
                    }
                } else {
                    service::control(core, "disable")?;
                }
            }
            Action::SetMode { mode } => service::set_mode(mode)?,
            Action::ProxyTerminal => proxy_terminal()?,
            Action::SystemProxy { enable } => {
                let previous = system_proxy::enabled();
                system_proxy::set_enabled(enable)?;
                if enable {
                    log_brave_launcher_error();
                }
                if enable && service::state(core, "is-active")? == "active" {
                    let apply = || {
                        let endpoint = proxy::proxy_endpoint()?;
                        let owner = service::proxy_owner(core)?;
                        system_proxy::activate(&owner, endpoint)
                    };
                    match apply() {
                        Ok(true) => {}
                        Ok(false) => bail!("系统代理已由其他程序接管，请先关闭再开启"),
                        Err(error) => {
                            system_proxy::set_enabled(previous)?;
                            return Err(error);
                        }
                    }
                }
            }
            Action::Tun { enable } => tun::switch(core, enable)?,
            Action::SwitchCore { core: next } => {
                if next != core {
                    let was_running = matches!(
                        service::state(core, "is-active")?.as_str(),
                        "active" | "activating" | "reloading"
                    );
                    if was_running {
                        service::control(core, "stop")?;
                    }
                    CONFIG.data.lock().unwrap().core_type = next;
                    if let Err(error) = CONFIG.save() {
                        CONFIG.data.lock().unwrap().core_type = core;
                        if was_running {
                            service::start(core)?;
                        }
                        return Err(error);
                    }
                }
            }
            Action::InstallCore { path } => install_core(core, path)?,
            Action::AddSubscription { name, url } => {
                let name = name.trim();
                new_profile_name(name)?;
                let address = url::Url::parse(&url).context("Enter a valid subscription URL")?;
                ensure!(
                    matches!(address.scheme(), "https" | "http") && address.host().is_some(),
                    "Use an HTTP or HTTPS subscription URL"
                );
                let item = Profile {
                    name: name.to_owned(),
                    dtype: ProfileType::Url(address.to_string()),
                    no_pp: false,
                    update_with_proxy: false,
                };
                runtime.block_on(profile::update_profile(item, false))?;
                profile::db::create(name, address.as_str())?;
            }
            Action::ImportProfile { path } => {
                let source = Path::new(&path);
                ensure!(
                    valid_extension(source, core),
                    "Choose a configuration matching the selected core"
                );
                let name = source
                    .file_stem()
                    .and_then(|name| name.to_str())
                    .context("Invalid file name")?;
                new_profile_name(name)?;
                profile::import_profile_from_file(&path, name)?;
            }
            Action::RefreshProfile { name } => {
                let item = get_profile(&name)?;
                let with_proxy = item.update_with_proxy;
                runtime.block_on(profile::update_profile(item, with_proxy))?;
            }
            Action::RefreshAll => {
                let mut failures = Vec::new();
                for item in profile::db::get_all()
                    .into_iter()
                    .filter(|item| !matches!(item.dtype, ProfileType::File | ProfileType::Singbox))
                {
                    let with_proxy = item.update_with_proxy;
                    let name = item.name.clone();
                    if runtime
                        .block_on(profile::update_profile(item, with_proxy))
                        .is_err()
                    {
                        failures.push(name);
                    }
                }
                ensure!(
                    failures.is_empty(),
                    "Could not refresh {}",
                    failures.join(", ")
                );
            }
            Action::ActivateProfile { name: Some(name) } => {
                runtime.block_on(profile::select(get_profile(&name)?))?
            }
            Action::ActivateProfile { name: None } => profile::select_base()?,
            Action::DeleteProfile { name } => profile::db::remove(get_profile(&name)?)?,
            Action::ProfileOptions {
                name,
                with_proxy,
                inline,
            } => {
                get_profile(&name)?;
                let mut data = CONFIG.data.lock().unwrap();
                data.set_update_with_proxy(&name, with_proxy);
                data.set_no_pp(&name, inline);
                data.to_file()?;
            }
            Action::ImportTemplate { path } => {
                let source = Path::new(&path);
                ensure!(
                    valid_extension(source, core),
                    "Choose a template matching the selected core"
                );
                let name = source
                    .file_name()
                    .and_then(|name| name.to_str())
                    .context("Invalid template file name")?;
                clean_name(name)?;
                let destination = template_dir().join(name);
                ensure!(
                    !destination.exists(),
                    "A template with this name already exists"
                );
                let bytes = std::fs::read(source)?;
                match core {
                    CoreType::Mihomo => {
                        serde_yml::from_slice::<serde_yml::Mapping>(&bytes)?;
                    }
                    CoreType::Singbox => {
                        let value: serde_json::Value = serde_json::from_slice(&bytes)?;
                        ensure!(
                            value.is_object(),
                            "The sing-box template must be a JSON object"
                        );
                    }
                }
                config::write_atomic(&destination, |mut file| Ok(file.write_all(&bytes)?))?;
            }
            Action::ApplyTemplate {
                template: source,
                name,
            } => {
                clean_name(&source)?;
                new_profile_name(name.trim())?;
                match core {
                    CoreType::Mihomo => template::apply_template(&source, name.trim())?,
                    CoreType::Singbox => runtime.block_on(template::apply_template_singbox(
                        &source,
                        name.trim(),
                        false,
                        false,
                    ))?,
                }
            }
            Action::DeleteTemplate { name } => {
                clean_name(&name)?;
                ensure!(!profile::db::get_all().iter().any(|item| {
                    matches!(&item.dtype, ProfileType::Template { template } if template == &name)
                }), "Remove profiles that use this template first");
                std::fs::remove_file(template_dir().join(name))?;
            }
            Action::SelectNode { group, name } => restful::proxies::select_proxy(&group, &name)?,
            Action::Disconnect { id } => {
                if let Some(id) = id {
                    ensure!(
                        !id.is_empty()
                            && id.bytes().all(|byte| byte.is_ascii_alphanumeric()
                                || byte == b'-'
                                || byte == b'_'),
                        "Invalid connection ID"
                    );
                    restful::connection::terminate_connection(Some(id))?;
                } else {
                    restful::connection::terminate_all_connections()?;
                }
            }
            Action::OpenFolder => open_with_desktop(config::config_dir_path().into_os_string())?,
            Action::OpenReleases => open_with_desktop(
                "https://github.com/lemonhub-io/lemonroute/releases/latest".into(),
            )?,
            Action::TestNode { .. } | Action::TestGroup { .. } => unreachable!(),
        }
        Ok(serde_json::Value::Null)
    })
    .await
}

fn other_core(core: CoreType) -> CoreType {
    match core {
        CoreType::Mihomo => CoreType::Singbox,
        CoreType::Singbox => CoreType::Mihomo,
    }
}

fn format_for(core: CoreType) -> (&'static str, &'static str) {
    match core {
        CoreType::Mihomo => ("Mihomo", "yaml"),
        CoreType::Singbox => ("sing-box", "json"),
    }
}

fn valid_extension(path: &Path, core: CoreType) -> bool {
    path.extension().is_some_and(|extension| {
        extension.eq_ignore_ascii_case(format_for(core).1)
            || (core == CoreType::Mihomo && extension.eq_ignore_ascii_case("yml"))
    })
}

fn profile_dir(core: CoreType) -> PathBuf {
    match core {
        CoreType::Mihomo => config::profile_yamls_path(),
        CoreType::Singbox => config::profile_jsons_path(),
    }
}

fn clean_name(name: &str) -> Result<()> {
    let path = Path::new(name);
    let mut components = path.components();
    ensure!(
        matches!(components.next(), Some(Component::Normal(value)) if value == name)
            && components.next().is_none()
            && name.len() <= 180
            && !name.starts_with('.')
            && !name.contains('\\')
            && !name.chars().any(char::is_control),
        "Enter a valid name"
    );
    Ok(())
}

fn new_profile_name(name: &str) -> Result<()> {
    clean_name(name)?;
    ensure!(
        profile::db::get(name).is_none(),
        "This profile name already exists"
    );
    Ok(())
}

fn get_profile(name: &str) -> Result<Profile> {
    clean_name(name)?;
    profile::db::get(name).context("Profile not found")
}

fn install_core(core: CoreType, path: Option<String>) -> Result<()> {
    let (bin, _, _) = service::configuration(core);
    let mut cmd = Command::new("/usr/bin/lemonroute-setup");
    cmd.arg(core.to_string());
    if Path::new(bin)
        .starts_with(std::env::var_os("HOME").context("Missing home directory")?)
        .then(|| bin.contains("/.local/clashtui/"))
        .unwrap_or(false)
    {
        cmd.arg("--legacy");
    }
    if let Some(path) = path {
        cmd.args(["--from", &path]);
    } else {
        cmd.arg("--update");
    }
    service::output(&mut cmd)?;
    Ok(())
}

fn proxy_terminal() -> Result<()> {
    let endpoint = proxy::proxy_endpoint()?;
    let xfce_terminal = std::fs::canonicalize("/etc/alternatives/x-terminal-emulator")
        .ok()
        .and_then(|path| path.file_name().map(|name| name.to_os_string()))
        .is_some_and(|name| name == "xfce4-terminal" || name == "xfce4-terminal.wrapper");
    // An existing XFCE terminal process would drop the new window's proxy environment.
    let mut terminal = if xfce_terminal {
        let mut terminal = Command::new("xfce4-terminal");
        terminal.arg("--disable-server");
        terminal
    } else {
        Command::new("x-terminal-emulator")
    };
    proxy::set_proxy_env(&mut terminal, endpoint);
    terminal.env("LEMONROUTE_PROXY", "1");
    spawn_detached(terminal)
}

fn open_with_desktop(target: OsString) -> Result<()> {
    let mut cmd = Command::new("xdg-open");
    cmd.arg(target);
    spawn_detached(cmd)
}

fn spawn_detached(mut cmd: Command) -> Result<()> {
    let mut child = cmd
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()?;
    std::thread::spawn(move || {
        let _ = child.wait();
    });
    Ok(())
}

fn log_brave_launcher_error() {
    if let Err(error) = brave::install_launcher() {
        log::warn!("Failed to integrate the Brave desktop launcher: {error:#}");
    }
}

pub(crate) fn run(path: Option<PathBuf>) -> Result<()> {
    tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, _, _| {
            if let Some(window) = app.get_webview_window("main") {
                let _ = window.show();
                let _ = window.set_focus();
            }
        }))
        .plugin(tauri_plugin_dialog::init())
        .setup(move |app| {
            config::init(path)?;
            if system_proxy::enabled() {
                log_brave_launcher_error();
            }
            let _ = Command::new("systemctl")
                .args(["--user", "daemon-reload"])
                .output();
            let show = MenuItem::with_id(app, "show", "打开 LemonRoute", true, None::<&str>)?;
            let power = MenuItem::with_id(app, "power", "切换代理核心", true, None::<&str>)?;
            let quit = MenuItem::with_id(app, "quit", "退出 LemonRoute", true, None::<&str>)?;
            let menu = Menu::with_items(app, &[&show, &power, &quit])?;
            let tray = TrayIconBuilder::with_id("lemonroute")
                .icon(tauri::image::Image::from_bytes(include_bytes!(
                    "../icons/128x128.png"
                ))?)
                .tooltip("LemonRoute")
                .menu(&menu)
                .on_menu_event(|app, event| match event.id().as_ref() {
                    "show" | "power" => {
                        if let Some(window) = app.get_webview_window("main") {
                            let _ = window.show();
                            let _ = window.set_focus();
                            if event.id().as_ref() == "power" {
                                let _ = window.emit("tray-power", ());
                            }
                        }
                    }
                    "quit" => app.exit(0),
                    _ => (),
                })
                .build(app)
                .ok();
            if let (Some(_), Some(window)) = (tray, app.get_webview_window("main")) {
                let listener_window = window.clone();
                window.on_window_event(move |event| {
                    if let tauri::WindowEvent::CloseRequested { api, .. } = event {
                        api.prevent_close();
                        let _ = listener_window.hide();
                    }
                });
            }
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            overview,
            library,
            groups,
            connections,
            traffic_totals,
            test_connection,
            logs,
            perform
        ])
        .run(tauri::generate_context!())?;
    Ok(())
}
