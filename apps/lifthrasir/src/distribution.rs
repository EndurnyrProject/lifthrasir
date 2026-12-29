//! Select one source before plugins; only the host may publish a verified session.
use bevy::{
    prelude::*,
    tasks::{IoTaskPool, Task, futures::check_ready},
};
use lifthrasir_assets::source::{SessionGate, register_distribution_source};
use lifthrasir_client::{
    core::{RetryDistribution, StartupStatus},
    infrastructure::config::TrustedLogin,
};
use lifthrasir_client_ui::HairCatalog;
use lifthrasir_data::{hair::HAIR_PATHS as HAIR, login::LOGIN_PATHS};
use lifthrasir_distribution::{
    Backend, DistributionError, Session, Trust, pin, prepare_remote_with_progress,
};
use std::sync::{Arc, Mutex};
use web_time::{Instant, SystemTime, UNIX_EPOCH};

#[cfg(not(target_arch = "wasm32"))]
mod native;
#[cfg(not(target_arch = "wasm32"))]
use native::Source;
#[cfg(not(target_arch = "wasm32"))]
pub use native::configure_assets;
#[cfg(target_arch = "wasm32")]
mod web;
#[cfg(target_arch = "wasm32")]
use web::Source;
#[cfg(target_arch = "wasm32")]
pub use web::configure_assets;

/// Register the reader before AssetPlugin. It stays pending until bootstrap succeeds.
fn install(app: &mut App, source: Source) {
    let gate = register_distribution_source(app);
    app.insert_resource(Launch {
        gate,
        source: Arc::new(source),
        job: None,
    })
    .insert_resource(StartupStatus::Checking)
    .add_message::<RetryDistribution>()
    .add_systems(
        Update,
        (start, poll).chain().run_if(resource_exists::<Launch>),
    );
}

#[derive(Resource)]
struct Launch {
    gate: SessionGate,
    source: Arc<Source>,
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
    let source = launch.source.clone();
    let progress = Arc::new(Mutex::new(None));
    let report = progress.clone();
    let task = IoTaskPool::get().spawn(async move {
        let started = Instant::now();
        source
            .prepare(|path, done, total| {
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

/// Pin one signed release and verify the login closure before exposing any reads.
async fn remote(
    backend: Backend,
    trust: &Trust,
    report: impl Fn(&str, u64, u64),
) -> Result<(Session, HairCatalog), String> {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|e| e.to_string())?
        .as_secs();
    let release = pin(&backend, trust, now)
        .await
        .map_err(|e| format!("latest.json: {e}"))?;
    let session = prepare_remote_with_progress(backend, release, report)
        .await
        .map_err(|e| e.to_string())?;
    let hair = validate_bootstrap(&session)
        .await
        .map_err(|e| e.to_string())?;
    Ok((session, hair))
}

/// The publisher generates the hair catalog separately from the traced pak assets.
fn login_paths() -> impl Iterator<Item = &'static str> {
    LOGIN_PATHS.iter().copied().chain([HAIR])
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

#[cfg(all(test, not(target_arch = "wasm32")))]
use native::configure_with;
#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests;
