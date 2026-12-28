use super::{configure_assets, configure_with, login_paths};
use bevy::{
    asset::io::{AssetReader, AssetReaderError, PathStream, Reader, VecReader},
    prelude::*,
    tasks::futures::check_ready,
};
use lifthrasir_assets::source::{AssetSource, SharedCompositeAssetSource};
use lifthrasir_client::{
    core::{RetryDistribution, StartupStatus},
    infrastructure::config::TrustedLogin,
};
use lifthrasir_data::{hair::HAIR_PATHS, login::LOGIN_PATHS};
use lifthrasir_distribution::*;
use std::{
    fs,
    path::{Path, PathBuf},
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

mod publisher;

/// The one published path outside the login bootstrap.
const CITY: &str = "maps/city.glb";
/// Two selectable heads, enough for a usable hair catalog.
const HAIR: &str = "[\"data/sprite/\u{c778}\u{ac04}\u{c871}/\u{ba38}\u{b9ac}\u{d1b5}/\u{b0a8}/1_\u{b0a8}.spr\",\"data/sprite/\u{c778}\u{ac04}\u{c871}/\u{ba38}\u{b9ac}\u{d1b5}/\u{c5ec}/1_\u{c5ec}.spr\"]";

fn pak(path: &Path, rows: &[(&str, &[u8])]) {
    let rows = rows
        .iter()
        .map(|(name, bytes)| (name.to_string(), bytes.to_vec()))
        .collect();
    lifthrasir_pak::write_pak_parallel(&rows, path, 1, None, 1, |_| {}).unwrap();
}

/// A fresh installation: publisher key, login settings and a loader selecting `mode`.
fn install(mode: &str) -> (tempfile::TempDir, PathBuf) {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    let key = Fixture::new(&[]).trust().key;
    fs::write(dir.join("publisher.pub"), key.as_bytes()).unwrap();
    fs::write(dir.join("login.toml"), "[server]\nip='game.example'\nport=6900\n[server.security]\nmode='private_ca'\nserver_name='game.example'\nca_certificate='ca.pem'").unwrap();
    fs::write(dir.join("ca.pem"), b"trusted").unwrap();
    let loader = dir.join("loader.toml");
    fs::write(&loader, format!("[distribution]\nmode='{mode}'\nbase_url='https://cdn.example/'\nchannel='stable'\npublic_key='publisher.pub'\nlogin='login.toml'\ncache_dir='cache'\nbudget=65536\n")).unwrap();
    (tmp, loader)
}

/// Serve a release bootstrapping the login paths, plus one map that loads on demand.
fn publish(http: &MemoryFetch) {
    let mut paths: Vec<_> = login_paths().collect();
    paths.sort_unstable();
    let mut rows: Vec<(&str, &[u8])> = paths
        .iter()
        .map(|&path| match path {
            HAIR_PATHS => (path, HAIR.as_bytes()),
            _ => (path, path.as_bytes()),
        })
        .collect();
    rows.push((CITY, b"city"));
    let issued = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_secs();
    http.publish(&Fixture {
        issued,
        expires: issued + 600,
        bootstrap: paths.iter().map(|path| path.to_string()).collect(),
        ..Fixture::new(&rows)
    });
}

fn city_object() -> String {
    encode_object(b"city", Codec::Stored)
        .unwrap()
        .0
        .object_path()
}

fn launch(loader: &Path, backend: Backend) -> App {
    let mut app = App::new();
    configure_with(&mut app, loader, move |_| Ok(backend.clone())).unwrap();
    app.add_plugins((MinimalPlugins, AssetPlugin::default()));
    app
}

/// A Hybrid launch installing into `loader`'s directory.
fn hybrid(loader: &Path, http: &MemoryFetch) -> App {
    let root = loader.with_file_name("install");
    let backend = Backend::new(http.clone(), MemoryStore::default()).with_install_root(root);
    launch(loader, backend)
}

fn remote(loader: &Path, http: &MemoryFetch) -> App {
    launch(loader, Backend::new(http.clone(), MemoryStore::default()))
}

fn settle(app: &mut App) -> StartupStatus {
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        app.update();
        let status = app.world().resource::<StartupStatus>();
        if matches!(status, StartupStatus::Ready | StartupStatus::Blocked(_)) {
            return status.clone();
        }
        assert!(Instant::now() < deadline, "{status:?}");
        std::thread::sleep(Duration::from_millis(1));
    }
}

