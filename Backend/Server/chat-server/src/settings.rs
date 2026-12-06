use std::env;
use std::fs;
use std::net::SocketAddr;
use std::path::PathBuf;

use serde::Deserialize;
use tracing::{info, warn};

use lib_axum_organizator::security::security_settings::SecurityConfig;
use lib_axum_organizator::settings::{FileStorage, PostgresConfig};

/// The settings of the chat service.
///
/// The database and identity blocks are the same types the other services read, so the login
/// cookie this service validates is the cookie the identity service minted. Only the chat
/// section is this service's own.
#[derive(Clone, Debug, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub api_ip: String,
    pub postgres: PostgresConfig,
    pub security: SecurityConfig,
    /// Where attachments live. The files are named by their uuid v7 and original extension.
    pub file_storage: FileStorage,
    /// Browser origins allowed to open the WebSocket. Empty disables the check, which is what
    /// local development uses.
    pub allowed_origins: Vec<String>,
    pub chat: ChatSettings,
    pub email: EmailSettings,
    pub push: PushSettings,
}

/// Web Push needs a `sub` claim the push service can contact if this deployment ever misbehaves.
#[derive(Clone, Debug, Deserialize)]
#[serde(default)]
pub struct PushSettings {
    pub subject: String,
}

impl Default for PushSettings {
    fn default() -> Self {
        Self {
            subject: "mailto:chat@organizator.ro".to_string(),
        }
    }
}

#[derive(Clone, Debug, Deserialize)]
#[serde(default)]
pub struct ChatSettings {
    /// The longest message body accepted, in characters. The wasm markdown renderer is the
    /// reader; this is the storage bound.
    pub max_message_chars: usize,
    /// The largest single attachment accepted, in bytes.
    pub max_attachment_bytes: usize,
    /// How many people one message may be addressed to.
    pub max_recipients: usize,
    /// How many messages the history endpoint returns when the caller does not say.
    pub history_limit: i64,
}

impl Default for ChatSettings {
    fn default() -> Self {
        Self {
            max_message_chars: 10_000,
            max_attachment_bytes: 25 * 1024 * 1024,
            max_recipients: 50,
            history_limit: 100,
        }
    }
}

/// Email delivery through an SMTP relay.
///
/// The client speaks plain SMTP without TLS or AUTH on purpose: it is meant for a relay on the
/// same host (Postfix, msmtp's daemon, a local mailer), which is the one configuration where a
/// password never has to be stored in this service. A deployment that relays to a remote server
/// needs a TLS-capable client, which is not this.
#[derive(Clone, Debug, Deserialize)]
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
            from_address: "chat@organizator.ro".to_string(),
        }
    }
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            api_ip: "127.0.0.1:8084".to_string(),
            postgres: PostgresConfig::default(),
            security: SecurityConfig::default(),
            file_storage: FileStorage {
                path: "/tmp/chat-files".to_string(),
            },
            allowed_origins: Vec::new(),
            chat: ChatSettings::default(),
            email: EmailSettings::default(),
            push: PushSettings::default(),
        }
    }
}

/// The first entry of systemd's colon-separated `STATE_DIRECTORY` list.
fn first_state_directory(value: Option<&str>) -> Option<&str> {
    let value = value?;
    value.split(':').find(|entry| !entry.is_empty())
}

impl Settings {
    pub fn api_ip(&self) -> SocketAddr {
        self.api_ip.parse().expect("api_ip is not a socket address")
    }

    /// `CONFIG_PATH`, then `./settings.toml`, then `/etc/chat-server/settings.toml`. The
    /// deployed unit passes the same name the executable has. Under systemd the attachment
    /// directory is then taken from `$STATE_DIRECTORY`; see `use_state_directory`.
    pub fn new() -> Self {
        let mut settings = Self::load();
        settings.use_state_directory();
        settings
    }

    fn load() -> Self {
        let paths = [
            env::var("CONFIG_PATH").ok().map(PathBuf::from),
            Some(PathBuf::from("settings.toml")),
            Some(PathBuf::from("/etc/chat-server/settings.toml")),
        ];
        for path in paths.into_iter().flatten() {
            if !path.exists() {
                continue;
            }
            match fs::read_to_string(&path) {
                Ok(text) => {
                    info!("Reading settings from {}", path.display());
                    return toml::from_str(&text)
                        .unwrap_or_else(|e| panic!("Could not parse {}: {e}", path.display()));
                }
                Err(e) => warn!("Could not read {}: {e}", path.display()),
            }
        }
        warn!("No chat settings file found; using defaults");
        Self::default()
    }

    /// The packaged unit declares `StateDirectory=chat-files`; systemd then passes its path in
    /// `STATE_DIRECTORY`. That directory is the one made writable under `ProtectSystem=strict`
    /// and kept across restarts, so it wins over the path in the settings file. A manual run has
    /// no `STATE_DIRECTORY` and keeps the configured path.
    ///
    /// The variable can name several directories separated by ':', in declaration order; the
    /// unit declares one. An empty list is ignored.
    fn use_state_directory(&mut self) {
        let value = env::var("STATE_DIRECTORY").ok();
        let Some(path) = first_state_directory(value.as_deref()) else {
            return;
        };
        info!(
            "Attachments are stored in the systemd state directory {path} (the settings path was {})",
            self.file_storage.path
        );
        self.file_storage.path = path.to_string();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_the_settings_file_shape() {
        let settings: Settings = toml::from_str(
            r#"
            api_ip = "127.0.0.1:9999"
            allowed_origins = ["https://example.test"]

            [postgres]
            host = "db.example.test"
            port = 5432
            user = "chat"
            password = "secret"
            dbname = "chat"
            application_name = "chat-server"

            [file_storage]
            path = "/tmp/chat"

            [chat]
            max_message_chars = 500
            max_attachment_bytes = 1024
            max_recipients = 3
            history_limit = 25

            [email]
            enabled = true
            smtp_host = "mail.example.test"
            smtp_port = 2525
            from_address = "chat@example.test"

            [security]
            public_key_url = "http://localhost:8080/public"
            "#,
        )
        .unwrap();
        assert_eq!(settings.api_ip().port(), 9999);
        assert_eq!(settings.chat.max_message_chars, 500);
        assert_eq!(settings.chat.max_recipients, 3);
        assert_eq!(settings.file_storage.path, "/tmp/chat");
        assert!(settings.email.enabled);
        assert_eq!(settings.email.smtp_port, 2525);
        assert_eq!(
            settings.security.public_key_url.as_deref(),
            Some("http://localhost:8080/public")
        );
    }

    #[test]
    fn email_is_off_by_default() {
        assert!(!EmailSettings::default().enabled);
    }

    #[test]
    fn the_state_directory_uses_its_first_entry() {
        assert_eq!(first_state_directory(None), None);
        assert_eq!(first_state_directory(Some("")), None);
        assert_eq!(
            first_state_directory(Some(":/var/lib/a:/var/lib/b")),
            Some("/var/lib/a")
        );
        assert_eq!(
            first_state_directory(Some("/var/lib/private/chat-files")),
            Some("/var/lib/private/chat-files")
        );
    }
}
