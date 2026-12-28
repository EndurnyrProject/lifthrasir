//! Exercise the real CLI against a generated archive and a public test seed.
use lifthrasir_distribution::SigningKey;
use std::{
    fs,
    path::Path,
    process::{Command, Output},
};

fn fixture() -> tempfile::TempDir {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    fs::write(dir.join("seed"), [5; 32]).unwrap();
    fs::write(
        dir.join("pub"),
        SigningKey::from_bytes(&[5; 32]).verifying_key().to_bytes(),
    )
    .unwrap();
    fs::write(
        dir.join("policy"),
        "allow=['ui/', 'fonts/']\nbootstrap=['ui/login','fonts/main']\ntrust_paths=[]",
    )
    .unwrap();
    lifthrasir_pak::write_pak_parallel(
        &vec![
            ("ui/login".into(), vec![1; 1024]),
            ("fonts/main".into(), vec![2; 128]),
        ],
        &dir.join("tiny.pak"),
        5,
        None,
        1,
        |_| {},
    )
    .unwrap();
    tmp
}
fn run(dir: &Path, seq: Option<&str>) -> Output {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_grf-utils"));
    cmd.current_dir(dir);
    if let Some(seq) = seq {
        cmd.args([
            "publish",
            "--pak",
            "tiny.pak",
            "--policy",
            "policy",
            "--key",
            "seed",
            "--sequence",
            seq,
            "--lifetime",
            "3600",
        ]);
    } else {
        cmd.args(["verify-distribution", "--public-key", "pub"]);
    }
    cmd.args(["--root", "out", "--channel", "stable"])
        .output()
        .unwrap()
}
fn success(out: Output) {
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
}

#[test]
fn automatic_bootstrap_rejects_missing_login_assets() {
    let tmp = fixture();
    let dir = tmp.path();
    fs::write(
        dir.join("policy"),
        "allow=['ui/', 'fonts/']\ntrust_paths=[]",
    )
    .unwrap();
    let out = run(dir, Some("1"));
    assert!(!out.status.success());
    let why = String::from_utf8_lossy(&out.stderr);
    assert!(why.contains("bootstrap path missing or denied:"), "{why}");
    assert!(!dir.join("out/latest.json").exists());
}

#[test]
fn automatic_bootstrap_publishes_only_login_assets() {
    use lifthrasir_distribution::{Trust, verify_manifest, verify_pointer};
    use lifthrasir_login_bootstrap::LOGIN_PATHS;
    use std::time::{SystemTime, UNIX_EPOCH};

    let tmp = fixture();
    let dir = tmp.path();
    let mut entries: Vec<_> = LOGIN_PATHS
        .iter()
        .map(|&p| (p.to_owned(), vec![1]))
        .collect();
    entries.push(("maps/city.glb".into(), vec![2]));
    lifthrasir_pak::write_pak_parallel(&entries, &dir.join("tiny.pak"), 5, None, 1, |_| {})
        .unwrap();
    let allow: Vec<_> = entries.iter().map(|(p, _)| p).collect();
    fs::write(
        dir.join("policy"),
        format!("allow={allow:?}\ntrust_paths=[]"),
    )
    .unwrap();
    success(run(dir, Some("1")));

    let root = dir.join("out");
    let trust = Trust {
        channel: "stable".into(),
        key: SigningKey::from_bytes(&[5; 32]).verifying_key(),
    };
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_secs();
    let pointer =
        verify_pointer(&fs::read(root.join("latest.json")).unwrap(), &trust, now).unwrap();
    let bytes = fs::read(root.join(pointer.manifest_path())).unwrap();
    let paths = verify_manifest(&bytes, &pointer, &trust).unwrap().bootstrap;
    for path in [
        "main_bg.jpg",
        "fonts/manrope.ttf",
        "ui/icons/gear.svg",
        "ron/item_data.ron",
        "textures/ui/cursors/cursor_default.png",
        "ron/hair_paths.ron",
    ] {
        assert!(paths.iter().any(|p| p == path), "missing {path}");
    }
    assert!(!paths.iter().any(|p| p == "maps/city.glb"));
}

#[test]
fn cli_round_trip() {
    let tmp = fixture();
    success(run(tmp.path(), Some("1")));
    success(run(tmp.path(), None));
    assert!(!run(tmp.path(), Some("1")).status.success());
    success(run(tmp.path(), Some("2")));
    success(run(tmp.path(), None));
}

fn files(path: &Path) -> Vec<std::path::PathBuf> {
    if path.is_file() {
        return vec![path.into()];
    }
    fs::read_dir(path)
        .unwrap()
        .flat_map(|f| files(&f.unwrap().path()))
        .collect()
}

#[test]
fn failed_publish_keeps_pointer() {
    let tmp = fixture();
    let dir = tmp.path();
    success(run(dir, Some("1")));
    let root = dir.join("out");
    let latest = root.join("latest.json");
    let artifacts = files(&root);
    assert_eq!(artifacts.len(), 8);
    for path in artifacts {
        let bytes = fs::read(&path).unwrap();
        fs::write(&path, b"damaged").unwrap();
        let prior = fs::read(&latest).unwrap();
        let verify = run(dir, None);
        assert!(!verify.status.success());
        let why = String::from_utf8_lossy(&verify.stderr);
        assert!(
            why.contains(path.file_name().unwrap().to_str().unwrap()),
            "{why}"
        );
        assert!(!run(dir, Some("2")).status.success(), "{}", path.display());
        assert_eq!(fs::read(&latest).unwrap(), prior);
        fs::write(path, bytes).unwrap();
    }
    success(run(dir, None));
}
