//! Desktop loader, installation-owned trust files and optional pak seeds.
use super::{Prepared, install, remote, validate_bootstrap};
use bevy::prelude::*;
use lifthrasir_assets::source::AssetsSection;
use lifthrasir_client::infrastructure::config::{ClientConfig, Security, trusted_login};
use lifthrasir_distribution::{
    Backend, DistributionError, NativeOptions, ProgressSink, Trust, VerifyingKey, discover_seed,
    native_backend, prepare_hybrid_checked,
};
use serde::Deserialize;
use std::{
    fs,
    path::{Path, PathBuf},
};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Loader {
    assets: Option<AssetsSection>,
    #[serde(default)]
    distribution: Mode,
}

#[derive(Deserialize, Default)]
#[serde(tag = "mode", rename_all = "lowercase", deny_unknown_fields)]
enum Mode {
    #[default]
    Local,
    Remote(Online),
    Hybrid(Online),
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Seed {
    path: PathBuf,
    #[serde(default)]
    required: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Online {
    base_url: String,
    channel: String,
    public_key: PathBuf,
    login: PathBuf,
    cache_dir: PathBuf,
    budget: u64,
    #[serde(default)]
    seeds: Vec<Seed>,
    #[serde(skip)]
    hybrid: bool,
}

/// Desktop trust paths are installation-owned, never resolved through ro://.
pub fn configure_assets(app: &mut App, loader: &Path) -> Result<(), String> {
    configure_with(app, loader, native_backend)
}

type Open = dyn Fn(NativeOptions) -> Result<Backend, DistributionError> + Send + Sync;

/// Keep backend construction off the main thread, including database recovery.
pub(super) fn configure_with(
    app: &mut App,
    loader: &Path,
    open: impl Fn(NativeOptions) -> Result<Backend, DistributionError> + Send + Sync + 'static,
) -> Result<(), String> {
    let config: Loader = read_config(loader)?;
    let mut settings = match config.distribution {
        Mode::Local => return crate::assets::configure_local(app, config.assets),
        Mode::Remote(settings) if !settings.seeds.is_empty() => {
            return Err("Only Hybrid accepts seeds".into());
        }
        Mode::Remote(settings) => settings,
        Mode::Hybrid(settings) => Online {
            hybrid: true,
            ..settings
        },
    };
    let root = loader.parent().ok_or("missing loader directory")?;
    settings.public_key = root.join(settings.public_key);
    settings.login = root.join(settings.login);
    settings.cache_dir = root.join(settings.cache_dir);
    for seed in &mut settings.seeds {
        seed.path = root.join(&seed.path);
    }
    install(
        app,
        Source {
            settings,
            open: Box::new(open),
        },
    );
    Ok(())
}

/// Include the installation path on all local configuration failures.
fn read_config<T: serde::de::DeserializeOwned>(path: &Path) -> Result<T, String> {
    let text = fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
    toml::from_str(&text).map_err(|e| format!("{}: {e}", path.display()))
}

fn read_bytes(path: &Path) -> Result<Vec<u8>, String> {
    fs::read(path).map_err(|e| format!("{}: {e}", path.display()))
}

pub(super) struct Source {
    settings: Online,
    open: Box<Open>,
}

/// Forward completed work without queueing one event per installed file.
struct Progress<F>(F);
impl<F: Fn(&str, u64, u64) + Sync> ProgressSink for Progress<F> {
    fn report(&self, path: &str, done: u64, total: u64) -> Result<(), DistributionError> {
        (self.0)(path, done, total);
        Ok(())
    }
}

impl Source {
    /// Open native storage off the main thread, including database recovery.
    pub(super) async fn prepare(
        &self,
        report: impl Fn(&str, u64, u64) + Sync,
    ) -> Result<Prepared, String> {
        let settings = &self.settings;
        let open = &self.open;
        let config: ClientConfig = read_config(&settings.login)?;
        let ca = match &config.server.security {
            Some(Security::PrivateCa { ca_certificate, .. }) => {
                Some(read_bytes(&settings.login.with_file_name(ca_certificate))?)
            }
            _ => None,
        };
        let login =
            trusted_login(config, ca).map_err(|e| format!("{}: {e}", settings.login.display()))?;
        let key = VerifyingKey::try_from(read_bytes(&settings.public_key)?.as_slice())
            .map_err(|e| format!("{}: {e}", settings.public_key.display()))?;
        let trust = Trust {
            channel: settings.channel.clone(),
            key,
        };
        let backend = open(NativeOptions {
            root: settings.base_url.clone(),
            directory: settings.cache_dir.clone(),
            scope: trust.scope(),
            budget: settings.budget,
        })
        .map_err(|e| e.to_string())?;
        let (session, hair) = if settings.hybrid {
            let mut seeds = Vec::new();
            let cache = settings.cache_dir.join("seeds");
            for seed in &settings.seeds {
                if let Some(inventory) =
                    discover_seed(&seed.path, &cache, seed.required).map_err(|e| e.to_string())?
                {
                    seeds.push(inventory);
                }
            }
            prepare_hybrid_checked(
                backend,
                &trust,
                &seeds,
                &Progress(report),
                validate_bootstrap,
            )
            .await
            .map_err(|e| e.to_string())?
        } else {
            remote(backend, &trust, report).await?
        };
        Ok(Prepared {
            session,
            login,
            hair,
        })
    }
}
