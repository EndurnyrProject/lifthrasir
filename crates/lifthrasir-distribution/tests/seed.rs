#![cfg(not(target_arch = "wasm32"))]
use lifthrasir_distribution::{SeedInventory, discover_seed, identify, index_seed};
use std::{
    fs,
    path::{Path, PathBuf},
};

/// A pak in which `file` and `alias` share the same bytes.
fn write(pak: &Path, bytes: &[u8]) {
    let rows = vec![
        ("file".into(), bytes.to_vec()),
        ("alias".into(), bytes.to_vec()),
    ];
    lifthrasir_pak::write_pak_parallel(&rows, pak, 1, None, 1, |_| {}).unwrap();
}

fn load(pak: &Path, cache: &Path) -> SeedInventory {
    discover_seed(pak, cache, true).unwrap().unwrap()
}

/// The single hint file the client wrote under its cache.
fn hint(cache: &Path) -> PathBuf {
    let mut files = fs::read_dir(cache).unwrap();
    let path = files.next().unwrap().unwrap().path();
    assert!(files.next().is_none());
    path
}

#[cfg(unix)]
#[test]
fn legacy_seed_uses_only_writable_app_data() {
    use std::os::unix::fs::PermissionsExt;
    let install = tempfile::tempdir().unwrap();
    let cache = tempfile::tempdir().unwrap();
    let pak = install.path().join("legacy.pak");
    write(&pak, &[1]);
    fs::set_permissions(install.path(), fs::Permissions::from_mode(0o555)).unwrap();
    let inventory = discover_seed(&pak, cache.path(), true);
    fs::set_permissions(install.path(), fs::Permissions::from_mode(0o755)).unwrap();
    assert_eq!(
        inventory.unwrap().unwrap().read(identify(&[1])),
        Some(vec![1])
    );
    assert_eq!(fs::read_dir(install.path()).unwrap().count(), 1);
    assert_eq!(fs::read_dir(cache.path()).unwrap().count(), 1);
}

#[test]
fn missing_seed_fails_only_when_required() {
    let dir = tempfile::tempdir().unwrap();
    let pak = dir.path().join("seed.pak");
    let cache = dir.path().join("cache");
    assert!(discover_seed(&pak, &cache, false).unwrap().is_none());
    let error = discover_seed(&pak, &cache, true).err().unwrap().to_string();
    assert!(error.contains("seed.pak"), "{error}");
}

#[test]
fn hints_are_reused_until_damaged() {
    let dir = tempfile::tempdir().unwrap();
    let pak = dir.path().join("seed.pak");
    let cache = dir.path().join("cache");
    write(&pak, b"one");
    assert_eq!(load(&pak, &cache).scanned(), 2);
    assert_eq!(load(&pak, &cache).scanned(), 0);
    fs::write(hint(&cache), b"{").unwrap();
    assert_eq!(load(&pak, &cache).scanned(), 2);
}

#[test]
fn sidecar_index_never_modifies_the_pak() {
    let dir = tempfile::tempdir().unwrap();
    let pak = dir.path().join("seed.pak");
    write(&pak, b"one");
    let original = fs::read(&pak).unwrap();
    let side = pak.with_extension("pak.idx");
    let inventory = index_seed(&pak, &side).unwrap();
    assert_eq!(inventory.read(identify(b"one")).unwrap(), b"one");
    let error = index_seed(&pak, &pak).err().unwrap().to_string();
    assert!(error.contains("index must not replace the pak"), "{error}");
    assert_eq!(fs::read(&pak).unwrap(), original);
    assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 2);
}

#[test]
fn replaced_pak_invalidates_hints() {
    let dir = tempfile::tempdir().unwrap();
    let pak = dir.path().join("seed.pak");
    let cache = dir.path().join("cache");
    write(&pak, b"one");
    let length = fs::metadata(&pak).unwrap().len();
    load(&pak, &cache);
    write(&pak, b"two");
    assert_eq!(
        fs::metadata(&pak).unwrap().len(),
        length,
        "a length check alone must not be what detects the replacement"
    );
    let current = load(&pak, &cache);
    assert!(current.read(identify(b"one")).is_none());
    assert_eq!(current.read(identify(b"two")).unwrap(), b"two");
}

#[test]
fn forged_hint_is_a_miss() {
    let dir = tempfile::tempdir().unwrap();
    let pak = dir.path().join("seed.pak");
    let cache = dir.path().join("cache");
    write(&pak, b"two");
    load(&pak, &cache);
    let hex = |bytes: &[u8]| blake3::hash(bytes).to_hex().to_string();
    let hints = fs::read_to_string(hint(&cache)).unwrap();
    assert!(hints.contains(&hex(b"two")));
    fs::write(hint(&cache), hints.replace(&hex(b"two"), &hex(b"one"))).unwrap();
    let forged = load(&pak, &cache);
    assert_eq!(forged.scanned(), 0, "the forged hint file was accepted");
    assert!(forged.read(identify(b"one")).is_none());
}
