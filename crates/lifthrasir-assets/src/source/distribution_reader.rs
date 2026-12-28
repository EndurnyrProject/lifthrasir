//! Online `ro://` source. The host resolves startup exactly once, independently of Bevy reads.
use bevy::{
    app::App,
    asset::{
        AssetApp,
        io::{AssetReader, AssetReaderError, AssetSourceBuilder, PathStream, Reader, VecReader},
    },
};
use event_listener::Event;
use lifthrasir_distribution::{DistributionError, Session, normalize};
use std::{
    collections::BTreeSet,
    path::{Path, PathBuf},
    sync::{Arc, OnceLock},
};

#[derive(Default)]
struct State {
    result: OnceLock<Option<Session>>,
    changed: Event,
}

/// Shared between the host and all reader instances for a single launch.
#[derive(Clone)]
pub struct SessionGate(Arc<State>);

/// Register instead of the Local source, before adding AssetPlugin.
pub fn register_distribution_source(app: &mut App) -> SessionGate {
    let gate = SessionGate(Arc::default());
    let reader = gate.clone();
    app.register_asset_source(
        "ro",
        AssetSourceBuilder::new(move || Box::new(reader.clone())),
    );
    gate
}

impl SessionGate {
    /// Publish only a fully prepared session. Failed startup attempts leave the gate pending.
    pub fn ready(&self, session: Session) -> Result<(), DistributionError> {
        self.0
            .result
            .set(Some(session))
            .map_err(|_| DistributionError::InvalidData("ro session already settled"))?;
        self.0.changed.notify(usize::MAX);
        Ok(())
    }

    /// Wake all pending readers on terminal cancellation. A live session cannot be replaced.
    pub fn cancel(&self) {
        if self.0.result.set(None).is_ok() {
            self.0.changed.notify(usize::MAX);
        }
    }

    /// Subscribe before checking the value so activation cannot race registration.
    async fn session(&self, path: &Path) -> Result<&Session, AssetReaderError> {
        if self.0.result.get().is_none() {
            let listener = self.0.changed.listen();
            if self.0.result.get().is_none() {
                listener.await;
            }
        }
        self.0
            .result
            .get()
            .and_then(Option::as_ref)
            .ok_or_else(|| io(path, DistributionError::Cancelled))
    }

    /// A trailing separator excludes sibling prefixes and the directory name itself.
    async fn children(&self, path: &Path) -> Result<BTreeSet<PathBuf>, AssetReaderError> {
        let prefix = match text(path)?.trim_end_matches(['/', '\\']) {
            "" => String::new(),
            dir => format!("{}/", normalize(dir).map_err(|e| io(path, e))?),
        };
        let files = self
            .session(path)
            .await?
            .list(&prefix)
            .await
            .map_err(|e| io(path, e))?;
        Ok(files
            .iter()
            .filter_map(|file| file.strip_prefix(&prefix)?.split('/').next())
            .map(|child| Path::new(&prefix).join(child))
            .collect())
    }
}

/// Reject invalid UTF-8 rather than looking up a different path after lossy conversion.
fn text(path: &Path) -> Result<&str, AssetReaderError> {
    path.to_str()
        .ok_or_else(|| io(path, DistributionError::InvalidData("non-UTF-8 asset path")))
}

/// Only an authenticated missing row is NotFound. Failed partitions must surface as errors.
fn io(path: &Path, error: DistributionError) -> AssetReaderError {
    match error {
        DistributionError::NotFound(_) => AssetReaderError::NotFound(path.into()),
        e => AssetReaderError::Io(Arc::new(std::io::Error::other(format!(
            "ro://{}: {e}",
            path.display()
        )))),
    }
}

impl AssetReader for SessionGate {
    async fn read<'a>(&'a self, path: &'a Path) -> Result<impl Reader + 'a, AssetReaderError> {
        self.session(path)
            .await?
            .read(text(path)?)
            .await
            .map(VecReader::new)
            .map_err(|e| io(path, e))
    }
    async fn read_meta<'a>(&'a self, path: &'a Path) -> Result<impl Reader + 'a, AssetReaderError> {
        let meta = format!("{}.meta", text(path)?);
        self.session(path)
            .await?
            .read(&meta)
            .await
            .map(VecReader::new)
            .map_err(|e| io(Path::new(&meta), e))
    }
    async fn read_directory<'a>(
        &'a self,
        path: &'a Path,
    ) -> Result<Box<PathStream>, AssetReaderError> {
        Ok(Box::new(futures_lite::stream::iter(
            self.children(path).await?,
        )))
    }
    async fn is_directory<'a>(&'a self, path: &'a Path) -> Result<bool, AssetReaderError> {
        Ok(!self.children(path).await?.is_empty())
    }
}
