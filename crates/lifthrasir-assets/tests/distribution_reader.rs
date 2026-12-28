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
async fn session(http: &MemoryFetch) -> Session {
    let key = SigningKey::from_bytes(&[9; 32]);
    let trust = Trust {
        channel: "stable".into(),
        key: key.verifying_key(),
    };
    let put = |path: String, bytes| {
        http.responses.lock().unwrap().insert(
            path,
            Response {
                status: 200,
                bytes,
                etag: None,
            },
        );
    };
    let (entry, data) = encode_object(b"fixture", Codec::Stored).unwrap();
    put(entry.object_path(), data);
    let rows = [
        "ron/jobs.ron",
        "ron/sub/a",
        "ron/sub/b",
        "ron2/other",
        "ui/start",
        "world/map.glb",
    ]
    .map(|p| (p.into(), entry));
    let mut ranges = vec![];
    for i in partition(rows.into()).unwrap() {
        put(i.range.index_path(), i.bytes);
        ranges.push(i.range);
    }
    let manifest = Manifest {
        schema: 1,
        channel: trust.channel.clone(),
        reader: 1,
        content_version: 1,
        bootstrap: vec!["ui/start".into()],
        ranges,
    };
    let signed = sign_release(
        &Publication {
            manifest,
            sequence: 1,
            issued: 1,
            expires: 5,
        },
        &key,
    )
    .unwrap();
    put(
        verify_pointer(&signed.pointer, &trust, 1)
            .unwrap()
            .manifest_path(),
        signed.manifest,
    );
    put("latest.json".into(), signed.pointer);
    let b = Backend::new(http.clone(), MemoryStore::default());
    prepare_remote(b.clone(), pin(&b, &trust, 1).await.unwrap())
        .await
        .unwrap()
}

#[test]
fn early_catalog_read_waits_without_deadlock() {
    block_on(async {
        let (app, gate) = host();
        let mut read = reader(&app).read(Path::new("ron/jobs.ron"));
        assert!(poll_once(&mut read).await.is_none());
        let trust = Trust {
            channel: "stable".into(),
            key: SigningKey::from_bytes(&[9; 32]).verifying_key(),
        };
        assert!(pin(&memory_backend(), &trust, 1).await.is_err());
        assert!(poll_once(&mut read).await.is_none());
        gate.ready(session(&MemoryFetch::default()).await).unwrap();
        assert!(gate.ready(session(&MemoryFetch::default()).await).is_err());
        let mut bytes = vec![];
        read.await.unwrap().read_to_end(&mut bytes).await.unwrap();
        assert_eq!(bytes, b"fixture");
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
