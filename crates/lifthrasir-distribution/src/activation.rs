//! Hybrid activation. Disk records protect retained objects, never authorize a launch.
use crate::{
    Backend, DistributionError as Error, ProgressSink, SeedInventory, Session, Trust, pin,
    stage_hybrid,
    sync::{replace, storage},
};
use serde::{Deserialize, Serialize};
use std::{
    collections::HashSet,
    fs::{self, File},
    path::Path,
    time::{SystemTime, UNIX_EPOCH},
};

#[derive(Serialize, Deserialize)]
struct Active {
    manifest: [u8; 32],
    inventory: [u8; 32],
    previous: Option<[u8; 32]>,
}

/// The writer lease spans pointer validation, staging, publication and cleanup.
fn lock_file(root: &Path, name: &str) -> Result<File, Error> {
    let path = root.join(name);
    File::options()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(&path)
        .map_err(|e| storage(&path, e))
}

/// A reader anywhere in this installation defers reclamation to the next launch.
/// A damaged previous inventory also prevents deletion rather than guessing membership.
fn collect(root: &Path, active: &Active) -> std::io::Result<()> {
    let mut keep = HashSet::new();
    for hash in [Some(active.inventory), active.previous]
        .into_iter()
        .flatten()
    {
        let bytes = fs::read(
            root.join("releases")
                .join(blake3::Hash::from(hash).to_hex().as_str()),
        )?;
        if blake3::hash(&bytes).as_bytes() != &hash || bytes.len() % 32 != 0 {
            return Ok(());
        }
        for &id in bytes.as_chunks::<32>().0 {
            keep.insert(blake3::Hash::from_bytes(id));
        }
    }
    for file in fs::read_dir(root.join("objects"))? {
        let file = file?;
        if let Ok(hash) = blake3::Hash::from_hex(file.file_name().as_encoded_bytes())
            && !keep.contains(&hash)
        {
            fs::remove_file(file.path())?;
        }
    }
    Ok(())
}

/// Revalidate every launch. The only commit point is replacement of active.json.
pub async fn prepare_hybrid(
    backend: Backend,
    trust: &Trust,
    seeds: &[SeedInventory],
    progress: &dyn ProgressSink,
) -> Result<Session, Error> {
    let (session, ()) =
        prepare_hybrid_checked(backend, trust, seeds, progress, async |_| Ok(())).await?;
    Ok(session)
}

/// Let the host validate mandatory content while the writer still owns the staged files.
/// A rejected candidate cannot advance active.json or collect previous releases.
pub async fn prepare_hybrid_checked<T>(
    backend: Backend,
    trust: &Trust,
    seeds: &[SeedInventory],
    progress: &dyn ProgressSink,
    validate: impl AsyncFnOnce(&Session) -> Result<T, Error>,
) -> Result<(Session, T), Error> {
    let root = backend
        .install
        .clone()
        .ok_or(Error::InvalidData("missing install root"))?;
    fs::create_dir_all(&root).map_err(|e| storage(&root, e))?;
    let writer = lock_file(&root, "writer.lock")?;
    writer
        .try_lock()
        .map_err(|e| storage(&root, format!("cannot acquire update lock: {e}")))?;
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|e| storage(&root, e))?
        .as_secs();
    let release = pin(&backend, trust, now).await?;
    let staged = stage_hybrid(&backend, &release, seeds, progress).await?;
    for path in &release.manifest().bootstrap {
        release
            .lookup(path)
            .await?
            .ok_or_else(|| Error::NotFound(path.clone()))?;
    }
    let manifest = release.pointer().manifest_hash;
    let readers = std::sync::Arc::new(lock_file(&root, "readers.lock")?);
    let session = Session::installed(backend, release, root.clone(), readers.clone());
    let validated = validate(&session).await?;
    let bytes: Vec<_> = staged.objects.iter().flat_map(|id| id.0).collect();
    let inventory = blake3::hash(&bytes);
    let releases = root.join("releases");
    fs::create_dir_all(&releases).map_err(|e| storage(&releases, e))?;
    progress.checkpoint("releases/inventory")?;
    replace(&releases.join(inventory.to_hex().as_str()), &bytes)?;
    let path = root.join("active.json");
    let prior = fs::read(&path)
        .ok()
        .and_then(|b| serde_json::from_slice::<Active>(&b).ok());
    let previous = prior.and_then(|old| {
        if old.manifest == manifest {
            old.previous
        } else {
            Some(old.inventory)
        }
    });
    let active = Active {
        manifest,
        inventory: *inventory.as_bytes(),
        previous,
    };
    progress.checkpoint("active.json")?;
    replace(
        &path,
        &serde_json::to_vec(&active).map_err(|e| storage(&path, e))?,
    )?;
    progress.checkpoint("committed")?;
    // Cleanup failure costs disk space, not the new installation.
    // Every object is promoted, so no partial download can be resumed.
    let _ = fs::remove_dir_all(root.join("staging"));
    if readers.try_lock().is_ok() {
        let _ = collect(&root, &active);
        readers.unlock().map_err(|e| storage(&root, e))?;
    }
    readers.try_lock_shared().map_err(|e| storage(&root, e))?;
    Ok((session, validated))
}
