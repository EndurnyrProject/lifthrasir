#![cfg(all(feature = "native", not(target_arch = "wasm32")))]
use lifthrasir_distribution::{discover_seed, identify, index_seed};
use std::fs;

#[cfg(unix)]
#[test]
fn legacy_seed_uses_only_writable_app_data() {
    use std::os::unix::fs::PermissionsExt;
    let install = tempfile::tempdir().unwrap();
    let cache = tempfile::tempdir().unwrap();
    let pak = install.path().join("legacy.pak");
    lifthrasir_pak::write_pak_parallel(&vec![("file".into(), vec![1])], &pak, 1, None, 1, |_| {})
        .unwrap();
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
fn replaced_seed_invalidates_hints() {
    let dir = tempfile::tempdir().unwrap();
    let pak = dir.path().join("seed.pak");
    let cache = dir.path().join("writable");
    assert!(discover_seed(&pak, &cache, false).unwrap().is_none());
    assert!(discover_seed(&pak, &cache, true).is_err());
    let write = |bytes: &[u8]| {
        lifthrasir_pak::write_pak_parallel(
            &vec![
                ("file".into(), bytes.to_vec()),
                ("alias".into(), bytes.to_vec()),
            ],
            &pak,
            1,
            None,
            1,
            |_| {},
        )
        .unwrap()
    };
    write(b"one");
    let original = fs::read(&pak).unwrap();
    let load = || discover_seed(&pak, &cache, true).unwrap().unwrap();
    assert_eq!(load().scanned(), 2);
    assert_eq!(load().scanned(), 0);
    let hint = fs::read_dir(&cache)
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path();
    fs::write(&hint, b"{").unwrap();
    assert_eq!(load().scanned(), 2);
    let side = pak.with_extension("pak.idx");
    assert_eq!(
        index_seed(&pak, &side)
            .unwrap()
            .read(identify(b"one"))
            .unwrap(),
        b"one"
    );
    assert_eq!(fs::read(&pak).unwrap(), original);
    assert!(index_seed(&pak, &pak).is_err());
    write(b"two");
    assert_eq!(fs::metadata(&pak).unwrap().len(), original.len() as u64);
    let current = load();
    assert!(current.read(identify(b"one")).is_none());
    assert_eq!(current.read(identify(b"two")).unwrap(), b"two");
    let forge = |bytes: &[u8]| blake3::hash(bytes).to_hex().to_string();
    let forged = fs::read_to_string(&hint)
        .unwrap()
        .replace(&forge(b"two"), &forge(b"one"));
    assert!(forged.contains(&forge(b"one")));
    fs::write(&hint, forged).unwrap();
    assert!(load().read(identify(b"one")).is_none());
    assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 3);
}
