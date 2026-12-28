//! Exercise the real offline publisher against desktop preparation, without a network.
use super::*;
use lifthrasir_tooling::distribution::{Policy, PublishOptions, promote, stage_release};
use std::path::{Path, PathBuf};

struct Origin(PathBuf);
impl Fetch for Origin {
    fn get(&self, req: Request) -> IoFuture<'_, Result<Response, DistributionError>> {
        Box::pin(async move {
            let bytes = fs::read(self.0.join(&req.path))
                .map_err(|e| DistributionError::Delivery(format!("{}: {e}", req.path)))?;
            Ok(Response {
                status: 200,
                bytes,
                etag: None,
            })
        })
    }
    fn sleep(&self, _: Duration) -> IoFuture<'_, ()> {
        Box::pin(async {})
    }
}

/// Publish a tiny pak with the desktop's required paths and two selectable heads.
fn release(dir: &Path, sequence: u64, heads: bool) {
    let issued = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_secs();
    let bootstrap: Vec<_> = include_str!("../login.txt")
        .lines()
        .filter(|p| *p != "ron/hair_paths.ron")
        .map(String::from)
        .collect();
    let mut entries: Vec<_> = bootstrap
        .iter()
        .map(|p| (p.clone(), p.as_bytes().to_vec()))
        .collect();
    if heads {
        for sex in ['\u{b0a8}', '\u{c5ec}'] {
            entries.push((format!("data/sprite/\u{c778}\u{ac04}\u{c871}/\u{ba38}\u{b9ac}\u{d1b5}/{sex}/1_{sex}.spr"), vec![1]));
        }
    }
    let opts = PublishOptions {
        pak: dir.join("tiny.pak"),
        output: dir.join("origin"),
        key_file: dir.join("seed"),
        policy: Policy {
            allow: entries.iter().map(|(p, _)| p.clone()).collect(),
            bootstrap,
            trust_paths: vec![],
        },
        channel: "stable".into(),
        sequence,
        issued,
        expires: issued + 600,
    };
    lifthrasir_pak::write_pak_parallel(&entries, &opts.pak, sequence, None, 1, |_| {}).unwrap();
    fs::write(&opts.key_file, [13; 32]).unwrap();
    let candidate = stage_release(&opts).unwrap();
    promote(&opts.output, &candidate, issued).unwrap();
}

fn launch(dir: &Path, mode: &str) -> StartupStatus {
    fs::write(
        dir.join("publisher.pub"),
        SigningKey::from_bytes(&[13; 32]).verifying_key().as_bytes(),
    )
    .unwrap();
    fs::write(
        dir.join("login.toml"),
        "[server]\nip='game.example'\nport=6900",
    )
    .unwrap();
    let loader = dir.join("loader.toml");
    fs::write(&loader,format!("[distribution]\nmode='{mode}'\nbase_url='https://cdn.example/'\nchannel='stable'\npublic_key='publisher.pub'\nlogin='login.toml'\ncache_dir='cache'\nbudget=65536")).unwrap();
    let backend = Backend::new(Origin(dir.join("origin")), MemoryStore::default())
        .with_install_root(dir.join("install"));
    let mut app = App::new();
    configure_with(&mut app, &loader, move |_| Ok(backend.clone())).unwrap();
    app.add_plugins((MinimalPlugins, AssetPlugin::default()));
    settle(&mut app)
}

#[test]
fn invalid_catalog_preserves_active_install() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    release(dir, 1, true);
    assert_eq!(launch(dir, "hybrid"), StartupStatus::Ready);
    let active = dir.join("install/active.json");
    let previous = fs::read(&active).unwrap();
    release(dir, 2, false);
    assert!(
        matches!(launch(dir,"hybrid"),StartupStatus::Blocked(reason) if reason.contains("hair_paths.ron"))
    );
    assert!(
        fs::read(active).unwrap() == previous,
        "invalid bootstrap replaced active.json"
    );
}

#[test]
fn published_desktop_bootstrap_is_usable() {
    let tmp = tempfile::tempdir().unwrap();
    release(tmp.path(), 1, true);
    for mode in ["remote", "hybrid"] {
        assert_eq!(launch(tmp.path(), mode), StartupStatus::Ready);
    }
}
