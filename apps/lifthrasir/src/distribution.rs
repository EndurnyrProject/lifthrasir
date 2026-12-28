//! Select one source before plugins; only the host may publish a verified session.
use bevy::{
    prelude::*,
    tasks::{IoTaskPool, Task, futures::check_ready},
};
use lifthrasir_assets::source::{AssetsSection, SessionGate, register_distribution_source};
use lifthrasir_client::{
    core::{RetryDistribution, StartupStatus},
    infrastructure::config::{ClientConfig, Security, TrustedLogin, trusted_login},
};
use lifthrasir_client_ui::HairCatalog;
use lifthrasir_distribution::{
    Backend, DistributionError, NativeOptions, ProgressSink, Session, Trust, VerifyingKey,
    discover_seed, native_backend, pin, prepare_hybrid_checked, prepare_remote_with_progress,
};
use serde::Deserialize;
use std::{
    fs,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    time::{Instant, SystemTime, UNIX_EPOCH},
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
fn configure_with(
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
    let gate = register_distribution_source(app);
    app.insert_resource(Launch {
        gate,
        settings: Arc::new(settings),
        open: Arc::new(open),
        job: None,
    })
    .insert_resource(StartupStatus::Checking)
    .add_message::<RetryDistribution>()
    .add_systems(
        Update,
        (start, poll).chain().run_if(resource_exists::<Launch>),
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

#[derive(Resource)]
struct Launch {
    gate: SessionGate,
    settings: Arc<Online>,
    open: Arc<Open>,
    job: Option<Job>,
}
impl Drop for Launch {
    fn drop(&mut self) {
        self.gate.cancel();
    }
}

struct Job {
    task: Task<Result<Prepared, String>>,
    progress: Arc<Mutex<Option<StartupStatus>>>,
}
struct Prepared {
    session: Session,
    login: TrustedLogin,
    hair: HairCatalog,
}

/// Only one live attempt. Retry requests during a job or after activation are discarded.
fn start(
    mut launch: ResMut<Launch>,
    mut status: ResMut<StartupStatus>,
    mut retries: MessageReader<RetryDistribution>,
) {
    let retry = retries.read().count() > 0;
    let requested = matches!(*status, StartupStatus::Checking)
        || (retry && matches!(*status, StartupStatus::Blocked(_)));
    if launch.job.is_some() || !requested {
        return;
    }
    *status = StartupStatus::Checking;
    let settings = launch.settings.clone();
    let open = launch.open.clone();
    let progress = Arc::new(Mutex::new(None));
    let report = progress.clone();
    let task = IoTaskPool::get().spawn(async move {
        let started = Instant::now();
        prepare(&settings, &*open, |path, done, total| {
            *report.lock().unwrap() = Some(StartupStatus::Downloading {
                path: path.to_owned(),
                done,
                total,
                bytes_per_sec: (done as f64 / started.elapsed().as_secs_f64()) as u64,
            });
        })
        .await
    });
    launch.job = Some(Job { task, progress });
}

/// Forward completed work without queueing one event per installed file.
struct Progress<F>(F);
impl<F: Fn(&str, u64, u64) + Sync> ProgressSink for Progress<F> {
    fn report(&self, path: &str, done: u64, total: u64) -> Result<(), DistributionError> {
        (self.0)(path, done, total);
        Ok(())
    }
}

/// Bootstrap directly, without awaiting the pending Bevy reader.
async fn prepare(
    settings: &Online,
    open: &Open,
    report: impl Fn(&str, u64, u64) + Sync,
) -> Result<Prepared, String> {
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
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_err(|e| e.to_string())?
            .as_secs();
        let release = pin(&backend, &trust, now)
            .await
            .map_err(|e| format!("latest.json: {e}"))?;
        let session = prepare_remote_with_progress(backend, release, report)
            .await
            .map_err(|e| e.to_string())?;
        let hair = validate_bootstrap(&session)
            .await
            .map_err(|e| e.to_string())?;
        (session, hair)
    };
    Ok(Prepared {
        session,
        login,
        hair,
    })
}

const HAIR: &str = "ron/hair_paths.ron";

/// The publisher generates the hair catalog separately from the traced pak assets.
fn login_paths() -> impl Iterator<Item = &'static str> {
    lifthrasir_login_bootstrap::LOGIN_PATHS
        .iter()
        .copied()
        .chain([HAIR])
}

/// Both modes require the same login closure and a usable catalog.
async fn validate_bootstrap(session: &Session) -> Result<HairCatalog, DistributionError> {
    for path in login_paths() {
        if session
            .bootstrap_paths()
            .binary_search_by(|p| p.as_str().cmp(path))
            .is_err()
        {
            return Err(DistributionError::Delivery(format!(
                "Missing bootstrap path: {path}"
            )));
        }
    }
    let hair = session.read(HAIR).await?;
    HairCatalog::from_bootstrap(&hair).map_err(DistributionError::Delivery)
}

/// Commit to the world in one exclusive system, after validation has finished.
fn poll(world: &mut World) {
    let mut launch = world.resource_mut::<Launch>();
    let Some(job) = launch.job.as_mut() else {
        return;
    };
    let progress = job.progress.lock().unwrap().take();
    let Some(result) = check_ready(&mut job.task) else {
        if let Some(status) = progress {
            world.insert_resource(status);
        }
        return;
    };
    launch.job = None;
    let gate = launch.gate.clone();
    let outcome = result.and_then(|prepared| {
        world.insert_resource(prepared.hair);
        gate.ready(prepared.session).map_err(|e| e.to_string())?;
        world.insert_resource(prepared.login);
        Ok(())
    });
    match outcome {
        Ok(()) => {
            world.insert_resource(StartupStatus::Ready);
            world.remove_resource::<Launch>();
        }
        Err(reason) => world.insert_resource(StartupStatus::Blocked(reason)),
    }
}

#[cfg(test)]
mod tests;
