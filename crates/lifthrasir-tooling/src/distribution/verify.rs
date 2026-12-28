//! Check every reachable artifact before switching the public pointer.
use super::Candidate;
use anyhow::{Context, Result, ensure};
use lifthrasir_distribution::*;
use std::{
    collections::{BTreeSet, HashMap},
    fs,
    io::{Read, Write},
    path::Path,
};

/// Never allocate using unchecked on-disk lengths.
pub(super) fn read(path: &Path, limit: u64) -> Result<Vec<u8>> {
    let mut bytes = Vec::new();
    fs::File::open(path)?
        .take(limit + 1)
        .read_to_end(&mut bytes)?;
    ensure!(bytes.len() as u64 <= limit, "file exceeds {limit} bytes");
    Ok(bytes)
}

/// Resolve the signed chain using only an installed public key and channel.
pub fn verify_release(root: &Path, pointer: &[u8], trust: &Trust, now: u64) -> Result<()> {
    let p = verify_pointer(pointer, trust, now).context("latest.json")?;
    let name = p.manifest_path();
    let manifest = read(&root.join(&name), p.manifest_size)
        .and_then(|bytes| Ok(verify_manifest(&bytes, &p, trust)?))
        .context(name)?;
    let mut missing: BTreeSet<_> = manifest.bootstrap.into_iter().collect();
    let mut checked = HashMap::new();
    for range in &manifest.ranges {
        let name = range.index_path();
        let index = read(&root.join(&name), range.transfer_size)
            .and_then(|bytes| Ok(decode_index(range, &bytes)?))
            .context(name)?;
        for (path, entry) in index {
            ensure!(!path.starts_with("config/"), "protected path: {path}");
            missing.remove(&path);
            if let Some(prior) = checked.insert(entry.encoded_hash, entry) {
                ensure!(prior == entry, "conflicting object descriptors for {path}");
                continue;
            }
            let object = entry.object_path();
            read(&root.join(&object), entry.transfer_size)
                .and_then(|bytes| Ok(decode_object(&entry, &bytes)?))
                .with_context(|| format!("{path}: {object}"))?;
        }
    }
    if let Some(path) = missing.first() {
        anyhow::bail!("bootstrap path missing: {path}");
    }
    Ok(())
}

/// Serialize local pointer replacements and require a strictly increasing sequence.
pub fn promote(root: &Path, candidate: &Candidate, now: u64) -> Result<()> {
    verify_release(root, &candidate.pointer, &candidate.trust, now)?;
    let latest = root.join("latest.json");
    let mut temp = tempfile::NamedTempFile::new_in(root)?;
    temp.write_all(&candidate.pointer)?;
    temp.as_file_mut().sync_all()?;
    let canonical = root.canonicalize()?;
    let mut name = canonical
        .file_name()
        .context("output must be a dedicated directory")?
        .to_os_string();
    name.push(".publish.lock");
    let lock = fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(canonical.with_file_name(name))?;
    lock.lock()?;
    if latest.try_exists()? {
        let bytes = read(&latest, MAX_POINTER as u64).context("latest.json")?;
        let previous = published_sequence(&bytes, &candidate.trust).context("latest.json")?;
        ensure!(
            published_sequence(&candidate.pointer, &candidate.trust)? > previous,
            "latest.json: sequence must exceed {previous}"
        );
    }
    temp.persist(&latest).context("latest.json")?;
    Ok(())
}
