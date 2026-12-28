use bevy::prelude::*;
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

impl ServerConfig {
    pub fn to_address(&self) -> String {
        format!("{}:{}", self.ip, self.port)
    }

    /// Resolve trust once from local assets, never from an advertised server address.
    pub fn trust(&self, source: &SharedCompositeAssetSource) -> Result<ServerTrust, String> {
        match &self.security {
            Some(Security::Development) => Ok(ServerTrust::Development),
            Some(Security::PublicCa { server_name }) => Ok(ServerTrust::PublicCa {
                server_name: server_name.clone(),
            }),
            Some(Security::PrivateCa {
                server_name,
                ca_certificate,
            }) => {
                let ca_pem = source
                    .0
                    .read()
                    .map_err(|_| "Cannot access CA assets")?
                    .load(ca_certificate)
                    .map_err(|e| format!("Cannot load ro://{ca_certificate}: {e}"))?;
                Ok(ServerTrust::PrivateCa {
                    server_name: server_name.clone(),
                    ca_pem,
                })
            }
            None if cfg!(debug_assertions) && self.ip == "127.0.0.1" => {
                Ok(ServerTrust::Development)
            }
            None => Ok(ServerTrust::PublicCa {
                server_name: self.ip.clone(),
            }),
        }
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
        Some(Security::Development) => ServerTrust::Development,
        Some(Security::PrivateCa {
            server_name,
            ca_certificate,
        }) => {
            if server_name.trim().is_empty() || ca_certificate.trim().is_empty() {
                return Err("Missing private CA server name or certificate path".into());
            }
            ServerTrust::PrivateCa {
                server_name: server_name.clone(),
                ca_pem: ca_pem
                    .filter(|pem| !pem.is_empty())
                    .ok_or_else(|| format!("Missing installed CA: {ca_certificate}"))?,
            }
        }
        Some(Security::PublicCa { server_name }) => {
            if server_name.trim().is_empty() {
                return Err("Missing public CA server name".into());
            }
            ServerTrust::PublicCa {
                server_name: server_name.clone(),
            }
        }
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
        assert!(toml::from_str::<ClientConfig>(config).is_err());
    }
}
