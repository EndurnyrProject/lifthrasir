//! Native pak inventories. A sidecar can suggest a location, never authorize bytes.
use crate::{ContentId, DistributionError as Error, identify, normalize};
use lifthrasir_pak::PakReader;
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, fs, io::Write, path::Path};

#[derive(Serialize, Deserialize)]
struct Hints {
    stamp: String,
    paths: BTreeMap<String, String>,
}

/// The mapped archive remains stable across atomic pak replacement.
pub struct SeedInventory {
    reader: PakReader,
    hints: Hints,
    scanned: usize,
}
impl SeedInventory {
    /// A stale or forged hint is a miss. Only the signed ID identifies the asset.
    pub fn read(&self, id: ContentId) -> Option<Vec<u8>> {
        let path = self
            .hints
            .paths
            .get(blake3::Hash::from(id.0).to_hex().as_str())?;
        let data = self.reader.read(path).ok()?;
        (identify(&data) == id).then_some(data)
    }
    /// Number of paths decoded while building the inventory on this launch.
    pub fn scanned(&self) -> usize {
        self.scanned
    }
}

/// Bind local hints to the archive, not just its name or byte length.
fn stamp(pak: &Path) -> Result<String, Error> {
    let meta = fs::metadata(pak).map_err(|e| storage(pak, e))?;
    #[cfg(unix)]
    let identity = {
        use std::os::unix::fs::MetadataExt;
        (meta.dev(), meta.ino(), meta.ctime(), meta.ctime_nsec())
    };
    #[cfg(not(unix))]
    let identity = meta.created().ok();
    Ok(format!(
        "v1:{identity:?}:{}:{:?}",
        meta.len(),
        meta.modified().map_err(|e| storage(pak, e))?
    ))
}
fn storage(path: &Path, e: impl std::fmt::Display) -> Error {
    Error::Storage(format!("{}: {e}", path.display()))
}

/// Build a new index without modifying the pak. Publish by same-directory rename.
pub fn index_seed(pak: &Path, sidecar: &Path) -> Result<SeedInventory, Error> {
    let before = stamp(pak)?;
    if sidecar.exists()
        && fs::canonicalize(pak).map_err(|e| storage(pak, e))?
            == fs::canonicalize(sidecar).map_err(|e| storage(sidecar, e))?
    {
        return Err(storage(pak, "index must not replace the pak"));
    }
    let reader = PakReader::open(pak).map_err(|e| storage(pak, e))?;
    let mut paths = BTreeMap::new();
    let files = reader.list_files();
    for path in &files {
        let data = reader.read(path).map_err(|e| storage(pak, e))?;
        paths
            .entry(blake3::hash(&data).to_hex().to_string())
            .or_insert(normalize(path)?);
    }
    if before != stamp(pak)? {
        return Err(storage(pak, "changed during indexing"));
    }
    let hints = Hints {
        stamp: before,
        paths,
    };
    let dir = sidecar
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    fs::create_dir_all(dir).map_err(|e| storage(dir, e))?;
    let mut file = tempfile::NamedTempFile::new_in(dir).map_err(|e| storage(dir, e))?;
    let mut writer = std::io::BufWriter::new(&mut file);
    serde_json::to_writer(&mut writer, &hints).map_err(|e| storage(sidecar, e))?;
    writer.flush().map_err(|e| storage(sidecar, e))?;
    drop(writer);
    file.persist(sidecar).map_err(|e| storage(sidecar, e))?;
    Ok(SeedInventory {
        reader,
        hints,
        scanned: files.len(),
    })
}

/// Prefer a matching cached index or companion. Rebuild only in writable app data.
pub fn discover_seed(
    pak: &Path,
    cache: &Path,
    required: bool,
) -> Result<Option<SeedInventory>, Error> {
    if !required && !pak.try_exists().map_err(|e| storage(pak, e))? {
        return Ok(None);
    }
    let current = stamp(pak)?;
    let name = blake3::hash(pak.as_os_str().as_encoded_bytes()).to_hex();
    let local = cache.join(format!("{name}.idx"));
    let companion = pak.with_added_extension("idx");
    for path in [&local, &companion] {
        if let Ok(bytes) = fs::read(path)
            && let Ok(hints) = serde_json::from_slice::<Hints>(&bytes)
            && hints.stamp == current
        {
            let reader = PakReader::open(pak).map_err(|e| storage(pak, e))?;
            if stamp(pak)? == current {
                return Ok(Some(SeedInventory {
                    reader,
                    hints,
                    scanned: 0,
                }));
            }
        }
    }
    index_seed(pak, &local).map(Some)
}
