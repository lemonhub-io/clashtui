mod cli;
mod config;
#[cfg(feature = "desktop")]
mod desktop;
mod functions;
mod service;

fn main() -> anyhow::Result<()> {
    use clap::Parser;
    // Local configs and runtime files can contain subscription URLs and passwords.
    unsafe { libc::umask(0o077) };
    let args = cli::Args::parse();
    if let Some(command) = args.command {
        crate::config::init(args.config_dir)?;
        return cli::run(command);
    }

    #[cfg(feature = "desktop")]
    return desktop::run(args.config_dir);

    #[cfg(not(feature = "desktop"))]
    anyhow::bail!("The desktop feature is required to open LemonRoute")
}