#[track_caller]
fn assert_blocked(app: &mut App, reason: &str) {
    let status = settle(app);
    assert!(
        matches!(&status, StartupStatus::Blocked(e) if e.contains(reason)),
        "expected {reason:?}, got {status:?}"
    );
    assert!(!app.world().contains_resource::<TrustedLogin>());
}

fn requests(http: &MemoryFetch, prefix: &str) -> usize {
    let requests = http.requests.lock().unwrap();
    requests
        .iter()
        .filter(|r| r.path.starts_with(prefix))
        .count()
}

#[test]
fn legacy_loader_is_offline() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    let archive = dir.join("local.pak");
    pak(&archive, &[("file", b"pak"), ("other", &[1])]);
    fs::write(dir.join("file"), b"loose").unwrap();
    let loader = dir.join("loader.toml");
    fs::write(
        &loader,
        format!(
            "[assets]\ndata_folder = '{}'\n[[assets.archive]]\npath = '{}'\npriority = 0",
            dir.display(),
            archive.display()
        ),
    )
    .unwrap();
    let mut app = App::new();
    configure_with(&mut app, &loader, |_| panic!("unexpected network")).unwrap();
    app.add_plugins((MinimalPlugins, AssetPlugin::default()))
        .update();
    assert!(!app.world().contains_resource::<StartupStatus>());
    let local = app
        .world()
        .resource::<SharedCompositeAssetSource>()
        .0
        .read()
        .unwrap();
    assert_eq!(local.load("file").unwrap(), b"loose");
    assert_eq!(local.load("other").unwrap(), [1]);
}

#[test]
fn explicit_local_mode_is_offline() {
    let tmp = tempfile::tempdir().unwrap();
    let loader = tmp.path().join("loader.toml");
    fs::write(
        &loader,
        format!(
            "[distribution]\nmode='local'\n[assets]\ndata_folder='{}'",
            tmp.path().display()
        ),
    )
    .unwrap();
    let mut app = App::new();
    configure_with(&mut app, &loader, |_| panic!("unexpected network")).unwrap();
    app.add_plugins((MinimalPlugins, AssetPlugin::default()))
        .update();
    assert!(
        app.world()
            .contains_resource::<SharedCompositeAssetSource>()
    );
}

#[test]
fn unknown_mode_is_rejected() {
    let tmp = tempfile::tempdir().unwrap();
    let loader = tmp.path().join("loader.toml");
    fs::write(&loader, "[distribution]\nmode='unknown'").unwrap();
    let error = configure_assets(&mut App::new(), &loader).unwrap_err();
    assert!(
        error.contains("loader.toml") && error.contains("unknown variant"),
        "{error}"
    );
}

#[test]
fn hybrid_blocks_login_until_the_whole_release_is_installed() {
    let (_tmp, loader) = install("hybrid");
    let http = MemoryFetch::default();
    publish(&http);
    let city = http.responses.lock().unwrap().remove(&city_object());
    let mut app = hybrid(&loader, &http);
    assert_blocked(&mut app, CITY);
    http.responses
        .lock()
        .unwrap()
        .insert(city_object(), city.unwrap());
    app.world_mut().write_message(RetryDistribution);
    assert_eq!(settle(&mut app), StartupStatus::Ready);
    assert!(app.world().contains_resource::<TrustedLogin>());
}

