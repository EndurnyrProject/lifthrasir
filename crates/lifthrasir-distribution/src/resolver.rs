//! Verified object resolution for Remote and fully installed Hybrid sessions.
use crate::{
    Backend, ContentId, DistributionError as Error, Entry, Release, Request, StoreOp, StoreReply,
    decode_object, identify,
};
use async_lock::OnceCell;
use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
};

type Transfer = OnceCell<Result<Vec<u8>, Error>>;
type Pending = Mutex<HashMap<ContentId, Arc<Transfer>>>;

/// The session retains only mandatory bootstrap data and active transfers in memory.
pub struct Session {
    release: Release,
    backend: Backend,
    bootstrap: HashMap<ContentId, Vec<u8>>,
    pending: Pending,
    #[cfg(all(feature = "native", not(target_arch = "wasm32")))]
    installed: Option<(std::path::PathBuf, Arc<std::fs::File>)>,
}

/// Last waiter removes the shared result even when a caller drops its future.
struct Waiter<'a> {
    pending: &'a Pending,
    id: ContentId,
    cell: Arc<Transfer>,
}
impl Drop for Waiter<'_> {
    fn drop(&mut self) {
        let mut pending = self.pending.lock().unwrap();
        if Arc::strong_count(&self.cell) == 2 {
            pending.remove(&self.id);
        }
    }
}

/// Do not expose a session before every declared path has resolved and verified.
pub async fn prepare_remote(backend: Backend, release: Release) -> Result<Session, Error> {
    prepare_remote_with_progress(backend, release, |_, _, _| {}).await
}

/// Report verified bootstrap work in encoded bytes, including cache hits.
pub async fn prepare_remote_with_progress(
    backend: Backend,
    release: Release,
    mut progress: impl FnMut(&str, u64, u64),
) -> Result<Session, Error> {
    let mut session = Session {
        backend,
        release,
        bootstrap: HashMap::new(),
        pending: Pending::default(),
        #[cfg(all(feature = "native", not(target_arch = "wasm32")))]
        installed: None,
    };
    let mut entries = Vec::new();
    let mut total = 0u64;
    for path in &session.release.manifest().bootstrap {
        let entry = session.member(path).await?;
        total = total
            .checked_add(entry.transfer_size)
            .ok_or(Error::InvalidData("bootstrap size overflow"))?;
        entries.push((path, entry));
    }
    let mut done = 0;
    for (path, entry) in entries {
        progress(path, done, total);
        let bytes = session.resolve(path, entry).await?;
        done += entry.transfer_size;
        session.bootstrap.insert(entry.id, bytes);
    }
    Ok(session)
}
impl Session {
    /// All index cells are populated by staging before the reader lease is issued.
    #[cfg(all(feature = "native", not(target_arch = "wasm32")))]
    pub(crate) fn installed(
        backend: Backend,
        release: Release,
        root: std::path::PathBuf,
        lease: Arc<std::fs::File>,
    ) -> Self {
        Self {
            backend,
            release,
            bootstrap: HashMap::new(),
            pending: Pending::default(),
            installed: Some((root, lease)),
        }
    }

    /// Mandatory paths declared by this session's publisher.
    pub fn bootstrap_paths(&self) -> &[String] {
        &self.release.manifest().bootstrap
    }

    /// A cache hit never establishes path membership.
    async fn member(&self, path: &str) -> Result<Entry, Error> {
        self.release
            .lookup(path)
            .await
            .map_err(|e| Error::Delivery(format!("{path}: {e}")))?
            .ok_or_else(|| Error::NotFound(path.into()))
    }
    /// Read one logical file under the pinned manifest.
    pub async fn read(&self, path: &str) -> Result<Vec<u8>, Error> {
        self.resolve(path, self.member(path).await?).await
    }
    /// List matching logical paths without requesting objects.
    pub async fn list(&self, prefix: &str) -> Result<Vec<String>, Error> {
        Ok(self
            .release
            .entries(prefix)
            .await?
            .into_iter()
            .map(|(p, _)| p)
            .collect())
    }
    /// Share a single result per ID. An interrupted initializer hands off to a waiter.
    async fn resolve(&self, path: &str, entry: Entry) -> Result<Vec<u8>, Error> {
        let id = entry.id;
        #[cfg(all(feature = "native", not(target_arch = "wasm32")))]
        if let Some((root, _lease)) = &self.installed {
            let file = crate::sync::object(root, id);
            return blocking::unblock(move || crate::sync::verified(&file, entry))
                .await
                .map_err(|e| Error::Storage(format!("{path}: repair required: {e}")));
        }
        let bytes = if let Some(bytes) = self.bootstrap.get(&id) {
            bytes.clone()
        } else {
            let cell = self.pending.lock().unwrap().entry(id).or_default().clone();
            let waiter = Waiter {
                pending: &self.pending,
                id,
                cell,
            };
            waiter
                .cell
                .get_or_init(|| load(&self.backend, entry))
                .await
                .clone()
                .map_err(|e| Error::Delivery(format!("{path}: {e}")))?
        };
        if bytes.len() as u64 != entry.size {
            return Err(Error::Delivery(format!("{path}: inconsistent alias size")));
        }
        Ok(bytes)
    }
}

/// Persist only verified decoded bytes. Retry one fresh copy on integrity failure.
async fn load(backend: &Backend, entry: Entry) -> Result<Vec<u8>, Error> {
    if let StoreReply::Blob(Some(bytes)) =
        backend.apply(StoreOp::Read(entry.id, entry.size)).await?
    {
        if bytes.len() as u64 == entry.size && identify(&bytes) == entry.id {
            return Ok(bytes);
        }
        backend.apply(StoreOp::Invalidate(entry.id)).await?;
    }
    let download = || async {
        let response = backend
            .get(Request::new(entry.object_path(), entry.transfer_size))
            .await?;
        decode_object(&entry, &response.bytes)
    };
    let bytes = match download().await {
        Err(Error::InvalidData(_)) => download().await?,
        other => other?,
    };
    backend
        .apply(StoreOp::Promote(entry.id, bytes.clone()))
        .await?;
    Ok(bytes)
}
