//! Browser startup uses only the trusted page's settings and the signed remote source.
use super::{Prepared, install, remote};
use bevy::prelude::App;
use lifthrasir_client::infrastructure::config::{ClientConfig, ServerConfig, trusted_login};
use lifthrasir_distribution::{Trust, VerifyingKey, WebOptions, web_backend};
use serde::Deserialize;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Config {
    distribution: Distribution,
    server: ServerConfig,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Distribution {
    base_url: String,
    channel: String,
    budget: u32,
    memory: u32,
}

pub(super) struct Source {
    config: Config,
    trust: Trust,
}

/// The public key and game server identity must not come from the asset host.
pub fn configure_assets(app: &mut App, settings: &str, public_key: &[u8]) -> Result<(), String> {
    let config: Config = toml::from_str(settings).map_err(|e| format!("client.toml: {e}"))?;
    let trust = Trust {
        channel: config.distribution.channel.clone(),
        key: VerifyingKey::try_from(public_key).map_err(|e| format!("publisher.pub: {e}"))?,
    };
    install(app, Source { config, trust });
    Ok(())
}

impl Source {
    /// Reopen the browser store and revalidate the signed pointer on every attempt.
    pub(super) async fn prepare(
        &self,
        report: impl Fn(&str, u64, u64),
    ) -> Result<Prepared, String> {
        let login = trusted_login(
            ClientConfig {
                server: self.config.server.clone(),
            },
            None,
        )?;
        let settings = &self.config.distribution;
        let backend = web_backend(WebOptions {
            scope: self.trust.scope(),
            root: settings.base_url.clone(),
            budget: settings.budget,
            memory: settings.memory,
        })
        .await
        .map_err(|e| e.to_string())?;
        let (session, hair) = remote(backend, &self.trust, report).await?;
        Ok(Prepared {
            session,
            login,
            hair,
        })
    }
}
