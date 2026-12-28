//! Device-free integration of signed delivery with the shared glTF lifecycle.
use bevy::{
    asset::LoadContext,
    gltf::{
        GltfMaterial, GltfPlugin,
        extensions::{ErasedGltfExtensionHandler, GltfExtensionHandler, GltfExtensionHandlers},
    },
    image::{CompressedImageFormats, ImageLoader},
    mesh::MeshPlugin,
    prelude::*,
    tasks::block_on,
    world_serialization::WorldSerializationPlugin,
};
use lifthrasir_assets::{catalogs::MapAliasAsset, source::register_distribution_source};
use lifthrasir_distribution::*;
use lifthrasir_runtime::world::{
    LifMapData, MapGltfPlugin, MapScenePlugin, MapSceneRequest, MapSceneStatus,
};
use std::time::{Duration, Instant};

const MAP: &[u8] = include_bytes!("../../../crates/lifthrasir-runtime/tests/fixtures/mini_map.glb");
const BAD: &[u8] =
    include_bytes!("../../../crates/lifthrasir-runtime/tests/fixtures/bad_version.glb");
const GRASS: &[u8] =
    include_bytes!("../../../crates/lifthrasir-runtime/tests/fixtures/ground/tex/grass01.ktx2");
const TEXTURE: &str = "ground/tex/grass01.ktx2";
const ROOT: &str = "maps/mini/mini.glb";
const ALIASES: &str = "maps/aliases.ron";

/// Static origin switches the pointer once the GLB has left the server.
struct Switch(MemoryFetch);
impl Fetch for Switch {
    fn get(&self, request: Request) -> IoFuture<'_, Result<Response, DistributionError>> {
        Box::pin(async move {
            let response = self.0.get(request).await?;
            if response.bytes == MAP {
                self.0.publish(&Fixture {
                    sequence: 2,
                    ..Fixture::new(&[(ROOT, BAD), (TEXTURE, b"incompatible")])
                });
            }
            Ok(response)
        })
    }
    fn sleep(&self, _: Duration) -> IoFuture<'_, ()> {
        Box::pin(async {})
    }
}

/// Retain the scene's material dependencies without installing the GPU-only PBR plugin.
struct Materials;
impl GltfExtensionHandler for Materials {
    fn dyn_clone(&self) -> Box<dyn ErasedGltfExtensionHandler> {
        Box::new(Self)
    }

    fn on_material(
        &mut self,
        context: &mut LoadContext<'_>,
        _: &gltf::Material,
        _: Handle<GltfMaterial>,
        material: &GltfMaterial,
        label: &str,
    ) {
        context.add_labeled_asset(
            format!("{label}/std"),
            bevy::pbr::gltf::standard_material_from_gltf_material(material),
        );
    }

    fn on_spawn_mesh_and_material(
        &mut self,
        context: &mut LoadContext<'_>,
        _: &gltf::Primitive,
        _: &gltf::Mesh,
        _: &gltf::Material,
        entity: &mut EntityWorldMut,
        label: &str,
    ) {
        entity.insert(MeshMaterial3d(
            context.get_label_handle::<StandardMaterial>(format!("{label}/std")),
        ));
    }
}

/// Start only asset and world plugins. No renderer, window or audio device.
fn load(session: Session, path: String) -> Result<LifMapData, String> {
    let mut app = App::new();
    let gate = register_distribution_source(&mut app);
    app.add_plugins((
        MinimalPlugins,
        TransformPlugin,
        AssetPlugin::default(),
        ImagePlugin::default(),
        MeshPlugin,
        WorldSerializationPlugin,
        GltfPlugin::default(),
        MapGltfPlugin,
        MapScenePlugin,
    ));
    app.register_asset_loader(ImageLoader::new(CompressedImageFormats::BC))
        .init_asset::<StandardMaterial>();
    app.register_type::<MeshMaterial3d<StandardMaterial>>();
    app.world_mut()
        .resource_mut::<GltfExtensionHandlers>()
        .0
        .write_blocking()
        .push(Box::new(Materials));
    app.finish();
    app.cleanup();
    gate.ready(session).unwrap();
    let root = app.world_mut().spawn(MapSceneRequest { path }).id();
    let deadline = Instant::now() + Duration::from_secs(60);
    loop {
        app.update();
        match app.world().get::<MapSceneStatus>(root) {
            Some(MapSceneStatus::Ready) => {
                return Ok(app.world().get::<LifMapData>(root).unwrap().clone());
            }
            Some(MapSceneStatus::Failed(e)) => return Err(e.clone()),
            _ => assert!(Instant::now() < deadline, "map never settled"),
        }
        std::thread::sleep(Duration::from_millis(2));
    }
}

/// Audit every request, including requests made by the glTF dependency loader.
struct ObjectOrigin(Backend);
impl Fetch for ObjectOrigin {
    fn get(&self, request: Request) -> IoFuture<'_, Result<Response, DistributionError>> {
        let path = &request.path;
        assert!(
            !path.to_ascii_lowercase().ends_with(".pak"),
            "unexpected archive request"
        );
        assert!(
            path == "latest.json"
                || ["releases/", "indexes/", "objects/"]
                    .iter()
                    .any(|prefix| path.starts_with(prefix))
        );
        Box::pin(self.0.get(request))
    }
    fn sleep(&self, _: Duration) -> IoFuture<'_, ()> {
        Box::pin(async {})
    }
}

