pub(crate) mod brave;
pub(crate) mod gate;
pub(crate) mod system_proxy;
pub(crate) mod tun;

use anyhow::{Context, Result};
use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
};

fn home() -> Result<PathBuf> {
    std::env::var_os("HOME")
        .map(PathBuf::from)
        .context("Missing home directory")
}

// The system and user service managers need the same location even when
// the desktop session supplies different XDG environment variables.
fn state_dir() -> Result<PathBuf> {
    let directory = home()?.join(".local/state/lemonroute");
    fs::create_dir_all(&directory)?;
    Ok(directory)
}

fn read_state<T: serde::de::DeserializeOwned>(path: &Path) -> Result<Option<T>> {
    match fs::File::open(path) {
        Ok(file) => Ok(Some(serde_json::from_reader(file)?)),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error.into()),
    }
}

fn write_state(path: &Path, data: &impl serde::Serialize) -> Result<()> {
    crate::config::write_atomic(path, |mut file| {
        serde_json::to_writer(&mut file, data)?;
        Ok(file.write_all(b"\n")?)
    })
}
