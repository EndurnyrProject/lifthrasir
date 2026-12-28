//! Exercise the registered Bevy source, not a standalone copy of its reader.
#![cfg(not(target_arch = "wasm32"))]
use bevy::app::{App, TaskPoolPlugin};
use bevy::asset::{
    AssetPath, AssetPlugin, AssetServer,
    io::{AssetReaderError, ErasedAssetReader},
};
use futures_lite::{
    AsyncReadExt, StreamExt,
    future::{block_on, poll_once},
};
use lifthrasir_assets::source::{SessionGate, register_distribution_source};
use lifthrasir_distribution::*;
use std::path::{Path, PathBuf};

fn host() -> (App, SessionGate) {
    let mut app = App::new();
    app.add_plugins(TaskPoolPlugin::default());
    let gate = register_distribution_source(&mut app);
    app.add_plugins(AssetPlugin::default());
    (app, gate)
}
fn reader(app: &App) -> &dyn ErasedAssetReader {
    app.world()
        .resource::<AssetServer>()
        .get_source("ro")
        .unwrap()
        .reader()
}
const PATHS: [&str; 6] = [
    "ui/start",
    "ron/jobs.ron",
    "ron/sub/a",
    "ron/sub/b",
    "ron2/other",
    "world/map.glb",
];

/// Publish every path with the same bytes and open a Remote session on it.
async fn session(http: &MemoryFetch) -> Session {
    let trust = http.publish(&Fixture::new(&PATHS.map(|path| (path, &b"fixture"[..]))));
    let b = Backend::new(http.clone(), MemoryStore::default());
    prepare_remote(b.clone(), pin(&b, &trust, 1).await.unwrap())
        .await
        .unwrap()
}

#[test]
fn early_read_waits_for_the_session() {
    block_on(async {
        let (app, gate) = host();
        let mut read = reader(&app).read(Path::new("ron/jobs.ron"));
        assert!(poll_once(&mut read).await.is_none());
        gate.ready(session(&MemoryFetch::default()).await).unwrap();
        let mut bytes = vec![];
        read.await.unwrap().read_to_end(&mut bytes).await.unwrap();
        assert_eq!(bytes, b"fixture");
    });
}

#[test]
fn live_session_cannot_be_replaced() {
    block_on(async {
        let (_app, gate) = host();
        gate.ready(session(&MemoryFetch::default()).await).unwrap();
        assert!(matches!(
            gate.ready(session(&MemoryFetch::default()).await),
            Err(DistributionError::InvalidData("ro session already settled"))
        ));
    });
}

#[test]
fn cancel_fails_waiting_reads() {
    block_on(async {
        let (app, gate) = host();
        let mut read = reader(&app).read(Path::new("ron/jobs.ron"));
        assert!(poll_once(&mut read).await.is_none());
        gate.cancel();
        assert!(matches!(read.await, Err(AssetReaderError::Io(_))));
    });
}

#[test]
fn asset_reader_preserves_paths() {
    block_on(async {
        let (app, gate) = host();
        let http = MemoryFetch::default();
        gate.ready(session(&http).await).unwrap();
        let r = reader(&app);
        http.requests.lock().unwrap().clear();
        let path = AssetPath::parse("ro://ron/jobs.ron#label");
        assert!(matches!(
            r.read_meta(path.path()).await,
            Err(AssetReaderError::NotFound(_))
        ));
        assert!(
            !http
                .requests
                .lock()
                .unwrap()
                .iter()
                .any(|r| r.path.starts_with("objects/"))
        );
        assert!(r.read(path.path()).await.is_ok());
        assert!(r.is_directory(Path::new("ron")).await.unwrap());
        assert!(!r.is_directory(Path::new("ro")).await.unwrap());
        assert_eq!(
            r.read_directory(Path::new("ron"))
                .await
                .unwrap()
                .collect::<Vec<_>>()
                .await,
            [PathBuf::from("ron/jobs.ron"), PathBuf::from("ron/sub")]
        );
        http.responses.lock().unwrap().clear();
        assert!(matches!(
            r.read(Path::new("world/map.glb")).await,
            Err(AssetReaderError::Io(_))
        ));
    });
}
