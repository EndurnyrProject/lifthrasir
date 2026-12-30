use crate::core::state::GameState;
use crate::domain::character::events::MapLoadingStarted;
use crate::domain::character::map_loading::MapLoadingTimer;
use crate::domain::entities::markers::LocalPlayer;
use crate::domain::entities::registry::EntityRegistry;
use crate::domain::system_sets::ZoneMoveSystems;
use crate::domain::world::MapScoped;
use crate::domain::world::spawn_context::MapSpawnContext;
use crate::domain::world::warp::Warping;
use crate::presentation::world::SelectedMapScene;
use bevy::prelude::*;
use bevy_auto_plugin::prelude::*;
use net_contract::commands::{ConnectZone, LeaveZone, LocalPlayerReady};
use net_contract::events::{ZoneEntered, ZoneServerInfoReceived};
use net_contract::state::{UserSession, ZoneSession};

/// Connects to the zone the server names, for a selected character or a redirect.
///
/// [`MapSpawnContext`] exists only while a zone session is active, even one still loading
/// its map, so its presence marks a redirect. The local player then moves on as in a warp,
/// and the map being shown or loaded is given up. Nothing loads until the new zone answers
/// with [`ZoneEntered`].
#[auto_add_system(
    plugin = crate::domain::character::plugin::CharacterDomainAutoPlugin,
    schedule = Last,
    config(in_set = ZoneMoveSystems::Redirect)
)]
pub fn handle_zone_server_info(
    mut events: MessageReader<ZoneServerInfoReceived>,
    user_session: Option<Res<UserSession>>,
    active_zone: Option<Res<MapSpawnContext>>,
    mut commands: Commands,
    mut game_state: ResMut<NextState<GameState>>,
    mut connect_zone: MessageWriter<ConnectZone>,
) {
    for event in events.read() {
        let Some(session) = user_session.as_ref() else {
            error!("ZoneServerInfo received without a UserSession");
            continue;
        };

        let zone = &event.zone_server_info;
        info!("Connecting to zone server for map: {}", zone.map_name);
        connect_zone.write(ConnectZone {
            address: format!("{}:{}", zone.ip_string(), zone.port),
            account_id: session.tokens.account_id,
            login_id1: session.tokens.login_id1,
            login_id2: session.tokens.login_id2,
            sex: session.sex as u32,
            char_id: zone.char_id,
            zone_auth_token: zone.auth_token.clone(),
            map_name: zone.map_name.clone(),
        });
        if active_zone.is_some() {
            commands.insert_resource(Warping);
            commands.remove_resource::<SelectedMapScene>();
        }
        game_state.set(GameState::Connecting);
    }
}

/// Loads the map of the entered zone.
///
/// Each connection waits for the player anew, so one that survived a redirect is reported
/// ready here; otherwise it is reported when it spawns.
#[auto_add_system(
    plugin = crate::domain::character::plugin::CharacterDomainAutoPlugin,
    schedule = Last,
    config(in_set = ZoneMoveSystems::Entry)
)]
pub fn handle_zone_entered(
    mut events: MessageReader<ZoneEntered>,
    session: Res<ZoneSession>,
    players: Query<(), With<LocalPlayer>>,
    mut player_ready: MessageWriter<LocalPlayerReady>,
    mut commands: Commands,
    mut map_loading_events: MessageWriter<MapLoadingStarted>,
    mut game_state: ResMut<NextState<GameState>>,
) {
    for event in events.read() {
        info!(
            "Zone server accepted entry! Spawning at ({}, {}) facing {}",
            event.x, event.y, event.dir
        );

        commands.insert_resource(MapSpawnContext::new(
            session.map_name.clone(),
            event.x as u16,
            event.y as u16,
            session.char_id,
        ));
        map_loading_events.write(MapLoadingStarted {
            map_name: session.map_name.clone(),
        });
        if !players.is_empty() {
            player_ready.write(LocalPlayerReady);
        }
        game_state.set(GameState::Loading);
    }
}

type ZoneSessionEntities = Or<(With<LocalPlayer>, With<MapScoped>)>;

