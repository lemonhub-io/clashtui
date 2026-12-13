use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, clap::ValueEnum)]
#[serde(rename_all = "kebab-case")]
#[derive(Default)]
pub enum CoreType {
    #[serde(rename = "mihomo")]
    #[default]
    Mihomo,
    #[serde(rename = "singbox")]
    #[value(name = "sing-box")]
    Singbox,
}
impl std::fmt::Display for CoreType {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            CoreType::Mihomo => write!(f, "mihomo"),
            CoreType::Singbox => write!(f, "sing-box"),
        }
    }
}

#[derive(Debug, Clone, Deserialize, Serialize, Default)]
#[serde(default)]
pub struct CoreConfig {
    pub config_dir: String,
    pub bin_path: String,
    pub config_path: String,
}

#[derive(Debug, Clone, Deserialize, Serialize, Default)]
#[serde(default)]
pub struct CoreServiceConfig {
    pub service_name: String,
    /// Controls --user flag (systemd user service) and whether sudo prefix is needed.
    /// When false, `sudo -n true` is used to detect NOPASSWD and skip password prompt.
    pub is_user: bool,
    /// Init system controller override. Supported values: `"systemd"`, `"openrc"`.
    /// When absent or unrecognized, the compile-time platform default is used.
    /// Non-Linux platforms ignore this field.
    pub service_controller: Option<String>,
}

#[derive(Debug, Clone, Deserialize, Serialize, Default)]
#[serde(default)]
pub struct MihomoSection {
    #[serde(default)]
    pub core: CoreConfig,
    #[serde(default)]
    pub core_service: CoreServiceConfig,
}

#[derive(Debug, Clone, Deserialize, Serialize, Default)]
#[serde(default)]
pub struct SingboxSection {
    #[serde(default)]
    pub core: CoreConfig,
    #[serde(default)]
    pub core_service: CoreServiceConfig,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(default)]
pub struct ConfigFile {
    pub mihomo: MihomoSection,
    pub singbox: SingboxSection,
    pub timeout: Option<u64>,
    pub extra: Extra,
}
impl Default for ConfigFile {
    fn default() -> Self {
        let is_legacy = super::config_dir_path()
            .file_name()
            .is_some_and(|n| n == "clashtui");
        let home = std::env::var("HOME").unwrap_or_default();
        let brand = if is_legacy { "clashtui" } else { "lemonroute" };
        let base = format!("{home}/.local/{brand}");
        Self {
            mihomo: MihomoSection {
                core: CoreConfig {
                    config_dir: format!("{base}/mihomo/config"),
                    bin_path: format!("{base}/mihomo/mihomo"),
                    config_path: format!("{base}/mihomo/config/config.yaml"),
                },
                core_service: CoreServiceConfig {
                    service_name: format!("{brand}_mihomo"),
                    is_user: true,
                    service_controller: None,
                },
            },
            singbox: SingboxSection {
                core: CoreConfig {
                    config_dir: format!("{base}/sing-box/config"),
                    bin_path: format!("{base}/sing-box/sing-box"),
                    config_path: format!("{base}/sing-box/config/config.json"),
                },
                core_service: CoreServiceConfig {
                    service_name: format!("{brand}_singbox"),
                    is_user: true,
                    service_controller: None,
                },
            },
            timeout: Some(5),
            extra: Extra::default(),
        }
    }
}

#[derive(Debug, Clone, Deserialize, Serialize, Default)]
#[serde(default)]
pub struct Extra {
    #[serde(flatten)]
    settings: serde_yml::Mapping,
}

#[derive(Debug, serde:: Deserialize)]
#[serde(rename_all = "kebab-case")]
/// Get necessary info
pub struct BasicInfo {
    external_controller: String,
    mixed_port: Option<u32>,
    port: Option<u32>,
    socks_port: Option<u32>,
    pub secret: Option<String>,
    pub global_ua: Option<String>,
}

impl BasicInfo {
    const LOCALHOST: &str = "127.0.0.1";

    pub fn get_external_controller(&self) -> String {
        let str = match self.external_controller.strip_prefix("http://") {
            Some(str) => str,
            None => self.external_controller.as_str(),
        };
        if let Some(after) = str.strip_prefix("0.0.0.0") {
            format!("http://{}{}", Self::LOCALHOST, after)
        } else {
            format!("http://{}", str)
        }
    }
    pub fn get_proxy_addr(&self) -> Option<String> {
        match self.mixed_port.or(self.port) {
            Some(p) => Some(format!("http://{}:{p}", Self::LOCALHOST)),
            None => self
                .socks_port
                .map(|p| format!("socks5://{}:{p}", Self::LOCALHOST)),
        }
    }
}
