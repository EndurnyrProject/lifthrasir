//! Complete, restartable native staging. Run on an I/O worker under the update lock.
use crate::{
    Backend, ContentId, DistributionError as Error, Entry, Release, Request, SeedInventory,
    decode_object, identify,
};
use futures_util::{StreamExt, TryStreamExt, stream};
use std::{
    collections::BTreeMap,
    fs::{self, File},
    io::{Read, Write},
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
};

const CHUNK: u64 = 4 << 20;
const CONCURRENT_TRANSFERS: usize = 4;

/// Encoded payload received during this attempt, excluding metadata.
#[derive(Debug)]
pub struct StagedInstall {
    pub transfer_bytes: u64,
    pub objects: Vec<ContentId>,
}

/// Return Cancelled to stop staging, retaining previously promoted objects.
pub trait ProgressSink: Sync {
    fn report(&self, path: &str, done: u64, total: u64) -> Result<(), Error>;
    /// Called before each durable activation step. An error stops the install there.
    fn checkpoint(&self, _step: &str) -> Result<(), Error> {
        Ok(())
    }
}
impl ProgressSink for () {
    fn report(&self, _: &str, _: u64, _: u64) -> Result<(), Error> {
        Ok(())
    }
}

/// Storage diagnostics must identify the offending file or directory.
pub(crate) fn storage(path: &Path, e: impl std::fmt::Display) -> Error {
    Error::Storage(format!("{}: {e}", path.display()))
}

/// Never use a logical asset name as a disk location.
pub(crate) fn object(root: &Path, id: ContentId) -> PathBuf {
    root.join("objects")
        .join(blake3::Hash::from(id.0).to_hex().as_str())
}

/// Check both the size and identity, even after a successful install.
pub(crate) fn verified(path: &Path, entry: Entry) -> Result<Vec<u8>, Error> {
    let mut bytes = Vec::new();
    File::open(path)
        .and_then(|f| f.take(entry.size + 1).read_to_end(&mut bytes))
        .map_err(|e| storage(path, e))?;
    if bytes.len() as u64 != entry.size || identify(&bytes) != entry.id {
        return Err(storage(path, "invalid installed object"));
    }
    Ok(bytes)
}

/// Publish only a fully written file, on the same filesystem as its destination.
pub(crate) fn replace(path: &Path, bytes: &[u8]) -> Result<(), Error> {
    let parent = path
        .parent()
        .ok_or_else(|| storage(path, "missing parent"))?;
    let mut tmp = tempfile::NamedTempFile::new_in(parent).map_err(|e| storage(parent, e))?;
    tmp.write_all(bytes)
        .and_then(|_| tmp.as_file().sync_all())
        .map_err(|e| storage(path, e))?;
    tmp.persist(path).map_err(|e| storage(path, e))?;
    #[cfg(unix)]
    File::open(parent)
        .and_then(|f| f.sync_all())
        .map_err(|e| storage(parent, e))?;
    Ok(())
}

/// Files in staging are untrusted prefixes scoped by manifest and representation hash.
struct Transfers<'a> {
    backend: &'a Backend,
    dir: PathBuf,
    progress: &'a dyn ProgressSink,
    done: AtomicU64,
    total: u64,
}
impl Transfers<'_> {
    /// A full response replaces the prefix. A partial response must match the requested range.
    async fn download(&self, path: &str, entry: Entry) -> Result<Vec<u8>, Error> {
        let size = entry.transfer_size;
        let partial = self
            .dir
            .join(blake3::Hash::from(entry.encoded_hash).to_hex().as_str());
        let mut bytes = Vec::new();
        if size > CHUNK
            && let Ok(file) = File::open(&partial)
        {
            file.take(size + 1)
                .read_to_end(&mut bytes)
                .map_err(|e| storage(&partial, e))?;
            if bytes.len() as u64 >= size || !(bytes.len() as u64).is_multiple_of(CHUNK) {
                bytes.clear();
            }
        }
        while (bytes.len() as u64) < size {
            self.progress
                .report(path, self.done.load(Ordering::Relaxed), self.total)?;
            let start = bytes.len() as u64;
            let range = (size > CHUNK).then(|| (start, size.min(start + CHUNK) - 1));
            let response = self
                .backend
                .transfer(Request::new(entry.object_path(), size), range)
                .await
                .map_err(|e| Error::Delivery(format!("{path}: {e}")))?;
            self.done
                .fetch_add(response.bytes.len() as u64, Ordering::Relaxed);
            if response.status == 200 {
                bytes = response.bytes;
                break;
            }
            if start + (response.bytes.len() as u64) < size {
                let mut file = File::options()
                    .create(true)
                    .write(true)
                    .truncate(start == 0)
                    .append(start != 0)
                    .open(&partial)
                    .map_err(|e| storage(&partial, e))?;
                file.write_all(&response.bytes)
                    .and_then(|_| file.sync_data())
                    .map_err(|e| storage(&partial, e))?;
            }
            bytes.extend_from_slice(&response.bytes);
        }
        let result =
            decode_object(&entry, &bytes).map_err(|e| Error::Delivery(format!("{path}: {e}")));
        if size > CHUNK {
            let _ = fs::remove_file(partial);
        }
        result
    }
}