/// Only use an authorized, already published, read-only test origin.
#[test]
#[ignore = "requires a signed Prontera HTTPS origin and installed public key"]
fn prontera_from_prepared_origin() {
    let key = std::fs::read(std::env::var_os("LIFTHRASIR_TEST_KEY").unwrap()).unwrap();
    let trust = Trust {
        key: VerifyingKey::try_from(key.as_slice()).unwrap(),
        channel: std::env::var("LIFTHRASIR_TEST_CHANNEL").unwrap(),
    };
    let tmp = tempfile::tempdir().unwrap();
    let origin = native_backend(NativeOptions {
        root: std::env::var("LIFTHRASIR_TEST_ROOT").unwrap(),
        scope: trust.scope(),
        directory: tmp.path().to_owned(),
        budget: 0,
    })
    .unwrap();
    let backend = Backend::new(ObjectOrigin(origin), MemoryStore::default());
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs();
    let release = block_on(pin(&backend, &trust, now)).unwrap();
    let session = block_on(prepare_remote(backend, release)).unwrap();
    let aliases: MapAliasAsset =
        ron::de::from_bytes(&block_on(session.read(ALIASES)).unwrap()).unwrap();
    let name = aliases.0.map("prontera");
    let map = load(session, format!("ro://maps/{name}/{name}.glb")).unwrap();
    assert!(!map.altitude.cells.is_empty());
}

/// Publish a town alias for the mini map, with `root` as its GLB bytes.
fn origin(root: &[u8]) -> (MemoryFetch, Trust) {
    let http = MemoryFetch::default();
    let aliases = br#"(maps:{"town":"mini"},minimaps:{})"#;
    let trust = http.publish(&Fixture::new(&[
        (ALIASES, aliases),
        (ROOT, root),
        (TEXTURE, GRASS),
    ]));
    (http, trust)
}

fn object(bytes: &[u8]) -> String {
    encode_object(bytes, Codec::Stored).unwrap().0.object_path()
}

/// The origin republishes an incompatible release as soon as the GLB is fetched.
fn remote(http: &MemoryFetch, trust: &Trust) -> Session {
    let backend = Backend::new(Switch(http.clone()), MemoryStore::default());
    let release = block_on(pin(&backend, trust, 1)).unwrap();
    block_on(prepare_remote(backend, release)).unwrap()
}

/// Resolve `town` through the published alias table, as the client does.
fn load_town(session: Session) -> (String, Result<LifMapData, String>) {
    let table: MapAliasAsset =
        ron::de::from_bytes(&block_on(session.read(ALIASES)).unwrap()).unwrap();
    let name = table.0.map("town");
    let uri = format!("ro://maps/{name}/{name}.glb");
    let result = load(session, uri.clone());
    (uri, result)
}

#[track_caller]
fn assert_mini_grid(map: &LifMapData) {
    let altitude = &map.altitude;
    assert_eq!(
        (altitude.width, altitude.height, altitude.cells.len()),
        (4, 4, 16)
    );
    assert!(!altitude.cells[7].cell_type.is_walkable());
}

#[test]
fn remote_map_stays_on_pinned_release() {
    let (http, trust) = origin(MAP);
    let (_, map) = load_town(remote(&http, &trust));
    assert_mini_grid(&map.unwrap());
    let requests = http.requests.lock().unwrap();
    let position = |path: &str| requests.iter().position(|r| r.path == path).unwrap();
    assert!(position(&object(MAP)) < position(&object(GRASS)));
    assert_eq!(
        requests.iter().filter(|r| r.path == "latest.json").count(),
        1
    );
    let latest = &http.responses.lock().unwrap()["latest.json"].bytes;
    assert_eq!(
        verify_pointer(latest, &trust, 1).unwrap().sequence,
        2,
        "the origin never switched, so the pin was not exercised"
    );
}

#[test]
fn hybrid_map_loads_without_network() {
    let (http, trust) = origin(MAP);
    let tmp = tempfile::tempdir().unwrap();
    let backend = Backend::new(http.clone(), MemoryStore::default()).with_install_root(tmp.path());
    let session = block_on(prepare_hybrid(backend, &trust, &[], &())).unwrap();
    http.responses.lock().unwrap().clear();
    http.requests.lock().unwrap().clear();
    let (_, map) = load_town(session);
    assert_mini_grid(&map.unwrap());
    assert!(http.requests.lock().unwrap().is_empty());
}

#[test]
fn missing_texture_fails_the_map() {
    let (http, trust) = origin(MAP);
    http.responses.lock().unwrap().remove(&object(GRASS));
    let (uri, map) = load_town(remote(&http, &trust));
    let error = map.expect_err("a failed dependency must prevent readiness");
    assert!(error.contains(&uri) && error.contains(TEXTURE), "{error}");
}

#[test]
fn incompatible_map_version_fails() {
    let (http, trust) = origin(BAD);
    let (uri, map) = load_town(remote(&http, &trust));
    let error = map.expect_err("an incompatible map must prevent readiness");
    assert!(error.contains(&uri), "{error}");
}
