//! Zone entries, warps and redirects over real map loads, with the test standing in
//! for the network adapter.

use super::*;
use crate::core::state::GameState;
use crate::domain::character::plugin::CharacterDomainAutoPlugin;
use crate::domain::entities::character::SpawnCharacterSpriteEvent;
use crate::domain::entities::character::components::{
    CharacterData, CharacterMeta, CharacterStats,
};
use crate::domain::entities::markers::{Homunculus, LocalPlayer};
use crate::domain::entities::registry::EntityRegistry;
use crate::domain::homunculus::{HomunculusPlugin, HomunculusState};
use crate::domain::input::TargetingMode;
use crate::domain::inventory::Inventory;
use crate::domain::settings::Keybinds;
use crate::domain::vending::VendingIntent;
use crate::domain::world::WorldDomainPlugin;
use crate::domain::world::plugin::ZoneDomainAutoPlugin;
use crate::presentation::ui::events::ShowSystemDialog;
use crate::presentation::world::activate_selected_scene;
use bevy::state::app::StatesPlugin;
use lifthrasir_runtime::actors::sprites::systems::events::EquipmentChangeEvent;
use lifthrasir_runtime::rendering::coordinates::spawn_coords_to_world_position;
use net_contract::commands::{ConnectZone, LocalMapLoaded, LocalPlayerReady};
use net_contract::dto::{HomunculusLifecycle, HomunculusSnapshot, ZoneServerInfo};
use net_contract::events::{
    HomunculusIngress, HomunculusIngressPayload, HomunculusReady, MapChangeRequested, ZoneEntered,
    ZoneServerInfoReceived,
};
use net_contract::state::{SessionTokens, UserSession, ZoneSession, ZoneSessionGeneration};

const CHAR_ID: u32 = 42;

#[derive(Resource, Default)]
struct Sent {
    connects: Vec<ConnectZone>,
    maps_loaded: usize,
    players_ready: usize,
}