#[test]
fn hybrid_relaunch_downloads_no_objects() {
    let (_tmp, loader) = install("hybrid");
    let http = MemoryFetch::default();
    publish(&http);
    assert_eq!(settle(&mut hybrid(&loader, &http)), StartupStatus::Ready);
    http.requests.lock().unwrap().clear();
    assert_eq!(settle(&mut hybrid(&loader, &http)), StartupStatus::Ready);
    assert_eq!(requests(&http, "objects/"), 0);
}

#[test]
fn installed_release_is_not_an_offline_fallback() {
    let (_tmp, loader) = install("hybrid");
    let http = MemoryFetch::default();
    publish(&http);
    assert_eq!(settle(&mut hybrid(&loader, &http)), StartupStatus::Ready);
    http.responses.lock().unwrap().clear();
    assert_blocked(&mut hybrid(&loader, &http), "latest.json");
}

/// Hybrid with a required seed pak holding `bytes` under a name the release does not use.
fn seeded(bytes: &[u8]) -> (tempfile::TempDir, App) {
    let (tmp, loader) = install("hybrid");
    let config = fs::read_to_string(&loader).unwrap();
    fs::write(
        &loader,
        format!("{config}[[distribution.seeds]]\npath='old.pak'\nrequired=true"),
    )
    .unwrap();
    pak(&tmp.path().join("old.pak"), &[("renamed", bytes)]);
    let http = MemoryFetch::default();
    publish(&http);
    http.responses.lock().unwrap().remove(&city_object());
    let app = hybrid(&loader, &http);
    (tmp, app)
}

#[test]
fn seed_supplies_an_object_missing_from_the_origin() {
    let (_tmp, mut app) = seeded(b"city");
    assert_eq!(settle(&mut app), StartupStatus::Ready);
}

#[test]
fn seed_with_other_bytes_supplies_nothing() {
    let (_tmp, mut app) = seeded(b"gone");
    assert_blocked(&mut app, CITY);
}

#[test]
fn storage_failure_blocks_startup() {
    let (_tmp, loader) = install("hybrid");
    let mut app = App::new();
    configure_with(&mut app, &loader, |_| {
        Err(DistributionError::Storage("cache: disk full".into()))
    })
    .unwrap();
    app.add_plugins((MinimalPlugins, AssetPlugin::default()));
    assert_blocked(&mut app, "disk full");
}

/// Record every metadata request and fail it, so nothing is decoded.
struct Trace(std::sync::mpsc::Sender<PathBuf>);

impl AssetReader for Trace {
    async fn read_meta<'a>(&'a self, path: &'a Path) -> Result<impl Reader + 'a, AssetReaderError> {
        self.0.send(path.into()).expect("login trace receiver");
        // Stop here: NotFound would continue to loader selection and asset decoding.
        Err::<VecReader, _>(std::io::Error::other("tracing login dependency").into())
    }

    async fn read<'a>(&'a self, path: &'a Path) -> Result<impl Reader + 'a, AssetReaderError> {
        Err::<VecReader, _>(AssetReaderError::NotFound(path.into()))
    }

    async fn read_directory<'a>(
        &'a self,
        path: &'a Path,
    ) -> Result<Box<PathStream>, AssetReaderError> {
        Err(AssetReaderError::NotFound(path.into()))
    }

    async fn is_directory<'a>(&'a self, _: &'a Path) -> Result<bool, AssetReaderError> {
        Ok(false)
    }
}

