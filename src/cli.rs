pub(crate) mod proxy;

use crate::{
    config::{self, CONFIG},
    functions::file::profile,
    network::{brave, system_proxy, tun},
    service,
};
use anyhow::{Context, Result};
use clap::{Parser, Subcommand};

#[derive(Parser)]
#[command(version, about)]
pub(crate) struct Args {
    /// Load an alternate configuration directory
    #[arg(long, global = true)]
    pub config_dir: Option<std::path::PathBuf>,
    #[command(subcommand)]
    pub command: Option<Action>,
}

#[derive(Subcommand)]
pub(crate) enum Action {
    /// Run a command with the core's local proxy environment
    Proxy {
        #[command(subcommand)]
        command: proxy::ProxyCommand,
    },
    /// List, update or select a profile
    Profile {
        #[command(subcommand)]
        command: ProfileAction,
    },
    /// Start, stop or restart the selected core
    Service {
        #[command(subcommand)]
        command: ServiceAction,
    },
    /// Show or change the active core's routing mode
    Mode { mode: Option<service::Mode> },
    #[command(hide = true)]
    NetworkSync {
        owner: String,
        #[arg(requires = "path")]
        core: Option<crate::config::CoreType>,
        path: Option<std::path::PathBuf>,
    },
    #[command(hide = true)]
    NetworkRelease { owner: String },
}

#[derive(Subcommand)]
pub(crate) enum ProfileAction {
    List {
        #[arg(long)]
        name_only: bool,
    },
    Select {
        #[arg(long, short)]
        name: Option<String>,
    },
    Update {
        #[arg(long, short, group = "profiles", required_unless_present = "all")]
        name: Option<String>,
        #[arg(long, short, group = "profiles")]
        all: bool,
        #[arg(long)]
        with_proxy: bool,
    },
}

#[derive(Subcommand)]
pub(crate) enum ServiceAction {
    Start,
    Stop,
    Restart,
}

pub(crate) fn run(action: Action, config_dir: Option<std::path::PathBuf>) -> Result<()> {
    let action = match action {
        Action::Proxy {
            command: proxy::ProxyCommand::Brave { command },
        } => return brave::launch(command),
        Action::Proxy {
            command: proxy::ProxyCommand::Gate { listen, upstream },
        } => return crate::network::gate::serve(listen, upstream),
        Action::NetworkSync { owner, core, path } => {
            let (core, path) = match (core, path) {
                (Some(core), Some(path)) => (core, path),
                (None, None) => tun::requested_config()?,
                _ => anyhow::bail!("Missing proxy configuration"),
            };
            return system_proxy::on_start(&owner, core, &path);
        }
        Action::NetworkRelease { owner } => return system_proxy::release(&owner),
        action => action,
    };
    config::init(config_dir)?;
    match action {
        Action::Proxy {
            command: proxy::ProxyCommand::Run { command },
        } => proxy::run(command),
        Action::Profile { command } => {
            let _lock = config::operation_lock()?;
            match command {
                ProfileAction::List { name_only } => {
                    let mut profiles = profile::db::get_all();
                    profiles.sort_by(|left, right| left.name.cmp(&right.name));
                    for item in profiles {
                        if name_only {
                            println!("{}", item.name);
                        } else {
                            println!(
                                "{} {}",
                                item.name,
                                item.dtype.get_domain().unwrap_or_default()
                            );
                        }
                    }
                }
                ProfileAction::Select { name } => {
                    if let Some(name) = name {
                        let item = profile::db::get(&name).context("Profile not found")?;
                        tokio::runtime::Runtime::new()?.block_on(profile::select(item))?;
                    } else if let Some(item) = CONFIG.data.lock().unwrap().get_current() {
                        println!("{}", item.name);
                    }
                }
                ProfileAction::Update {
                    name, with_proxy, ..
                } => {
                    let profiles = if let Some(name) = name {
                        vec![profile::db::get(&name).context("Profile not found")?]
                    } else {
                        profile::db::get_all()
                    };
                    let runtime = tokio::runtime::Runtime::new()?;
                    for item in profiles {
                        let name = item.name.clone();
                        runtime.block_on(profile::update_profile(item, with_proxy))?;
                        println!("{name}");
                    }
                }
            }
            Ok(())
        }
        Action::Service { command } => {
            let _lock = config::operation_lock()?;
            let core = CONFIG.core_type();
            match command {
                ServiceAction::Start => service::start(core),
                ServiceAction::Stop => service::control(core, "stop"),
                ServiceAction::Restart => service::restart(core),
            }
        }
        Action::Mode { mode } => {
            if let Some(mode) = mode {
                service::set_mode(mode)?;
            } else {
                println!(
                    "{}",
                    service::live_config()?["mode"].as_str().unwrap_or_default()
                );
            }
            Ok(())
        }
        Action::NetworkSync { .. }
        | Action::NetworkRelease { .. }
        | Action::Proxy {
            command: proxy::ProxyCommand::Brave { .. } | proxy::ProxyCommand::Gate { .. },
        } => unreachable!(),
    }
}
