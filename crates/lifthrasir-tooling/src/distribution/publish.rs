//! Stage release files without replacing the live pointer.
use super::verify::read;
use anyhow::{Context, Result, ensure};
use lifthrasir_distribution::*;
use std::{
    collections::{BTreeMap, BTreeSet, HashMap},
    io::{Read, Write},
};
use std::{
    fs,
    path::{Path, PathBuf},
};

/// The operator must explicitly authorize each file or directory prefix.
#[derive(Clone, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Policy {
    pub allow: Vec<String>,
    /// The publishing host supplies its startup dependencies when omitted.
    #[serde(default)]
    pub bootstrap: Vec<String>,
    pub trust_paths: Vec<String>,
}

#[derive(Clone)]
pub struct PublishOptions {
    pub pak: PathBuf,
    pub output: PathBuf,
    pub key_file: PathBuf,
    pub policy: Policy,
    pub channel: String,
    pub sequence: u64,
    pub issued: u64,
    pub expires: u64,
}

pub struct Candidate {
    pub pointer: Vec<u8>,
    pub trust: Trust,
    pub reused: usize,
}

use lifthrasir_data::hair::HAIR_PATHS as HAIR;
use lifthrasir_distribution::CLIENT_CONFIG as CLIENT;
type Pak = zip::ZipArchive<fs::File>;

/// Bound reads even if the central directory understates the length.
fn read_entry(pak: &mut Pak, i: usize, limit: u64) -> Result<Vec<u8>> {
    let file = pak.by_index(i)?;
    ensure!(file.size() <= limit, "oversized pak file at index {i}");
    let mut bytes = Vec::new();
    file.take(limit + 1).read_to_end(&mut bytes)?;
    ensure!(
        bytes.len() as u64 <= limit,
        "oversized pak file at index {i}"
    );
    Ok(bytes)
}

/// Inspect names before using any normalized lookup, including client configuration.
fn select(pak: &mut Pak, policy: &Policy) -> Result<(u64, BTreeMap<String, usize>)> {
    let mut paths = BTreeMap::new();
    let mut manifest = None;
    for (i, name) in pak.file_names().enumerate() {
        let name = lifthrasir_pak::normalize_path(&name?);
        if name == lifthrasir_pak::MANIFEST_ENTRY {
            ensure!(manifest.replace(i).is_none(), "duplicate pak manifest");
        } else if !name.starts_with(".lifthrasir/") {
            let path = normalize(&name)?;
            ensure!(
                path != HAIR && paths.insert(path, i).is_none(),
                "duplicate or reserved path: {name}"
            );
        }
    }
    let bytes = read_entry(pak, manifest.context("missing pak manifest")?, 65536)?;
    let header: lifthrasir_pak::PakManifest = toml::from_str(str::from_utf8(&bytes)?)?;
    ensure!(
        header.format_version == lifthrasir_pak::FORMAT_VERSION,
        "unsupported pak format"
    );
    let mut protected = BTreeSet::new();
    for p in &policy.trust_paths {
        protected.insert(normalize(p)?);
    }
    if let Some(i) = paths.get(CLIENT) {
        let bytes = read_entry(pak, *i, 1 << 20)?;
        let config: toml::Value = toml::from_str(str::from_utf8(&bytes)?).context(CLIENT)?;
        if let Some(ca) = config
            .get("server")
            .and_then(|v| v.get("security"))
            .and_then(|v| v.get("ca_certificate"))
        {
            protected.insert(normalize(ca.as_str().context("invalid CA path")?)?);
        }
    }
    ensure!(!protected.contains(HAIR), "reserved CA path {HAIR}");
    ensure!(!policy.allow.is_empty(), "empty allowlist");
    for rule in &policy.allow {
        if rule == "main_bg.jpg" {
            continue;
        }
        let base = rule.strip_suffix('/').unwrap_or(rule);
        ensure!(
            normalize(base)? == base
                && matches!(
                    base.split('/').next(),
                    Some(
                        "data"
                            | "fonts"
                            | "shaders"
                            | "ui"
                            | "ron"
                            | "effects"
                            | "textures"
                            | "maps"
                            | "models"
                            | "ground"
                            | "bgm"
                            | "audio"
                            | "config"
                    )
                ),
            "unauthorized path: {rule}"
        );
    }
    paths.retain(|p, _| {
        let extension = p.rsplit('.').next().unwrap_or_default();
        !protected.contains(p)
            && !p.starts_with("config/")
            && !matches!(
                extension,
                "toml"
                    | "key"
                    | "pem"
                    | "crt"
                    | "der"
                    | "p12"
                    | "grf"
                    | "gpf"
                    | "pak"
                    | "gr2"
                    | "gnd"
                    | "gat"
                    | "rsw"
                    | "rsm"
                    | "rsm2"
            )
            && policy.allow.iter().any(|rule| {
                if rule.ends_with('/') {
                    p.starts_with(rule)
                } else {
                    p == rule
                }
            })
    });
    ensure!(!policy.bootstrap.is_empty(), "missing bootstrap policy");
    for p in &policy.bootstrap {
        ensure!(
            paths.contains_key(p),
            "bootstrap path missing or denied: {p}"
        );
    }
    Ok((header.content_version, paths))
}

