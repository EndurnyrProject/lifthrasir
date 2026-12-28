use super::{configure_assets, configure_with};
use bevy::prelude::*;
use lifthrasir_assets::source::{AssetSource, SharedCompositeAssetSource};
use lifthrasir_client::{
    core::{RetryDistribution, StartupStatus},
    infrastructure::config::TrustedLogin,
};
use lifthrasir_distribution::*;
use std::{
    fs,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

#[test]
fn legacy_loader_is_offline() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    let pak = dir.join("local.pak");
    lifthrasir_pak::write_pak_parallel(
        &vec![("file".into(), b"pak".to_vec()), ("other".into(), vec![1])],
        &pak,
        1,
        None,
        1,
        |_| {},
    )
    .unwrap();
    fs::write(dir.join("file"), b"loose").unwrap();
    let loader = dir.join("loader.toml");
    fs::write(
        &loader,
        format!(
            "[assets]\ndata_folder = '{}'\n[[assets.archive]]\npath = '{}'\npriority = 0",
            dir.display(),
            pak.display()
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
    fs::write(&loader, "[distribution]\nmode='unknown'").unwrap();
    assert!(configure_assets(&mut App::new(), &loader).is_err());
}

mod publisher;

/// Publish a signed synthetic bootstrap using the installation key.
fn publish(http: &MemoryFetch, key: &SigningKey) {
    let mut files = http.responses.lock().unwrap();
    let mut put = |name: String, bytes| {
        files.insert(
            name,
            Response {
                status: 200,
                bytes,
                etag: None,
            },
        );
    };
    let hair = "[\"data/sprite/\u{c778}\u{ac04}\u{c871}/\u{ba38}\u{b9ac}\u{d1b5}/\u{b0a8}/1_\u{b0a8}.spr\",\"data/sprite/\u{c778}\u{ac04}\u{c871}/\u{ba38}\u{b9ac}\u{d1b5}/\u{c5ec}/1_\u{c5ec}.spr\"]";
    let mut rows = vec![];
    let bootstrap: Vec<_> = include_str!("login.txt")
        .lines()
        .map(String::from)
        .collect();
    for path in &bootstrap {
        let bytes = if path == "ron/hair_paths.ron" {
            hair.as_bytes()
        } else {
            path.as_bytes()
        };
        let (entry, data) = encode_object(bytes, Codec::Stored).unwrap();
        put(entry.object_path(), data);
        rows.push((path.clone(), entry));
    }
    let (city, data) = encode_object(b"city", Codec::Stored).unwrap();
    put(city.object_path(), data);
    rows.push(("maps/city.glb".into(), city));
    let mut ranges = vec![];
    for index in partition(rows).unwrap() {
        put(index.range.index_path(), index.bytes);
        ranges.push(index.range);
    }
    let trust = Trust {
        channel: "stable".into(),
        key: key.verifying_key(),
    };
    let manifest = Manifest {
        schema: 1,
        channel: trust.channel.clone(),
        reader: 1,
        content_version: 1,
        bootstrap,
        ranges,
    };
    let issued = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_secs();
    let signed = sign_release(
        &Publication {
            manifest,
            sequence: 1,
            issued,
            expires: issued + 600,
        },
        key,
    )
    .unwrap();
    put(
        verify_pointer(&signed.pointer, &trust, issued)
            .unwrap()
            .manifest_path(),
        signed.manifest,
    );
    put("latest.json".into(), signed.pointer);
}

#[test]
fn hybrid_login_requires_entire_release() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    let key = SigningKey::from_bytes(&[13; 32]);
    fs::write(dir.join("publisher.pub"), key.verifying_key().as_bytes()).unwrap();
    fs::write(
        dir.join("login.toml"),
        "[server]\nip='game.example'\nport=6900",
    )
    .unwrap();
    let loader = dir.join("loader.toml");
    let config = "[distribution]\nmode='hybrid'\nbase_url='https://cdn.example/'\nchannel='stable'\npublic_key='publisher.pub'\nlogin='login.toml'\ncache_dir='cache'\nbudget=65536\n";
    fs::write(&loader, config).unwrap();
    let http = MemoryFetch::default();
    publish(&http, &key);
    let city = encode_object(b"city", Codec::Stored)
        .unwrap()
        .0
        .object_path();
    let response = http.responses.lock().unwrap().remove(&city).unwrap();
    let launch = |name: &str| {
        let backend =
            Backend::new(http.clone(), MemoryStore::default()).with_install_root(dir.join(name));
        let mut app = App::new();
        configure_with(&mut app, &loader, move |_| Ok(backend.clone())).unwrap();
        app.add_plugins((MinimalPlugins, AssetPlugin::default()));
        app
    };
    let mut app = launch("install");
    assert!(matches!(settle(&mut app),StartupStatus::Blocked(e) if e.contains("maps/city.glb")));
    assert!(!app.world().contains_resource::<TrustedLogin>());
    http.responses
        .lock()
        .unwrap()
        .insert(city.clone(), response);
    app.world_mut().write_message(RetryDistribution);
    assert_eq!(settle(&mut app), StartupStatus::Ready);
    assert!(app.world().contains_resource::<TrustedLogin>());
    drop(app);
    http.requests.lock().unwrap().clear();
    assert_eq!(settle(&mut launch("install")), StartupStatus::Ready);
    assert!(
        !http
            .requests
            .lock()
            .unwrap()
            .iter()
            .any(|r| r.path.starts_with("objects/"))
    );
    fs::write(
        &loader,
        format!("{config}[[distribution.seeds]]\npath='old.pak'\nrequired=true"),
    )
    .unwrap();
    let write = |bytes: &[u8]| {
        lifthrasir_pak::write_pak_parallel(
            &vec![("renamed".into(), bytes.to_vec())],
            &dir.join("old.pak"),
            1,
            None,
            1,
            |_| {},
        )
        .unwrap()
    };
    write(b"city");
    http.responses.lock().unwrap().remove(&city);
    assert_eq!(settle(&mut launch("seeded")), StartupStatus::Ready);
    write(b"gone");
    assert!(
        matches!(settle(&mut launch("changed")),StartupStatus::Blocked(e) if e.contains("maps/city.glb"))
    );
    http.responses.lock().unwrap().clear();
    assert!(
        matches!(settle(&mut launch("install")),StartupStatus::Blocked(e) if e.contains("latest.json"))
    );
    let mut full = App::new();
    configure_with(&mut full, &loader, |_| {
        Err(DistributionError::Storage("cache: disk full".into()))
    })
    .unwrap();
    full.add_plugins((MinimalPlugins, AssetPlugin::default()));
    assert!(matches!(settle(&mut full),StartupStatus::Blocked(e) if e.contains("disk full")));
    fs::write(
        &loader,
        format!(
            "[distribution]\nmode='local'\n[assets]\ndata_folder='{}'",
            dir.display()
        ),
    )
    .unwrap();
    let mut local = App::new();
    configure_with(&mut local, &loader, |_| panic!("unexpected HTTP")).unwrap();
    local
        .add_plugins((MinimalPlugins, AssetPlugin::default()))
        .update();
    assert!(
        local
            .world()
            .contains_resource::<SharedCompositeAssetSource>()
    );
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

/// Trace the actual startup handles and cold login scene without opening a window.
#[test]
fn cold_login_paths_are_bootstrapped() {
    use lifthrasir_client::core::GameState;
    use lifthrasir_client_ui::{
        cursor::NativeCursorPlugin,
        screens::{login::LoginScreenPlugin, menu_background::MenuBackgroundPlugin},
    };
    let mut app = App::new();
    let _gate = lifthrasir_assets::source::register_distribution_source(&mut app);
    app.add_plugins((
        MinimalPlugins,
        AssetPlugin::default(),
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
    let world = app.world_mut();
    world.run_schedule(Startup);
    world.run_schedule(OnEnter(GameState::Login));
    let server = world.resource::<AssetServer>().clone();
    let mut paths = std::collections::BTreeSet::new();
    for node in world.query::<&ImageNode>().iter(world) {
        if let Some(path) = node.image.path() {
            paths.insert(path.to_string());
        }
    }
    for font in world.query::<&TextFont>().iter(world) {
        if let bevy::text::FontSource::Handle(font) = &font.font
            && let Some(path) = font.path()
        {
            paths.insert(path.to_string());
        }
    }
    let mut expected = std::collections::BTreeSet::new();
    for path in include_str!("login.txt")
        .lines()
        .filter(|p| *p != "ron/hair_paths.ron")
    {
        let uri = format!("ro://{path}");
        assert!(server.get_path_id(uri.clone()).is_some(), "{uri}");
        if path.starts_with("ron/")
            || path.starts_with("maps/")
            || path.starts_with("textures/ui/cursors/")
        {
            paths.insert(uri.clone());
        }
        expected.insert(uri);
    }
    _gate.cancel();
    assert_eq!(paths, expected);
}

#[test]
fn remote_boot_without_pak() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    let key = SigningKey::from_bytes(&[13; 32]);
    fs::write(dir.join("publisher.pub"), key.verifying_key().as_bytes()).unwrap();
    fs::write(dir.join("login.toml"),"[server]\nip='game.example'\nport=6900\n[server.security]\nmode='private_ca'\nserver_name='game.example'\nca_certificate='ca.pem'").unwrap();
    fs::write(dir.join("ca.pem"), b"trusted").unwrap();
    let loader = dir.join("loader.toml");
    fs::write(&loader,"[distribution]\nmode='remote'\nbase_url='https://cdn.example/'\nchannel='stable'\npublic_key='publisher.pub'\nlogin='login.toml'\ncache_dir='cache'\nbudget=65536").unwrap();
    let mut cancelled = App::new();
    configure_assets(&mut cancelled, &loader).unwrap();
    let gate = cancelled.world().resource::<super::Launch>().gate.clone();
    use bevy::asset::io::AssetReader;
    let mut waiting = Box::pin(gate.read("main_bg.jpg".as_ref()));
    assert!(bevy::tasks::futures::check_ready(&mut waiting).is_none());
    drop(cancelled);
    assert!(
        bevy::tasks::futures::check_ready(&mut waiting)
            .unwrap()
            .is_err()
    );
    let http = MemoryFetch::default();
    let backend = Backend::new(http.clone(), MemoryStore::default());
    let mut app = App::new();
    configure_with(&mut app, &loader, move |_| Ok(backend.clone())).unwrap();
    app.add_plugins((MinimalPlugins, AssetPlugin::default()));
    assert!(
        !app.world()
            .contains_resource::<SharedCompositeAssetSource>()
    );
    assert!(matches!(settle(&mut app), StartupStatus::Blocked(_)));
    assert!(!app.world().contains_resource::<TrustedLogin>());
    publish(&http, &key);
    for _ in 0..2 {
        app.world_mut().write_message(RetryDistribution);
    }
    assert_eq!(settle(&mut app), StartupStatus::Ready);
    assert!(app.world().contains_resource::<TrustedLogin>());
    let source = app
        .world()
        .resource::<AssetServer>()
        .get_source("ro")
        .unwrap();
    let reader = source.reader();
    let before = http.requests.lock().unwrap().len();
    for path in include_str!("login.txt").lines() {
        bevy::tasks::block_on(reader.read(path.as_ref())).unwrap();
    }
    assert_eq!(http.requests.lock().unwrap().len(), before);
    app.world_mut().write_message(RetryDistribution);
    app.update();
    assert_eq!(
        http.requests
            .lock()
            .unwrap()
            .iter()
            .filter(|r| r.path == "latest.json")
            .count(),
        2
    );
}