/// Run the real startup and cold login systems without a window, and compare every `ro://`
/// path they request with the committed list the publisher bootstraps.
#[test]
fn cold_login_paths_are_bootstrapped() {
    use bevy::asset::{AssetMetaCheck, io::AssetSourceBuilder};
    use lifthrasir_client::core::GameState;
    use lifthrasir_client_ui::{
        cursor::NativeCursorPlugin,
        screens::{login::LoginScreenPlugin, menu_background::MenuBackgroundPlugin},
    };
    let (tx, rx) = std::sync::mpsc::channel();
    let mut app = App::new();
    app.register_asset_source(
        "ro",
        AssetSourceBuilder::new(move || Box::new(Trace(tx.clone()))),
    )
    .add_plugins((
        MinimalPlugins,
        // Bevy checks metadata before selecting a loader, even for headless images and fonts.
        AssetPlugin {
            meta_check: AssetMetaCheck::Always,
            ..default()
        },
        bevy::scene::ScenePlugin,
    ))
    .init_asset::<Image>()
    .init_asset::<Font>()
    .add_plugins((
        lifthrasir_assets::catalogs::ContentCatalogPlugin,
        NativeCursorPlugin,
        MenuBackgroundPlugin,
        LoginScreenPlugin,
    ));
    app.world_mut().run_schedule(Startup);
    app.world_mut().run_schedule(OnEnter(GameState::Login));
    // Each load task owns the asset server. The last one drops the reader and closes the channel.
    drop(app);
    let mut traced = std::collections::BTreeSet::new();
    loop {
        match rx.recv_timeout(Duration::from_secs(30)) {
            Ok(path) => traced.insert(normalize(path.to_str().unwrap()).unwrap()),
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => break,
            Err(e) => panic!("login trace never finished: {e}"),
        };
    }
    assert_eq!(
        traced.iter().map(String::as_str).collect::<Vec<_>>(),
        LOGIN_PATHS,
        "update LOGIN_PATHS in crates/lifthrasir-data/src/login.rs"
    );
}

#[test]
fn dropping_the_launch_cancels_pending_reads() {
    let (_tmp, loader) = install("remote");
    let mut app = App::new();
    configure_assets(&mut app, &loader).unwrap();
    let gate = app.world().resource::<super::Launch>().gate.clone();
    let mut waiting = Box::pin(gate.read("main_bg.jpg".as_ref()));
    assert!(check_ready(&mut waiting).is_none());
    drop(app);
    assert!(matches!(
        check_ready(&mut waiting).unwrap(),
        Err(AssetReaderError::Io(_))
    ));
}

#[test]
fn remote_blocks_until_a_release_is_published() {
    let (_tmp, loader) = install("remote");
    let http = MemoryFetch::default();
    let mut app = remote(&loader, &http);
    assert!(
        !app.world()
            .contains_resource::<SharedCompositeAssetSource>()
    );
    assert_blocked(&mut app, "latest.json");
    publish(&http);
    app.world_mut().write_message(RetryDistribution);
    assert_eq!(settle(&mut app), StartupStatus::Ready);
    assert!(app.world().contains_resource::<TrustedLogin>());
}

#[test]
fn repeated_retries_start_one_attempt() {
    let (_tmp, loader) = install("remote");
    let http = MemoryFetch::default();
    let mut app = remote(&loader, &http);
    assert_blocked(&mut app, "latest.json");
    publish(&http);
    for _ in 0..2 {
        app.world_mut().write_message(RetryDistribution);
    }
    assert_eq!(settle(&mut app), StartupStatus::Ready);
    assert_eq!(requests(&http, "latest.json"), 2);
    // A retry after startup succeeded does nothing.
    app.world_mut().write_message(RetryDistribution);
    app.update();
    assert_eq!(requests(&http, "latest.json"), 2);
}

#[test]
fn remote_bootstrap_is_read_without_requests_once_ready() {
    let (_tmp, loader) = install("remote");
    let http = MemoryFetch::default();
    publish(&http);
    let mut app = remote(&loader, &http);
    assert_eq!(settle(&mut app), StartupStatus::Ready);
    let source = app
        .world()
        .resource::<AssetServer>()
        .get_source("ro")
        .unwrap();
    let reader = source.reader();
    let before = http.requests.lock().unwrap().len();
    for path in login_paths() {
        bevy::tasks::block_on(reader.read(path.as_ref())).unwrap();
    }
    assert_eq!(http.requests.lock().unwrap().len(), before);
}
