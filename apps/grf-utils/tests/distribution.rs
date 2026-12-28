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