fn record(
    mut sent: ResMut<Sent>,
    mut connects: MessageReader<ConnectZone>,
    mut maps: MessageReader<LocalMapLoaded>,
    mut players: MessageReader<LocalPlayerReady>,
) {
    sent.connects.extend(connects.read().cloned());
    sent.maps_loaded += maps.read().count();
    sent.players_ready += players.read().count();
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Move {
    Warp(&'static str),
    Redirect(&'static str),
}

/// A move the adapter reads in the frame the current map finishes loading.
#[derive(Resource)]
struct AtFinish(Move);

fn move_at_finish(
    mut commands: Commands,
    at_finish: Option<Res<AtFinish>>,
    finished: Query<(), Added<MapData>>,
) {
    if let Some(at_finish) = at_finish
        && !finished.is_empty()
    {
        let next = at_finish.0;
        commands.queue(move |world: &mut World| receive(world, next));
        commands.remove_resource::<AtFinish>();
    }
}

fn receive(world: &mut World, next: Move) {
    match next {
        Move::Warp(map) => {
            world.write_message(MapChangeRequested {
                map_name: map.into(),
                x: 7,
                y: 8,
            });
        }
        Move::Redirect(map) => {
            world.write_message(ZoneServerInfoReceived {
                zone_server_info: ZoneServerInfo {
                    char_id: CHAR_ID,
                    map_name: map.into(),
                    ip: [127, 0, 0, 1],
                    port: 5122,
                    auth_token: vec![9; 32],
                },
            });
        }
    }
}

fn zone_app(root: &tempfile::TempDir) -> App {
    let mut composite = CompositeAssetSource::new();
    composite.add_source(Box::new(DataFolderSource::new(root.path())));
    let composite = Arc::new(RwLock::new(composite));

    let mut app = App::new();
    app.register_asset_source(
        AssetSourceId::Name("ro".into()),
        AssetSourceBuilder::new(move || Box::new(HierarchicalAssetReader::new(composite.clone()))),
    );
    app.add_plugins((
        MinimalPlugins,
        StatesPlugin,
        TransformPlugin,
        AssetPlugin::default(),
        ImagePlugin::default(),
        MeshPlugin,
        WorldSerializationPlugin,
        GltfPlugin::default(),
        lifthrasir_runtime::WorldRenderPlugin,
    ))
    .init_state::<GameState>()
    .add_plugins((
        net_contract::NetContractPlugin,
        GltfMapPlugin,
        WorldDomainPlugin,
        CharacterDomainAutoPlugin,
        ZoneDomainAutoPlugin,
        HomunculusPlugin,
    ));
    app.world_mut()
        .resource_mut::<GltfExtensionHandlers>()
        .0
        .write_blocking()
        .push(Box::new(StandardMaterialHandler));
    app.register_asset_loader(ImageLoader::new(CompressedImageFormats::BC))
        .init_asset::<RoAltitudeAsset>()
        .init_asset::<StandardMaterial>()
        .register_type::<MeshMaterial3d<StandardMaterial>>()
        .add_message::<SpawnCharacterSpriteEvent>()
        .add_message::<EquipmentChangeEvent>()
        .add_message::<ShowSystemDialog>()
        .add_message::<VendingIntent>()
        .init_resource::<Inventory>()
        .init_resource::<TargetingMode>()
        .init_resource::<EntityRegistry>()
        .init_resource::<Keybinds>()
        .init_resource::<Sent>()
        .insert_resource(UserSession {
            username: "user".into(),
            tokens: SessionTokens {
                login_id1: 2,
                account_id: 1,
                login_id2: 3,
                character_server_info: None,
            },
            login_timestamp: web_time::SystemTime::now(),
            last_login_ip: 0,
            sex: 1,
            server_list: vec![],
            selected_server: None,
            auth_token: String::new(),
            server_time: 0,
        })
        .add_systems(First, record)
        .add_systems(Update, move_at_finish.after(activate_selected_scene));
    app.finish();
    app.cleanup();
    app.world_mut().spawn((
        CharacterMeta {
            char_id: CHAR_ID,
            last_map: "mini_map".into(),
            delete_date: None,
        },
        CharacterData {
            name: "Odin".into(),
            job_id: 0,
            level: 1,
            experience: 0,
            stats: CharacterStats {
                str: 1,
                agi: 1,
                vit: 1,
                int: 1,
                dex: 1,
                luk: 1,
                max_hp: 40,
                current_hp: 40,
                max_sp: 11,
                current_sp: 11,
            },
            slot: 0,
        },
    ));
    app.world_mut()
        .resource_mut::<NextState<GameState>>()
        .set(GameState::CharacterSelection);
    app.update();
    app
}

fn state(app: &App) -> GameState {
    app.world().resource::<State<GameState>>().get().clone()
}

/// The zone answers the last connection: the adapter names its map, then its cell.
fn enter_ack(app: &mut App, map: &str, x: u32, y: u32) {
    app.world_mut().resource_mut::<ZoneSession>().map_name = map.into();
    app.world_mut().resource_mut::<ZoneSession>().char_id = CHAR_ID;
    app.world_mut().write_message(ZoneEntered {
        account_id: 1,
        x,
        y,
        dir: 0,
        start_time: 0,
    });
}

fn play(app: &mut App) {
    let deadline = Instant::now() + Duration::from_secs(30);
    loop {
        app.update();
        if state(app) == GameState::InGame {
            break;
        }
        assert!(Instant::now() < deadline, "never entered the game");
        std::thread::sleep(Duration::from_millis(2));
    }
    for _ in 0..5 {
        app.update();
    }
}

fn current_maps(app: &mut App) -> Vec<String> {
    let world = app.world_mut();
    let mut maps = world.query::<&MapData>();
    maps.iter(world).map(|map| map.name.clone()).collect()
}

fn local_players(app: &mut App) -> Vec<(Entity, Vec3)> {
    let world = app.world_mut();
    let mut players = world.query_filtered::<(Entity, &Transform), With<LocalPlayer>>();
    players
        .iter(world)
        .map(|(entity, transform)| (entity, transform.translation))
        .collect()
}

fn two_maps() -> tempfile::TempDir {
    let root = stage_map("mini_map", "mini_map.glb");
    stage_map_into(&root, "no_water", "no_water.glb");
    root
}

#[test]
fn redirect_reconnects_before_loading_and_keeps_only_the_local_player() {
    let root = two_maps();
    let mut app = zone_app(&root);
    receive(app.world_mut(), Move::Redirect("mini_map"));
    app.update();
    app.update();
    assert_eq!(state(&app), GameState::Connecting);
    enter_ack(&mut app, "mini_map", 5, 6);
    play(&mut app);
    assert_eq!(current_maps(&mut app), ["mini_map"]);
    let players = local_players(&mut app);
    assert_eq!(players.len(), 1);
    assert_eq!(players[0].1, spawn_coords_to_world_position(5, 6));
    assert_eq!(app.world().resource::<Sent>().maps_loaded, 1);
    assert_eq!(app.world().resource::<Sent>().players_ready, 1);

    let companion = app.world_mut().spawn(MapScoped).id();
    app.world_mut()
        .resource_mut::<EntityRegistry>()
        .register_entity(900, companion);
    receive(app.world_mut(), Move::Redirect("no_water"));
    for _ in 0..5 {
        app.update();
    }
    assert_eq!(state(&app), GameState::Connecting);
    assert!(current_maps(&mut app).is_empty());
    assert!(app.world().get_entity(companion).is_err());
    let registry = app.world().resource::<EntityRegistry>();
    assert_eq!(registry.get_entity(900), None);
    assert_eq!(registry.get_entity(CHAR_ID), Some(players[0].0));
    let connect = app.world().resource::<Sent>().connects.last().unwrap();
    assert_eq!(connect.address, "127.0.0.1:5122");
    assert_eq!(
        (connect.account_id, connect.login_id1, connect.login_id2),
        (1, 2, 3)
    );
    assert_eq!((connect.char_id, connect.sex), (CHAR_ID, 1));
    assert_eq!(connect.zone_auth_token, vec![9; 32]);

    enter_ack(&mut app, "no_water", 7, 8);
    play(&mut app);
    assert_eq!(current_maps(&mut app), ["no_water"]);
    assert_eq!(
        local_players(&mut app),
        [(players[0].0, spawn_coords_to_world_position(7, 8))]
    );
    let sent = app.world().resource::<Sent>();
    assert_eq!((sent.connects.len(), sent.maps_loaded), (2, 2));
    assert_eq!(
        sent.players_ready, 2,
        "the new zone waits for the player too"
    );
}

#[test]
fn second_move_replaces_an_unfinished_load() {
    for next in [
        Move::Warp("no_water"),
        Move::Warp("mini_map"),
        Move::Redirect("no_water"),
    ] {
        for at_finish in [false, true] {
            for already_playing in [false, true] {
                let case = format!("{next:?}, at_finish: {at_finish}, playing: {already_playing}");
                let root = two_maps();
                let mut app = zone_app(&root);
                if already_playing {
                    receive(app.world_mut(), Move::Redirect("no_water"));
                    app.update();
                    enter_ack(&mut app, "no_water", 1, 2);
                    play(&mut app);
                }
                let player = local_players(&mut app);

                receive(app.world_mut(), Move::Redirect("mini_map"));
                app.update();
                app.update();
                *app.world_mut().resource_mut::<Sent>() = Sent::default();
                enter_ack(&mut app, "mini_map", 5, 6);
                if at_finish {
                    app.insert_resource(AtFinish(next));
                } else {
                    receive(app.world_mut(), next);
                }
                if let Move::Redirect(map) = next {
                    let deadline = Instant::now() + Duration::from_secs(30);
                    while app.world().resource::<Sent>().connects.is_empty() {
                        app.update();
                        assert!(Instant::now() < deadline, "{case}: never reconnected");
                        std::thread::sleep(Duration::from_millis(2));
                    }
                    for _ in 0..5 {
                        app.update();
                    }
                    assert_eq!(state(&app), GameState::Connecting, "{case}");
                    assert!(current_maps(&mut app).is_empty(), "{case}");
                    enter_ack(&mut app, map, 7, 8);
                }
                play(&mut app);

                let (Move::Warp(map) | Move::Redirect(map)) = next;
                assert_eq!(current_maps(&mut app), [map], "{case}");
                assert_eq!(
                    app.world().resource::<Sent>().maps_loaded,
                    1,
                    "{case}: only the current map is reported as loaded"
                );
                let players = local_players(&mut app);
                assert_eq!(players.len(), 1, "{case}");
                assert_eq!(players[0].1, spawn_coords_to_world_position(7, 8), "{case}");
                if already_playing {
                    assert_eq!(players[0].0, player[0].0, "{case}");
                }
                assert!(
                    !app.world()
                        .contains_resource::<crate::domain::world::Warping>(),
                    "{case}"
                );
            }
        }
    }
}

#[test]
fn local_warp_keeps_the_zone_connection() {
    let root = two_maps();
    let mut app = zone_app(&root);
    receive(app.world_mut(), Move::Redirect("mini_map"));
    app.update();
    enter_ack(&mut app, "mini_map", 5, 6);
    play(&mut app);
    receive(app.world_mut(), Move::Warp("no_water"));
    app.update();
    play(&mut app);
    assert_eq!(current_maps(&mut app), ["no_water"]);
    assert_eq!(local_players(&mut app).len(), 1);
    let sent = app.world().resource::<Sent>();
    assert_eq!((sent.connects.len(), sent.maps_loaded), (1, 2));
}

/// The zone spawns the player's companion and sends its owner snapshot.
fn spawn_companion(app: &mut App, gid: u32, connection: u64, sequence: u32) -> Entity {
    let entity = app.world_mut().spawn((Homunculus, MapScoped)).id();
    app.world_mut()
        .resource_mut::<EntityRegistry>()
        .register_entity(gid, entity);
    let generation = ZoneSessionGeneration(connection);
    app.world_mut()
        .write_message(HomunculusReady { generation });
    app.world_mut().write_message(HomunculusIngress {
        generation,
        sequence,
        payload: HomunculusIngressPayload::State(HomunculusSnapshot {
            durable_id: 8,
            world_gid: Some(gid),
            lifecycle: HomunculusLifecycle::Active,
            ..default()
        }),
    });
    app.update();
    entity
}

#[test]
fn redirect_reacquires_the_companion_under_its_new_id() {
    let root = two_maps();
    let mut app = zone_app(&root);
    receive(app.world_mut(), Move::Redirect("mini_map"));
    app.insert_resource(ZoneSessionGeneration(1));
    app.update();
    enter_ack(&mut app, "mini_map", 5, 6);
    play(&mut app);
    let controlled = |app: &App| {
        let companion = app.world().resource::<HomunculusState>();
        companion.controlled_gid().zip(companion.controlled_actor())
    };
    let old = spawn_companion(&mut app, 900, 1, 50);
    assert_eq!(controlled(&app), Some((900, old)));

    receive(app.world_mut(), Move::Redirect("no_water"));
    app.update();
    app.insert_resource(ZoneSessionGeneration(2));
    app.update();
    assert!(app.world().get_entity(old).is_err());
    assert_eq!(controlled(&app), None);

    enter_ack(&mut app, "no_water", 7, 8);
    play(&mut app);
    assert_eq!(controlled(&app), None);
    // The new connection numbers its messages from the start again.
    let new = spawn_companion(&mut app, 901, 2, 1);
    assert_eq!(controlled(&app), Some((901, new)));
    assert_eq!(
        app.world().resource::<EntityRegistry>().get_entity(900),
        None
    );
}
