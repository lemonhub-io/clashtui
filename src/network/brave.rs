use super::{home, system_proxy};
use anyhow::{Context, Result, ensure};
use std::{
    env,
    ffi::{OsStr, OsString},
    fmt::Write as _,
    fs,
    io::Write,
    os::unix::{fs::PermissionsExt, process::CommandExt},
    path::{Path, PathBuf},
    process::Command,
};

const DESKTOP_FILES: &[&str] = &[
    "brave-browser.desktop",
    "brave-browser-stable.desktop",
    "com.brave.Browser.desktop",
];
const MANAGED: &str = "# LemonRoute Brave launcher ";
const LAUNCHER: &str = r#"#!/bin/sh
if [ -x /usr/bin/lemonroute ]; then
    exec /usr/bin/lemonroute proxy brave -- "$@"
fi
exec "$@"
"#;

fn is_brave(program: &OsStr) -> bool {
    matches!(
        Path::new(program).file_name().and_then(OsStr::to_str),
        Some("brave-browser" | "brave-browser-stable" | "brave")
    )
}

fn unquote(token: &str) -> &str {
    token
        .strip_prefix('"')
        .and_then(|token| token.strip_suffix('"'))
        .unwrap_or(token)
}

fn is_launcher(program: &str) -> bool {
    Path::new(program).file_name().and_then(OsStr::to_str) == Some("brave-launch")
}

fn launches_brave(exec: &str) -> bool {
    exec.split_whitespace()
        .any(|token| is_brave(OsStr::new(unquote(token))))
}

fn has_wrapper(body: &str) -> bool {
    body.lines().any(|line| {
        let Some(exec) = line.strip_prefix("Exec=") else {
            return false;
        };
        let mut tokens = exec.split_whitespace();
        let Some(first) = tokens.next() else {
            return false;
        };
        let program = if is_launcher(unquote(first)) {
            tokens.next().unwrap_or("")
        } else {
            first
        };
        !is_brave(OsStr::new(unquote(program))) && launches_brave(exec)
    })
}

fn strip_managed(source: &str) -> &str {
    if managed(source) {
        source.split_once('\n').map_or(source, |(_, body)| body)
    } else {
        source
    }
}

fn app_shortcuts(directory: &Path) -> Result<Vec<PathBuf>> {
    let entries = match fs::read_dir(directory) {
        Ok(entries) => entries,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(error.into()),
    };
    let mut shortcuts = Vec::new();
    for entry in entries {
        let entry = entry?;
        let name = entry.file_name();
        if name.to_str().is_some_and(|name| {
            name.starts_with("brave-")
                && name.ends_with(".desktop")
                && !DESKTOP_FILES.contains(&name)
        }) && entry.file_type()?.is_file()
        {
            shortcuts.push(entry.path());
        }
    }
    Ok(shortcuts)
}