/// Existing immutable files must match, never overwrite a conflicting object.
fn immutable(path: &Path, bytes: &[u8]) -> Result<()> {
    if path.try_exists()? {
        ensure!(
            read(path, bytes.len() as u64).with_context(|| path.display().to_string())? == bytes,
            "immutable file mismatch: {}",
            path.display()
        );
        return Ok(());
    }
    let dir = path.parent().context("missing output directory")?;
    fs::create_dir_all(dir)?;
    let mut file = tempfile::NamedTempFile::new_in(dir)?;
    file.write_all(bytes)?;
    file.persist_noclobber(path)?;
    Ok(())
}

/// Prior releases provide reuse hints only. Always verify the actual object too.
fn prior(output: &Path, trust: &Trust, now: u64) -> Result<HashMap<ContentId, Entry>> {
    let mut entries = HashMap::new();
    let file = output.join("latest.json");
    if !file.try_exists()? {
        return Ok(entries);
    }
    let bytes = read(&file, MAX_POINTER as u64).context("latest.json")?;
    let Ok(pointer) = verify_pointer(&bytes, trust, now) else {
        return Ok(entries);
    };
    let name = pointer.manifest_path();
    let bytes = read(&output.join(&name), pointer.manifest_size).context(name)?;
    let m = verify_manifest(&bytes, &pointer, trust)?;
    for range in &m.ranges {
        let name = range.index_path();
        let bytes = read(&output.join(&name), range.transfer_size).context(name)?;
        for entry in decode_index(range, &bytes)?.into_values() {
            entries.insert(entry.id, entry);
        }
    }
    Ok(entries)
}