/// Clears all client-side zone state when leaving an active zone session.
#[auto_add_system(
    plugin = crate::domain::character::plugin::CharacterDomainAutoPlugin,
    schedule = OnEnter(GameState::Login)
)]
#[auto_add_system(
    plugin = crate::domain::character::plugin::CharacterDomainAutoPlugin,
    schedule = OnEnter(GameState::CharacterSelection),
    config(run_if = resource_exists::<MapSpawnContext>)
)]
pub fn teardown_zone_session(
    mut commands: Commands,
    mut leave_zone: MessageWriter<LeaveZone>,
    mut registry: ResMut<EntityRegistry>,
    world_entities: Query<Entity, ZoneSessionEntities>,
) {
    leave_zone.write(LeaveZone);
    commands.remove_resource::<MapSpawnContext>();
    commands.remove_resource::<MapLoadingTimer>();
    commands.remove_resource::<Warping>();

    for entity in world_entities.iter() {
        commands.entity(entity).despawn();
    }
    registry.clear();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn teardown_on_login_clears_session_and_world_entities() {
        let mut app = App::new();
        app.add_plugins(bevy::state::app::StatesPlugin);
        app.init_state::<GameState>();
        app.add_message::<LeaveZone>();
        app.init_resource::<EntityRegistry>();
        app.insert_resource(MapSpawnContext::new("prontera".into(), 100, 100, 42));
        app.insert_resource(MapLoadingTimer::new("prontera".into()));
        app.add_systems(OnEnter(GameState::Login), teardown_zone_session);

        let player = app.world_mut().spawn(LocalPlayer).id();
        let terrain = app.world_mut().spawn(MapScoped).id();
        app.world_mut()
            .resource_mut::<EntityRegistry>()
            .set_local_player(player, 42);

        app.world_mut()
            .resource_mut::<NextState<GameState>>()
            .set(GameState::Login);
        app.update();

        assert!(app.world().get_resource::<MapSpawnContext>().is_none());
        assert!(app.world().get_resource::<MapLoadingTimer>().is_none());
        assert!(app.world().get_entity(player).is_err());
        assert!(app.world().get_entity(terrain).is_err());
        assert_eq!(
            app.world_mut()
                .resource_mut::<Messages<LeaveZone>>()
                .drain()
                .count(),
            1
        );
        assert!(
            app.world()
                .resource::<EntityRegistry>()
                .local_player_entity()
                .is_none()
        );
    }

    #[test]
    fn teardown_on_character_selection_cleans_active_zone_session() {
        let mut app = App::new();
        app.add_plugins(bevy::state::app::StatesPlugin);
        app.init_state::<GameState>();
        app.add_message::<LeaveZone>();
        app.init_resource::<EntityRegistry>();
        app.insert_resource(MapSpawnContext::new("prontera".into(), 100, 100, 42));
        app.add_systems(
            OnEnter(GameState::CharacterSelection),
            teardown_zone_session.run_if(resource_exists::<MapSpawnContext>),
        );

        app.world_mut()
            .resource_mut::<NextState<GameState>>()
            .set(GameState::CharacterSelection);
        app.update();

        assert!(app.world().get_resource::<MapSpawnContext>().is_none());
        assert_eq!(
            app.world_mut()
                .resource_mut::<Messages<LeaveZone>>()
                .drain()
                .count(),
            1
        );
    }

    #[test]
    fn character_selection_without_zone_session_does_not_send_leave() {
        let mut app = App::new();
        app.add_plugins(bevy::state::app::StatesPlugin);
        app.init_state::<GameState>();
        app.add_message::<LeaveZone>();
        app.init_resource::<EntityRegistry>();
        app.add_systems(
            OnEnter(GameState::CharacterSelection),
            teardown_zone_session.run_if(resource_exists::<MapSpawnContext>),
        );

        app.world_mut()
            .resource_mut::<NextState<GameState>>()
            .set(GameState::CharacterSelection);
        app.update();

        assert_eq!(
            app.world_mut()
                .resource_mut::<Messages<LeaveZone>>()
                .drain()
                .count(),
            0
        );
    }
}
