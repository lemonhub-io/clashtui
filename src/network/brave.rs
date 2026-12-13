use super::{home, system_proxy};
use anyhow::{Context, Result, ensure};
use std::{
    env,
    ffi::{OsStr, OsString},
    fmt::Write as _,
    fs,
    io::Write,
    os::unix::{fs::PermissionsExt, process::CommandExt},
    path::Path,
    process::Command,
};

const DESKTOP_FILES: &[&str] = &["brave-browser.desktop", "brave-browser-stable.desktop"];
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

pub(crate) fn install_launcher() -> Result<()> {
    if !env::var("XDG_CURRENT_DESKTOP").is_ok_and(|desktop| {
        desktop
            .split(':')
            .any(|name| name.eq_ignore_ascii_case("xfce"))
    }) {
        return Ok(());
    }

    let data = env::var_os("XDG_DATA_HOME")
        .map(std::path::PathBuf::from)
        .filter(|path| path.is_absolute())
        .unwrap_or(home()?.join(".local/share"));
    let data_dirs = env::var_os("XDG_DATA_DIRS")
        .filter(|paths| !paths.is_empty())
        .unwrap_or_else(|| "/usr/local/share:/usr/share".into());
    let launcher_path = data.join("lemonroute/brave-launch");
    let launcher = quote_desktop_path(&launcher_path)?;
    let mut helper_ready = false;

    for name in DESKTOP_FILES {
        let dest = data.join("applications").join(name);
        let previous = match fs::symlink_metadata(&dest) {
            Ok(metadata) if metadata.is_file() => Some(fs::read_to_string(&dest)?),
            Ok(_) => continue,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => None,
            Err(error) => return Err(error.into()),
        };
        if previous
            .as_deref()
            .is_some_and(|previous| !managed(previous))
        {
            continue;
        }
        let Some(source) = env::split_paths(&data_dirs)
            .filter(|root| root.is_absolute() && *root != data)
            .map(|root| root.join("applications").join(name))
            .find(|path| path.is_file())
            .map(fs::read_to_string)
            .transpose()?
        else {
            continue;
        };
        let mut body = String::new();
        let mut rewritten = false;
        for line in source.lines() {
            if let Some(exec) = line.strip_prefix("Exec=")
                && exec
                    .split_whitespace()
                    .next()
                    .is_some_and(|program| is_brave(OsStr::new(program)))
            {
                writeln!(&mut body, "Exec={launcher} {exec}").unwrap();
                rewritten = true;
            } else if line == "DBusActivatable=true" {
                body.push_str("DBusActivatable=false\n");
            } else {
                writeln!(&mut body, "{line}").unwrap();
            }
        }
        if !rewritten {
            continue;
        }
        if !helper_ready {
            write_launcher(&launcher_path)?;
            helper_ready = true;
        }
        let text = format!("{MANAGED}{:x}\n{body}", md5::compute(&body));
        if previous.as_deref() != Some(&text) {
            crate::config::write_atomic(&dest, |mut file| Ok(file.write_all(text.as_bytes())?))?;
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

pub(crate) fn launch(command: Vec<OsString>) -> Result<()> {
    let (program, args) = command.split_first().context("Missing Brave executable")?;
    ensure!(
        is_brave(program),
        "The launcher requires the Brave executable"
    );
    let mut child = Command::new(program);
    let flags = args.iter().take_while(|arg| *arg != "--");
    let explicit = flags.filter_map(|arg| arg.to_str()).any(|flag| {
        let name = flag.split('=').next().unwrap_or(flag);
        matches!(
            name,
            "--proxy-server" | "--proxy-pac-url" | "--proxy-auto-detect" | "--no-proxy-server"
        )
    });
    if !explicit && let Ok(Some((endpoint, bypass))) = system_proxy::active_endpoint() {
        child.arg(format!("--proxy-server=http://{endpoint}"));
        if !bypass.is_empty()
            && !args.iter().any(|arg| {
                arg.to_str()
                    .is_some_and(|arg| arg.starts_with("--proxy-bypass-list"))
            })
        {
            child.arg(format!("--proxy-bypass-list={}", bypass.join(";")));
        }
    }
    Err(child.args(args).exec()).context("Could not launch Brave")
}