/// Estimate the disk space occupied by encoded download prefixes.
fn staging_bytes(sizes: impl Iterator<Item = u64>) -> u64 {
    let mut largest = [0; CONCURRENT_TRANSFERS];
    for size in sizes {
        // Only complete chunks before the final response are written to disk.
        let prefix = size.saturating_sub(1) / CHUNK * CHUNK;
        if prefix > largest[0] {
            largest[0] = prefix;
            largest.sort_unstable();
        }
    }
    largest.into_iter().sum()
}

/// Reserve space for new decoded objects, partial transfers and the inventory, never old files.
fn preflight(
    root: &Path,
    missing: &[(String, Entry)],
    count: usize,
    staging: u64,
) -> Result<(), Error> {
    let available = fs4::available_space(root).map_err(|e| storage(root, e))?;
    let required = missing
        .iter()
        .fold((1 << 20) + count as u64 * 128, |sum, (_, e)| {
            sum.saturating_add(e.size.next_multiple_of(4096))
        })
        .saturating_add(staging);
    if required > available {
        return Err(storage(
            root,
            format!("need {required} bytes, only {available} available"),
        ));
    }
    Ok(())
}

/// Each durable decoded file is its own checkpoint, reusable across release and codec changes.
pub async fn stage_hybrid(
    backend: &Backend,
    target: &Release,
    seeds: &[SeedInventory],
    progress: &dyn ProgressSink,
) -> Result<StagedInstall, Error> {
    let root = backend
        .install
        .as_deref()
        .ok_or(Error::InvalidData("missing install root"))?;
    let dir = root.join("staging").join(
        blake3::Hash::from(target.pointer().manifest_hash)
            .to_hex()
            .as_str(),
    );
    for path in [&dir, &root.join("objects")] {
        fs::create_dir_all(path).map_err(|e| storage(path, e))?;
    }
    let mut unique = BTreeMap::new();
    for (path, entry) in target.entries("").await? {
        let (_, previous) = unique.entry(entry.id).or_insert((path, entry));
        if previous.size != entry.size {
            return Err(Error::InvalidData("inconsistent alias size"));
        }
    }
    let objects: Vec<_> = unique.keys().copied().collect();
    let missing: Vec<_> = unique
        .into_values()
        .filter(|(_, entry)| verified(&object(root, entry.id), *entry).is_err())
        .collect();
    // Seed copies need decoded space but never a partial download.
    if !seeds.is_empty() {
        preflight(root, &missing, objects.len(), 0)?;
    }
    let mut pending = Vec::new();
    let mut total = 0;
    for (path, entry) in missing {
        progress.report(&path, 0, 0)?;
        if let Some(data) = seeds.iter().find_map(|s| s.read(entry.id)) {
            if data.len() as u64 != entry.size {
                return Err(storage(Path::new(&path), "invalid seed length"));
            }
            replace(&object(root, entry.id), &data)?;
        } else {
            total += entry.transfer_size;
            pending.push((path, entry));
        }
    }
    let staging = staging_bytes(pending.iter().map(|(_, entry)| entry.transfer_size));
    preflight(root, &pending, objects.len(), staging)?;
    let transfers = Transfers {
        backend,
        dir,
        progress,
        done: AtomicU64::new(0),
        total,
    };
    let work = &transfers;
    stream::iter(pending)
        .map(|(path, entry)| async move {
            let data = work.download(&path, entry).await?;
            replace(&object(root, entry.id), &data)
                .map_err(|e| Error::Storage(format!("{path}: {e}")))?;
            progress.report(&path, work.done.load(Ordering::Relaxed), work.total)
        })
        .buffer_unordered(CONCURRENT_TRANSFERS)
        .try_collect::<Vec<_>>()
        .await?;
    Ok(StagedInstall {
        transfer_bytes: transfers.done.into_inner(),
        objects,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn staging_space_counts_only_concurrent_prefixes() {
        // Four transfers at once. The last chunk stays in memory, even for an exact multiple.
        let sizes = [CHUNK, 2 * CHUNK, 3 * CHUNK, 4 * CHUNK, 5 * CHUNK, 6 * CHUNK];
        assert_eq!(staging_bytes(sizes.into_iter()), 14 * CHUNK);
        assert_eq!(staging_bytes([CHUNK + 1].into_iter()), CHUNK);
        assert_eq!(staging_bytes([CHUNK].into_iter()), 0);
    }
}
