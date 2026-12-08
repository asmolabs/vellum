use crate::sync::CloudSyncConfig;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

/// Profil de connexion local persisté dans `connection.json` (lu avant l'ouverture de la base).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ConnectionProfile {
    pub database_url: Option<String>,
    pub library_path: Option<String>,
    #[serde(default)]
    pub server_url: Option<String>,
    #[serde(default)]
    pub server_token: Option<String>,
}

pub fn default_data_dir() -> PathBuf {
    std::env::var("VELLUM_DATA_DIR")
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .map_or_else(
            || {
                dirs::home_dir()
                    .unwrap_or_else(|| PathBuf::from("."))
                    .join(".vellum")
            },
            PathBuf::from,
        )
}

pub fn load_connection_profile(data_dir: &Path) -> ConnectionProfile {
    let path = data_dir.join("connection.json");
    let Ok(raw) = std::fs::read_to_string(path) else {
        return ConnectionProfile::default();
    };
    serde_json::from_str(&raw).unwrap_or_default()
}

pub fn save_connection_profile(
    data_dir: &Path,
    profile: &ConnectionProfile,
) -> std::io::Result<()> {
    if !data_dir.exists() {
        std::fs::create_dir_all(data_dir)?;
    }
    let path = data_dir.join("connection.json");
    let json = serde_json::to_string_pretty(profile).map_err(std::io::Error::other)?;
    std::fs::write(&path, json)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600))?;
    }
    Ok(())
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LitestreamConfig {
    pub enabled: bool,
    pub replica_type: String,
    pub replica_path: PathBuf,
    pub binary_path: String,
}

impl Default for LitestreamConfig {
    fn default() -> Self {
        let home = dirs::home_dir().unwrap_or_else(|| PathBuf::from("."));
        Self {
            enabled: false,
            replica_type: "file".to_string(),
            replica_path: home.join(".vellum").join("backups"),
            binary_path: "litestream".to_string(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SmtpConfig {
    pub enabled: bool,
    pub host: String,
    pub port: u16,
    pub username: String,
    pub password: String,
    pub from_address: String,
    pub kindle_email: String,
}

impl Default for SmtpConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            host: "smtp.gmail.com".to_string(),
            port: 587,
            username: String::new(),
            password: String::new(),
            from_address: String::new(),
            kindle_email: String::new(),
        }
    }
}

fn default_opds_enabled() -> bool {
    true
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AppConfig {
    pub library_path: PathBuf,
    pub plugins_path: PathBuf,
    pub database_path: PathBuf,
    #[serde(default)]
    pub database_url: Option<String>,
    #[serde(default)]
    pub server_url: Option<String>,
    #[serde(default)]
    pub server_token: Option<String>,
    pub opds_port: u16,
    #[serde(default = "default_opds_enabled")]
    pub opds_enabled: bool,
    pub litestream: LitestreamConfig,
    pub cloud_sync: CloudSyncConfig,
    pub smtp: SmtpConfig,
}

impl Default for AppConfig {
    fn default() -> Self {
        let home = dirs::home_dir().unwrap_or_else(|| PathBuf::from("."));
        let vellum_dir = home.join(".vellum");
        Self::with_dirs(vellum_dir.clone(), vellum_dir.join("library"))
    }
}

impl AppConfig {
    pub fn with_dirs(data_dir: PathBuf, library_path: PathBuf) -> Self {
        Self {
            library_path,
            plugins_path: data_dir.join("plugins"),
            database_path: data_dir.join("metadata.db"),
            database_url: None,
            server_url: None,
            server_token: None,
            opds_port: 8085,
            opds_enabled: true,
            litestream: LitestreamConfig::default(),
            cloud_sync: CloudSyncConfig::default(),
            smtp: SmtpConfig::default(),
        }
    }

    pub fn from_env() -> Self {
        let data_dir = default_data_dir();
        let profile = load_connection_profile(&data_dir);

        let env_library = std::env::var("VELLUM_LIBRARY_DIR")
            .ok()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .map(PathBuf::from);
        let library_path = env_library
            .or_else(|| {
                profile
                    .library_path
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(PathBuf::from)
            })
            .unwrap_or_else(|| data_dir.join("library"));

        let mut cfg = Self::with_dirs(data_dir, library_path);

        if let Some(port) = std::env::var("VELLUM_OPDS_PORT")
            .ok()
            .and_then(|s| s.trim().parse::<u16>().ok())
        {
            cfg.opds_port = port;
        }

        if let Ok(val) = std::env::var("VELLUM_OPDS_ENABLED") {
            let lower = val.trim().to_ascii_lowercase();
            cfg.opds_enabled = !matches!(lower.as_str(), "0" | "false" | "no" | "off");
        }

        cfg.database_url = std::env::var("VELLUM_DATABASE_URL")
            .ok()
            .or_else(|| std::env::var("DATABASE_URL").ok())
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .or_else(|| {
                profile
                    .database_url
                    .map(|s| s.trim().to_string())
                    .filter(|s| !s.is_empty())
            });

        cfg.server_url = std::env::var("VELLUM_SERVER_URL")
            .ok()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .or_else(|| {
                profile
                    .server_url
                    .map(|s| s.trim().to_string())
                    .filter(|s| !s.is_empty())
            });

        cfg.server_token = std::env::var("VELLUM_SERVER_TOKEN")
            .ok()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .or_else(|| {
                profile
                    .server_token
                    .map(|s| s.trim().to_string())
                    .filter(|s| !s.is_empty())
            });

        cfg
    }
}