/// Export approved rows one object at a time. Leave latest.json to the verifier.
pub fn stage_release(opts: &PublishOptions) -> Result<Candidate> {
    fs::create_dir_all(&opts.output)?;
    let root = opts.output.canonicalize()?;
    ensure!(
        !opts.key_file.canonicalize()?.starts_with(&root),
        "signing key inside output tree"
    );
    let seed = zeroize::Zeroizing::new(fs::read(&opts.key_file)?);
    let key = SigningKey::from_bytes(
        seed.as_slice()
            .try_into()
            .context("expected 32-byte signing seed")?,
    );
    let trust = Trust {
        channel: opts.channel.clone(),
        key: key.verifying_key(),
    };
    let mut pak = Pak::new(fs::File::open(&opts.pak)?)?;
    let (content_version, paths) =
        select(&mut pak, &opts.policy).with_context(|| opts.pak.display().to_string())?;
    let hair = lifthrasir_data::hair::hair_paths(&paths.keys().cloned().collect::<Vec<_>>());
    let catalog = ron::to_string(&hair)?.into_bytes();
    let mut bootstrap = opts.policy.bootstrap.clone();
    bootstrap.push(HAIR.into());
    bootstrap.sort_unstable();
    let previous = prior(&root, &trust, opts.issued)?;
    let mut known = HashMap::new();
    let mut rows = Vec::new();
    let mut reused = 0;
    let assets = paths
        .into_iter()
        .map(|(p, i)| (p, Some(i)))
        .chain([(HAIR.to_string(), None)]);
    for (path, index) in assets {
        let raw = match index {
            Some(i) => read_entry(&mut pak, i, 256 << 20).with_context(|| path.clone())?,
            None => catalog.clone(),
        };
        let id = identify(&raw);
        let entry = if let Some(entry) = known.get(&id) {
            *entry
        } else if let Some(entry) = previous.get(&id) {
            let data = read(&root.join(entry.object_path()), entry.transfer_size)
                .with_context(|| path.clone())?;
            decode_object(entry, &data).with_context(|| path.clone())?;
            reused += 1;
            *entry
        } else {
            let codec = if raw.len() < 256 {
                Codec::Stored
            } else {
                Codec::Zstd
            };
            let (entry, data) = encode_object(&raw, codec).with_context(|| path.clone())?;
            immutable(&root.join(entry.object_path()), &data).with_context(|| path.clone())?;
            entry
        };
        known.insert(id, entry);
        rows.push((path, entry));
    }
    let mut ranges = Vec::new();
    for part in partition(rows)? {
        immutable(&root.join(part.range.index_path()), &part.bytes)?;
        ranges.push(part.range);
    }
    let manifest = Manifest {
        schema: 1,
        channel: opts.channel.clone(),
        content_version,
        reader: 1,
        bootstrap,
        ranges,
    };
    let signed = sign_release(
        &Publication {
            manifest,
            sequence: opts.sequence,
            issued: opts.issued,
            expires: opts.expires,
        },
        &key,
    )?;
    let pointer = verify_pointer(&signed.pointer, &trust, opts.issued)?;
    immutable(&root.join(pointer.manifest_path()), &signed.manifest)?;
    Ok(Candidate {
        pointer: signed.pointer,
        trust,
        reused,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn options(dir: &Path) -> PublishOptions {
        let key_file = dir.join("seed");
        fs::write(&key_file, [9; 32]).unwrap();
        PublishOptions {
            pak: dir.join("test.pak"),
            output: dir.join("out"),
            key_file,
            policy: Policy {
                allow: vec!["ui/".into(), "data/".into()],
                bootstrap: vec!["ui/a".into()],
                trust_paths: vec!["data/anchor".into()],
            },
            channel: "stable".into(),
            sequence: 1,
            issued: 10,
            expires: 20,
        }
    }

    fn pack(opts: &PublishOptions, extra: &[(&str, &str)]) {
        let mut rows = vec![
            ("ui/a".into(), vec![1; 1024]),
            ("ui/alias".into(), vec![1; 1024]),
        ];
        rows.extend(
            extra
                .iter()
                .map(|(p, b)| (p.to_string(), b.as_bytes().to_vec())),
        );
        lifthrasir_pak::write_pak_parallel(&rows, &opts.pak, 1, None, 1, |_| {}).unwrap();
    }

    fn inspect(opts: &PublishOptions, candidate: &Candidate) -> (Manifest, Index) {
        let p = verify_pointer(&candidate.pointer, &candidate.trust, 10).unwrap();
        let data = fs::read(opts.output.join(p.manifest_path())).unwrap();
        let manifest = verify_manifest(&data, &p, &candidate.trust).unwrap();
        let mut all = Index::new();
        for range in &manifest.ranges {
            let index = fs::read(opts.output.join(range.index_path())).unwrap();
            all.extend(decode_index(range, &index).unwrap());
        }
        for entry in all.values() {
            decode_object(
                entry,
                &fs::read(opts.output.join(entry.object_path())).unwrap(),
            )
            .unwrap();
        }
        (manifest, all)
    }

    #[test]
    fn reuse_bounds_prior_artifacts_before_decoding() {
        let dir = tempfile::tempdir().unwrap();
        let mut opts = options(dir.path());
        pack(&opts, &[]);
        let candidate = stage_release(&opts).unwrap();
        let (manifest, rows) = inspect(&opts, &candidate);
        let pointer = verify_pointer(&candidate.pointer, &candidate.trust, 10).unwrap();
        fs::write(opts.output.join("latest.json"), &candidate.pointer).unwrap();
        opts.sequence += 1;
        for name in [
            rows["ui/a"].object_path(),
            manifest.ranges[0].index_path(),
            pointer.manifest_path(),
            "latest.json".into(),
        ] {
            let path = opts.output.join(&name);
            let original = fs::read(&path).unwrap();
            fs::write(&path, vec![0; MAX_POINTER + original.len() + 1]).unwrap();
            let err = stage_release(&opts)
                .err()
                .expect("oversized prior artifact");
            assert!(
                err.root_cause().to_string().contains("file exceeds"),
                "{name}: {err:#}"
            );
            fs::write(&path, original).unwrap();
        }
    }

    #[test]
    fn publish_is_reproducible() {
        let dir = tempfile::tempdir().unwrap();
        let mut opts = options(dir.path());
        pack(&opts, &[("data/b", "old")]);
        let a = stage_release(&opts).unwrap();
        assert!(!opts.output.join("latest.json").exists());
        let (before, rows) = inspect(&opts, &a);
        assert_eq!(rows["ui/a"], rows["ui/alias"]);
        opts.output = dir.path().join("another");
        let b = stage_release(&opts).unwrap();
        assert_eq!(a.pointer, b.pointer);
        assert_eq!(inspect(&opts, &b).1, rows);
        fs::write(opts.output.join("latest.json"), &b.pointer).unwrap();
        pack(&opts, &[("data/b", "new")]);
        opts.sequence += 1;
        let c = stage_release(&opts).unwrap();
        assert!(c.reused >= 2);
        let (after, _) = inspect(&opts, &c);
        assert_ne!(before.ranges[0], after.ranges[0]);
        assert_eq!(before.ranges[1..], after.ranges[1..]);
        assert_eq!(
            fs::read(opts.output.join("latest.json")).unwrap(),
            b.pointer
        );
    }

    #[test]
    fn policy_precedes_export() {
        let dir = tempfile::tempdir().unwrap();
        let opts = options(dir.path());
        pack(
            &opts,
            &[
                (CLIENT, "[server.security]\nca_certificate='data/custom'"),
                ("data/custom", "ca"),
                ("data/loader.toml", "private"),
                ("data/anchor", "ca"),
                ("data/test.gnd", "raw"),
                ("data/test.grf", "raw"),
                ("fonts/denied", "private"),
            ],
        );
        let c = stage_release(&opts).unwrap();
        let (manifest, rows) = inspect(&opts, &c);
        assert_eq!(
            rows.keys().map(String::as_str).collect::<Vec<_>>(),
            [HAIR, "ui/a", "ui/alias"]
        );
        assert!(manifest.bootstrap.iter().any(|path| path == HAIR));
    }

    /// The staging error names `reason`, so an unrelated failure cannot pass.
    fn rejected(opts: &PublishOptions, reason: &str) {
        let error = format!("{:#}", stage_release(opts).err().expect(reason));
        assert!(error.contains(reason), "expected {reason:?}, got {error:?}");
    }

    #[test]
    fn rejects_unsafe_policy_and_key_location() {
        let dir = tempfile::tempdir().unwrap();
        let opts = options(dir.path());
        pack(&opts, &[]);
        let mut bad = opts.clone();
        bad.policy.bootstrap.push("ui/missing".into());
        rejected(&bad, "bootstrap path missing or denied: ui/missing");
        bad = opts.clone();
        bad.policy.allow.push("../".into());
        rejected(&bad, "invalid logical asset path");
        bad = opts.clone();
        fs::create_dir_all(&opts.output).unwrap();
        bad.key_file = opts.output.join("key");
        fs::write(&bad.key_file, [9; 32]).unwrap();
        rejected(&bad, "signing key inside output tree");
    }

    #[test]
    fn rejects_reserved_or_colliding_pak_paths() {
        let dir = tempfile::tempdir().unwrap();
        let opts = options(dir.path());
        for path in [HAIR, "UI/A"] {
            pack(&opts, &[(path, "collision")]);
            rejected(&opts, "duplicate or reserved path");
        }
    }
}
