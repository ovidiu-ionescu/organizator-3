use std::net::SocketAddr;

use serde::Deserialize;
use tracing::{debug, trace};
use tracing::{info, warn};

/// Read the settings file and return a Settings struct.
///

#[derive(Deserialize, Clone, Debug)]
#[serde(default)]
pub struct PostgresConfig {
    pub user: String,
    pub password: String,
    pub host: String,
    pub port: u16,
    pub dbname: String,
    // The name of the application as it will appear in the Postgres logs.
    pub application_name: String,
}

#[derive(Deserialize, Clone, Debug)]
pub struct FileStorage {
    pub path: String,
}

/// Email delivery through an SMTP relay. The same settings the chat service uses for its
/// notifications: plain SMTP to a relay on the same host, no TLS or AUTH. See email.rs.
#[derive(Deserialize, Clone, Debug)]
#[serde(default)]
pub struct EmailSettings {
    pub enabled: bool,
    pub smtp_host: String,
    pub smtp_port: u16,
    pub from_address: String,
}

impl Default for EmailSettings {
    fn default() -> Self {
        Self {
            enabled: false,
            smtp_host: "127.0.0.1".to_string(),
            smtp_port: 25,
            from_address: "no-reply@organizator.ro".to_string(),
        }
    }
}

/// This will be inside the AppState
#[derive(Deserialize, Clone, Debug)]
#[serde(default)]
pub struct Settings {
    pub name: String,
    pub api_ip: String,
    pub metrics_ip: String,
    pub postgres: PostgresConfig,
    pub security: SecurityConfig,
    pub file_storage: FileStorage,
    pub swagger_path: String,
    /// The origin the browser-facing links in emails point at (no trailing slash).
    pub public_url: String,
    /// Where transactional email (password reset, email verification) is sent through.
    pub email: EmailSettings,
}

#[must_use]
fn read_config() -> Settings {
    let Some(config_string) = get_config_content() else {
        warn!("Could not open config file, using defaults");
        return Settings::default();
    };
    let config: Settings = parse_config(&config_string);
    debug!("Config file read {:?}", config);
    config
}

#[must_use]
fn parse_config(text: &str) -> Settings {
    toml::from_str(text).unwrap()
}

impl Settings {
    pub fn api_ip(&self) -> SocketAddr {
        self.api_ip.parse().unwrap()
    }

    pub fn metrics_ip(&self) -> SocketAddr {
        self.metrics_ip.parse().unwrap()
    }

    pub fn new() -> Settings {
        read_config()
    }
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            name: "organizator".to_string(),
            api_ip: "127.0.0.1:3000".to_string(),
            metrics_ip: "127.0.0.1:3001".to_string(),
            postgres: PostgresConfig::default(),
            security: SecurityConfig::default(),
            file_storage: FileStorage {
                path: "/tmp".to_string(),
            },
            swagger_path: "/swagger-ui".to_string(),
            public_url: "https://organizator.ro".to_string(),
            email: EmailSettings::default(),
        }
    }
}

impl Default for PostgresConfig {
    fn default() -> Self {
        trace!("Get default settings for PostgresConfig");
        let pwd_env_var = "POSTGRES_PASSWORD";
        let postgres_password = get_secret("postgres_password").unwrap_or_else(
          |e| std::env::var(pwd_env_var).unwrap_or_else(|_| panic!("Could not get postgres password from secrets: 「{e}」 or from environment variable {pwd_env_var} while getting default settings")
        ));
        PostgresConfig {
            user: "postgres".to_string(),
            password: postgres_password,
            host: "postgres_server".to_string(),
            port: 5432,
            dbname: "postgres".to_string(),
            application_name: "organizator".to_string(),
        }
    }
}

// test module
#[cfg(test)]
mod tests {
    use super::*;
    use indoc::indoc;

    #[test]
    fn test_read_config() {
        let config = read_config();
        assert_eq!(config.api_ip, "127.0.0.1:3000");
    }

    #[test]
    fn test_parse_config() {
        let config = parse_config(indoc! {r#"
            [postgres]
            user = "user"
            password = "password"
            host = "host"
            port = 5432
            dbname = "db"
        "#});
        assert_eq!(config.postgres.user, "user");
    }
}

use std::env;
use std::fs;
use std::path::{Path, PathBuf};

use crate::security::security_settings::SecurityConfig;

/// Read a secret by name.
///
/// `SECRET_OVERRIDE_PATH` is the local-development directory; otherwise the systemd
/// `$CREDENTIALS_DIRECTORY` is used, which is where `LoadCredentialEncrypted=` puts the file
/// named in the unit. The file's contents are trimmed.
pub fn get_secret(secret_name: &str) -> Result<String, Box<dyn std::error::Error>> {
    // 1. Priority: Manual override for local development
    if let Ok(override_path) = env::var("SECRET_OVERRIDE_PATH") {
        let path = Path::new(&override_path).join(secret_name);
        return Ok(fs::read_to_string(path)?.trim().to_string());
    }

    // 2. systemd standard: $CREDENTIALS_DIRECTORY
    // This works for both --system and --user services automatically
    if let Ok(creds_dir) = env::var("CREDENTIALS_DIRECTORY") {
        let path = PathBuf::from(creds_dir).join(secret_name);
        if path.exists() {
            info!("Reading secret from : {:?}", path);
            return Ok(fs::read_to_string(path)?.trim().to_string());
        }
    }

    Err("Secret not found in override or systemd credentials directory".into())
}

fn get_config_content() -> Option<String> {
    let file_name = "settings.toml";
    let app_name = get_app_name().to_lowercase().replace(" ", "_");
    debug!("App name for config paths: {}", app_name);
    // make  a list of possible config paths in order of priority
    let possible_paths = [
        env::var("CONFIG_PATH").ok().map(|s| PathBuf::from(&s)),
        Some(PathBuf::from(file_name)),
        dirs::config_local_dir()
            .map(|p| p.join(&app_name))
            .map(|p| p.join(file_name)),
        Some(PathBuf::from("/etc"))
            .map(|p| p.join(&app_name))
            .map(|p| p.join(file_name)),
    ];

    debug!("Possible config paths: {:?}", possible_paths);
    possible_paths
        .iter()
        .flatten() // get content out, skip nones
        .find(|p| p.exists())?
        .to_str()
        .and_then(|p| {
            info!("Trying to read config from: {:?}", p);
            fs::read_to_string(p).ok()
        })
}

fn get_app_name() -> String {
    let exe = env::current_exe()
        .ok()
        .and_then(|p| p.file_stem()?.to_str().map(|s| s.to_string()));

    env::var("APP_NAME")
        .unwrap_or_else(|_| exe.unwrap_or_else(|| "organizator_unknown_app".to_string()))
}
