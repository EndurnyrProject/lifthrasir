//! Browser destinations come from the trusted application, not server redirects.
use std::collections::HashMap;

use bevy::prelude::*;
use net_contract::commands::ServerTrust;
use serde::Deserialize;
use url::Url;

/// The page installs `webtransport.toml` at startup. Map each advertised zone's
/// `ip:port` to its own HTTPS listener in `[routes]`, including transfer targets.
/// The listener must use the login identity or the installed development hash.
#[derive(Resource, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WebTransportRoutes {
    routes: HashMap<String, String>,
    #[serde(default)]
    development_certificate_hash: Option<[u8; 32]>,
}

impl WebTransportRoutes {
    /// A native address is only a lookup key. Never send credentials to a URL supplied by a peer.
    fn resolve(&self, addr: &str, trust: &ServerTrust) -> Result<Url, String> {
        let destination = self
            .routes
            .get(addr)
            .ok_or_else(|| format!("No WebTransport route for {addr}"))?;
        let url = Url::parse(destination)
            .map_err(|e| format!("Invalid WebTransport URL for {addr}: {e}"))?;
        if url.scheme() != "https"
            || !url.username().is_empty()
            || url.password().is_some()
            || url.query().is_some()
            || url.fragment().is_some()
        {
            return Err(format!(
                "Expected an HTTPS endpoint without credentials, query or fragment for {addr}"
            ));
        }
        match trust {
            ServerTrust::PublicCa { server_name } => {
                if url.host_str().is_some_and(|host| host.eq_ignore_ascii_case(server_name)) {
                    return Ok(url);
                }
                Err(format!("WebTransport hostname differs from the login identity for {addr}"))
            }
            ServerTrust::PrivateCa { .. } => Err(
                "Install the CA in the browser and select public_ca. WebTransport cannot use a custom CA PEM".into(),
            ),
            ServerTrust::Development if self.development_certificate_hash.is_some() => Ok(url),
            ServerTrust::Development => Err("WebTransport development requires a trusted certificate hash".into()),
        }
    }
}

#[cfg(target_arch = "wasm32")]
use bevy_quinnet::client::{
    ClientConnectionConfiguration, ClientConnectionConfigurationDefaultables, QuinnetClient,
    certificate::CertificateVerificationMode,
};

#[cfg(target_arch = "wasm32")]
#[derive(Resource)]
#[bevy_auto_plugin::prelude::auto_init_resource(plugin = crate::AesirNetPlugin)]
pub struct SessionSecurity {
    routes: WebTransportRoutes,
    trust: Option<ServerTrust>,
}

#[cfg(target_arch = "wasm32")]
impl FromWorld for SessionSecurity {
    fn from_world(world: &mut World) -> Self {
        Self {
            routes: world
                .remove_resource::<WebTransportRoutes>()
                .unwrap_or_default(),
            trust: None,
        }
    }
}

#[cfg(target_arch = "wasm32")]
impl SessionSecurity {
    pub fn login(
        &mut self,
        client: &mut QuinnetClient,
        addr: &str,
        trust: &ServerTrust,
    ) -> Result<(), String> {
        self.trust = None;
        self.open(client, addr, trust)?;
        self.trust = Some(trust.clone());
        Ok(())
    }

    pub fn connect(&self, client: &mut QuinnetClient, addr: &str) -> Result<(), String> {
        self.open(
            client,
            addr,
            self.trust.as_ref().ok_or("Missing login trust policy")?,
        )
    }

    fn open(
        &self,
        client: &mut QuinnetClient,
        addr: &str,
        trust: &ServerTrust,
    ) -> Result<(), String> {
        let addr_config = self.routes.resolve(addr, trust)?;
        let cert_mode = match (trust, self.routes.development_certificate_hash) {
            (ServerTrust::Development, Some(hash)) => {
                CertificateVerificationMode::ServerCertificateHashes(vec![hash])
            }
            _ => CertificateVerificationMode::SignedByCertificateAuthority,
        };
        client.close_all_connections();
        client
            .open_connection(ClientConnectionConfiguration {
                addr_config,
                cert_mode,
                defaultables: ClientConnectionConfigurationDefaultables {
                    send_channels_cfg: crate::channels::send_channels_config(),
                    ..Default::default()
                },
            })
            .map(|_| ())
            .map_err(|e| e.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn browser_trust_cannot_fall_back_to_unverified_connections() {
        let addr = "127.0.0.1:6900";
        let mut routes = WebTransportRoutes::default();
        routes
            .routes
            .insert(addr.into(), "https://localhost:6901/aesir".into());
        assert!(routes.resolve(addr, &ServerTrust::Development).is_err());
        routes.development_certificate_hash = Some([7; 32]);
        assert!(routes.resolve(addr, &ServerTrust::Development).is_ok());
        let private = ServerTrust::PrivateCa {
            server_name: "localhost".into(),
            ca_pem: vec![],
        };
        assert!(routes.resolve(addr, &private).is_err());
        routes
            .routes
            .insert(addr.into(), "http://localhost:6901/aesir".into());
        assert!(routes.resolve(addr, &ServerTrust::Development).is_err());
    }

    #[test]
    fn zone_transfers_require_a_route_for_each_advertised_address() {
        let routes: WebTransportRoutes = toml::from_str(
            r#"
            [routes]
            "10.0.0.1:5121" = "https://game.example/east"
            "10.0.0.2:5121" = "https://game.example/west"
            "#,
        )
        .unwrap();
        let trust = ServerTrust::PublicCa {
            server_name: "game.example".into(),
        };
        assert_eq!(
            routes.resolve("10.0.0.1:5121", &trust).unwrap().path(),
            "/east"
        );
        assert_eq!(
            routes.resolve("10.0.0.2:5121", &trust).unwrap().path(),
            "/west"
        );
        assert!(routes.resolve("10.0.0.3:5121", &trust).is_err());
        assert!(routes.resolve("https://game.example/east", &trust).is_err());
    }

    #[test]
    fn browser_handoffs_use_only_installed_routes_and_the_login_identity() {
        let routes: WebTransportRoutes = toml::from_str(
            r#"
            [routes]
            "127.0.0.1:6900" = "https://127.0.0.1:6901/aesir"
            "127.0.0.1:6121" = "https://127.0.0.1:6122/aesir"
            "127.0.0.1:5121" = "https://127.0.0.1:5122/aesir"
        "#,
        )
        .unwrap();
        let trust = ServerTrust::PublicCa {
            server_name: "127.0.0.1".into(),
        };
        for (port, web_port) in [(6900, 6901), (6121, 6122), (5121, 5122)] {
            let url = routes
                .resolve(&format!("127.0.0.1:{port}"), &trust)
                .unwrap();
            assert_eq!(url.as_str(), format!("https://127.0.0.1:{web_port}/aesir"));
        }
        assert!(routes.resolve("elsewhere:5121", &trust).is_err());
        let other = ServerTrust::PublicCa {
            server_name: "other.example".into(),
        };
        assert!(routes.resolve("127.0.0.1:5121", &other).is_err());
    }
}
