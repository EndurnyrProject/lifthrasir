use bevy::prelude::*;
#[cfg(not(target_arch = "wasm32"))]
use lifthrasir_assets::source::{AssetSource, SharedCompositeAssetSource};
use net_contract::commands::ServerTrust;
use serde::{Deserialize, Serialize};

#[derive(Asset, TypePath, Debug, Clone, Serialize, Deserialize)]
pub struct ClientConfig {
    pub server: ServerConfig,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "mode", rename_all = "snake_case", deny_unknown_fields)]
pub enum Security {
    Development,
    PublicCa {
        server_name: String,
    },
    PrivateCa {
        server_name: String,
        ca_certificate: String,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ServerConfig {
    pub ip: String,
    pub port: u16,
    #[serde(default = "default_client_version")]
    pub client_version: u32,
    pub security: Option<Security>,
}

fn default_client_version() -> u32 {
    20180620
}

impl Security {
    /// Map explicit settings to connection trust. `load_ca` receives the configured
    /// certificate path and returns its PEM bytes.
    fn trust(
        &self,
        load_ca: impl FnOnce(&str) -> Result<Vec<u8>, String>,
    ) -> Result<ServerTrust, String> {
        match self {
            Security::Development => Ok(ServerTrust::Development),
            Security::PublicCa { server_name } => {
                if server_name.trim().is_empty() {
                    return Err("Missing public CA server name".into());
                }
                Ok(ServerTrust::PublicCa {
                    server_name: server_name.clone(),
                })
            }
            Security::PrivateCa {
                server_name,
                ca_certificate,
            } => {
                if server_name.trim().is_empty() || ca_certificate.trim().is_empty() {
                    return Err("Missing private CA server name or certificate path".into());
                }
                Ok(ServerTrust::PrivateCa {
                    server_name: server_name.clone(),
                    ca_pem: load_ca(ca_certificate)?,
                })
            }
        }
    }
}

impl ServerConfig {
    pub fn to_address(&self) -> String {
        format!("{}:{}", self.ip, self.port)
    }

    /// Resolve trust once from local assets, never from an advertised server address.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn trust(&self, source: &SharedCompositeAssetSource) -> Result<ServerTrust, String> {
        let Some(security) = &self.security else {
            if cfg!(debug_assertions) && self.ip == "127.0.0.1" {
                return Ok(ServerTrust::Development);
            }
            return Ok(ServerTrust::PublicCa {
                server_name: self.ip.clone(),
            });
        };
        security.trust(|path| {
            source
                .0
                .read()
                .map_err(|_| "Cannot access CA assets")?
                .load(path)
                .map_err(|e| format!("Cannot load ro://{path}: {e}"))
        })
    }
}

/// Installation-owned login settings for online asset modes.
#[derive(Resource)]
pub struct TrustedLogin {
    pub(crate) server: ServerConfig,
    pub(crate) trust: ServerTrust,
}

/// Resolve online trust without access to any content source.
pub fn trusted_login(
    config: ClientConfig,
    ca_pem: Option<Vec<u8>>,
) -> Result<TrustedLogin, String> {
    let server = config.server;
    if server.ip.trim().is_empty() || server.port == 0 {
        return Err("Missing login server address or port".into());
    }
    let trust = match &server.security {
        Some(security) => security.trust(|path| {
            ca_pem
                .filter(|pem| !pem.is_empty())
                .ok_or_else(|| format!("Missing installed CA: {path}"))
        })?,
        None => ServerTrust::PublicCa {
            server_name: server.ip.clone(),
        },
    };
    Ok(TrustedLogin { server, trust })
}

impl Default for ClientConfig {
    fn default() -> Self {
        Self {
            server: ServerConfig {
                ip: "127.0.0.1".to_string(),
                port: 6900,
                client_version: default_client_version(),
                security: None,
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn private_trust_requires_an_explicit_anchor() {
        let config = "[server]\nip = '127.0.0.1'\nport = 6900\n[server.security]\nmode = 'private_ca'\nserver_name = 'game.example'";
        let error = toml::from_str::<ClientConfig>(config).unwrap_err();
        assert!(error.to_string().contains("ca_certificate"), "{error}");
    }

    #[test]
    fn explicit_trust_requires_a_server_name() {
        let no_ca = |_: &str| -> Result<Vec<u8>, String> { panic!("name is checked first") };
        let public = Security::PublicCa {
            server_name: " ".into(),
        };
        assert_eq!(
            public.trust(no_ca).unwrap_err(),
            "Missing public CA server name"
        );
        let private = Security::PrivateCa {
            server_name: String::new(),
            ca_certificate: "config/certs/ca.pem".into(),
        };
        assert_eq!(
            private.trust(no_ca).unwrap_err(),
            "Missing private CA server name or certificate path"
        );
    }
}