pub(crate) fn install_launcher() -> Result<()> {
    if !env::var("XDG_CURRENT_DESKTOP").is_ok_and(|desktop| {
        desktop
            .split(':')
            .any(|name| name.eq_ignore_ascii_case("xfce"))
    }) {
        return Ok(());
    }

    let home = home()?;
    let data = env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
        .unwrap_or_else(|| home.join(".local/share"));
    let data_dirs = env::var_os("XDG_DATA_DIRS")
        .filter(|paths| !paths.is_empty())
        .unwrap_or_else(|| "/usr/local/share:/usr/share".into());
    let launcher_path = data.join("lemonroute/brave-launch");
    let launcher = quote_desktop_path(&launcher_path)?;
    let mut helper_ready = false;

    let applications = data.join("applications");
    let system_entries = DESKTOP_FILES
        .iter()
        .map(|name| (applications.join(name), Some(*name)));
    let mut shortcuts = app_shortcuts(&applications)?;
    if let Some(desktop) = gio::glib::user_special_dir(gio::glib::UserDirectory::Desktop)
        .filter(|desktop| *desktop != applications && *desktop != home)
    {
        shortcuts.extend(app_shortcuts(&desktop)?);
    }
    for (dest, system_name) in system_entries.chain(shortcuts.into_iter().map(|path| (path, None)))
    {
        let (previous, permissions) = match fs::symlink_metadata(&dest) {
            Ok(metadata) if metadata.is_file() => (
                Some(fs::read_to_string(&dest)?),
                Some(metadata.permissions()),
            ),
            Ok(_) => continue,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => (None, None),
            Err(error) => return Err(error.into()),
        };
        let local_body = previous.as_deref().map(strip_managed);
        let system = system_name
            .and_then(|name| {
                env::split_paths(&data_dirs)
                    .filter(|root| root.is_absolute() && *root != data)
                    .map(|root| root.join("applications").join(name))
                    .find(|path| path.is_file())
            })
            .map(fs::read_to_string)
            .transpose()?;
        let Some(source) = (if local_body.is_some_and(has_wrapper) {
            local_body.map(str::to_string)
        } else {
            system.or_else(|| local_body.map(str::to_string))
        }) else {
            continue;
        };
        if !source
            .lines()
            .any(|line| line.strip_prefix("Exec=").is_some_and(launches_brave))
        {
            continue;
        }
        let mut body = String::new();
        for line in source.lines() {
            if let Some(exec) = line.strip_prefix("Exec=") {
                let exec = if launches_brave(exec)
                    && !exec
                        .split_whitespace()
                        .next()
                        .is_some_and(|program| is_launcher(unquote(program)))
                {
                    format!("{launcher} {exec}")
                } else {
                    exec.to_string()
                };
                writeln!(&mut body, "Exec={exec}").unwrap();
            } else if line == "DBusActivatable=true" {
                body.push_str("DBusActivatable=false\n");
            } else {
                writeln!(&mut body, "{line}").unwrap();
            }
        }
        if !helper_ready {
            write_launcher(&launcher_path)?;
            helper_ready = true;
        }
        let text = format!("{MANAGED}{:x}\n{body}", md5::compute(&body));
        if previous.as_deref() != Some(&text) {
            crate::config::write_atomic(&dest, |mut file| {
                if let Some(permissions) = permissions {
                    file.set_permissions(permissions)?;
                }
                Ok(file.write_all(text.as_bytes())?)
            })?;
        }
    }
    Ok(())
}

fn quote_desktop_path(path: &Path) -> Result<String> {
    let path = path
        .to_str()
        .context("The application directory is not valid UTF-8")?;
    ensure!(
        !path.chars().any(char::is_control),
        "Invalid desktop launcher path"
    );
    let quoted = path
        .replace('\\', r"\\\\")
        .replace('"', r#"\\""#)
        .replace('$', r"\\$")
        .replace('`', r"\\`")
        .replace('%', "%%");
    Ok(format!("\"{quoted}\""))
}

fn managed(source: &str) -> bool {
    let Some((header, body)) = source.split_once('\n') else {
        return false;
    };
    header
        .strip_prefix(MANAGED)
        .is_some_and(|checksum| checksum == format!("{:x}", md5::compute(body)))
}

fn write_launcher(path: &Path) -> Result<()> {
    if fs::read_to_string(path).is_ok_and(|source| source == LAUNCHER)
        && fs::metadata(path)?.permissions().mode() & 0o100 != 0
    {
        return Ok(());
    }
    crate::config::write_atomic(path, |mut file| {
        file.set_permissions(fs::Permissions::from_mode(0o700))?;
        Ok(file.write_all(LAUNCHER.as_bytes())?)
    })
}

pub(crate) fn launch(mut command: Vec<OsString>) -> Result<()> {
    let brave_at = command
        .iter()
        .position(|arg| is_brave(arg))
        .context("The launcher requires the Brave executable")?;
    let explicit = command.iter().any(|arg| {
        arg.to_str().is_some_and(|flag| {
            let name = flag.split('=').next().unwrap_or(flag);
            matches!(
                name,
                "--proxy-server" | "--proxy-pac-url" | "--proxy-auto-detect" | "--no-proxy-server"
            )
        })
    });
    if !explicit && let Ok(Some((endpoint, bypass))) = system_proxy::active_endpoint() {
        let mut flags = vec![OsString::from(format!("--proxy-server=http://{endpoint}"))];
        if !bypass.is_empty()
            && !command.iter().any(|arg| {
                arg.to_str()
                    .is_some_and(|arg| arg.starts_with("--proxy-bypass-list"))
            })
        {
            flags.push(OsString::from(format!(
                "--proxy-bypass-list={}",
                bypass.join(";")
            )));
        }
        command.splice(brave_at + 1..brave_at + 1, flags);
    }
    let (program, args) = command.split_first().context("Missing Brave executable")?;
    Err(Command::new(program).args(args).exec()).context("Could not launch Brave")
}
