use crate::core::GameState;
use crate::domain::character::map_loading::MapLoadingTimer;
use crate::domain::entities::markers::LocalPlayer;
use crate::domain::entities::movement::events::{MovementStopped, StopReason};
use crate::domain::entities::spawning::systems::show_posture;
use crate::domain::system_sets::ZoneMoveSystems;
use crate::domain::world::spawn_context::MapSpawnContext;
use crate::presentation::world::SelectedMapScene;
use bevy::ecs::query::QuerySingleError;
use bevy::prelude::*;
use bevy_auto_plugin::prelude::*;
use lifthrasir_runtime::rendering::coordinates::spawn_coords_to_world_position;
use net_contract::events::MapChangeRequested;

/// Transient marker: present iff the current load follows a warp or a zone redirect, not
/// a first entry. Inserted by `handle_map_change` and `handle_zone_server_info`; consumed
/// and removed by `reposition_local_player` on `OnEnter(InGame)`.
#[derive(Resource)]
pub struct Warping;

/// Consume `MapChangeRequested` (server warp) and kick the existing entry cycle.
///
/// Repoints `MapSpawnContext` at the new map/cell (keeping `character_id`), flags
/// the cycle as a warp, and flips to `Loading`. The zone handshake re-arm (resetting
/// the adapter phase to `Entering` so the map-load handshake replays) is owned by
/// the adapter's `reset_handshake_on_warp`, which reads the same event.
/// Runs for the whole zone session (`MapSpawnContext` exists), so a warp received while a
/// map is loading replaces that load, with a load timeout of its own.
#[auto_add_system(
    plugin = crate::domain::world::WorldDomainPlugin,
    schedule = Last,
    config(in_set = ZoneMoveSystems::Warp, run_if = resource_exists::<MapSpawnContext>)
)]
pub fn handle_map_change(
    mut events: MessageReader<MapChangeRequested>,
    mut ctx: ResMut<MapSpawnContext>,
    mut timer: Option<ResMut<MapLoadingTimer>>,
    mut next_state: ResMut<NextState<GameState>>,
    mut commands: Commands,
) {
    for m in events.read() {
        ctx.map_name = m.map_name.clone();
        ctx.spawn_x = m.x as u16;
        ctx.spawn_y = m.y as u16;
        if let Some(timer) = timer.as_mut() {
            **timer = MapLoadingTimer::new(m.map_name.clone());
        }
        commands.insert_resource(Warping);
        commands.remove_resource::<SelectedMapScene>();
        next_state.set(GameState::Loading);
    }
}

/// Reposition the persisted local player after a warp or a zone redirect.
///
/// On a warp the `LocalPlayer` entity (and its sprite hierarchy + `CharacterStatus`)
/// survives map teardown, so the full first-entry spawn is skipped. This only moves
/// the existing player to the destination cell, then clears the `Warping` flag. It is
/// a no-op on first entry: no `Warping` present, or no player yet when the move replaced
/// the first load, which then spawns it on the cell. `spawn_coords_to_world_position`
/// ignores the map-dim args, so `0, 0` is correct.
///
/// Warps fire OnTouch, so the player is usually mid-walk when warped. The surviving
/// `LocalPlayer` keeps its `MovementTarget`/`WalkablePath` aimed at the *source* map's
/// destination cell; left in place, `interpolate_movement_system` would yank the player
/// off the warp cell toward that stale target on the new map. We trigger `MovementStopped`
/// to reuse the standard stop cleanup (drops the target/path, resets to Idle) — a no-op
/// when the player wasn't moving.
///
/// A seated player stands up here: the server announces its posture on the new map only
/// when it still sits, so a sit that ended during the load would otherwise stay shown.
#[auto_add_system(
    plugin = crate::domain::world::WorldDomainPlugin,
    schedule = OnEnter(GameState::InGame)
)]
pub fn reposition_local_player(
    mut commands: Commands,
    warping: Option<Res<Warping>>,
    ctx: Res<MapSpawnContext>,
    mut players: Query<(Entity, &mut Transform), With<LocalPlayer>>,
) {
    if warping.is_none() {
        return;
    }

    match players.single_mut() {
        Ok((entity, mut transform)) => {
            transform.translation = spawn_coords_to_world_position(ctx.spawn_x, ctx.spawn_y);
            commands.trigger(MovementStopped {
                entity,
                x: ctx.spawn_x,
                y: ctx.spawn_y,
                reason: StopReason::ClientInterrupted,
            });
            commands.entity(entity).queue(show_posture(false));
        }
        Err(QuerySingleError::NoEntities(_)) => {}
        Err(error) => warn!("reposition_local_player: {error}"),
    }

    commands.remove_resource::<Warping>();
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::entities::character::states::AnimationState;
    use bevy::state::app::StatesPlugin;
    use moonshine_behavior::prelude::*;

    #[test]
    fn warp_repoints_context_and_queues_loading() {
        let mut app = App::new();
        app.add_plugins(StatesPlugin);
        app.init_state::<GameState>();
        app.insert_resource(MapSpawnContext::new("prontera".into(), 100, 200, 42));
        app.add_message::<MapChangeRequested>();
        app.add_systems(Update, handle_map_change);

        app.world_mut()
            .resource_mut::<NextState<GameState>>()
            .set(GameState::InGame);
        app.update();

        app.world_mut().write_message(MapChangeRequested {
            map_name: "geffen".into(),
            x: 50,
            y: 60,
        });
        app.update();

        let ctx = app.world().resource::<MapSpawnContext>();
        assert_eq!(ctx.map_name, "geffen");
        assert_eq!(ctx.spawn_x, 50);
        assert_eq!(ctx.spawn_y, 60);
        assert_eq!(ctx.character_id, 42);

        assert!(app.world().get_resource::<Warping>().is_some());

        assert!(matches!(
            app.world().resource::<NextState<GameState>>(),
            NextState::Pending(GameState::Loading)
        ));
    }

    #[test]
    fn reposition_moves_player_to_new_cell_and_clears_warping() {
        let mut app = App::new();
        app.add_plugins(StatesPlugin);
        app.init_state::<GameState>();
        app.insert_resource(MapSpawnContext::new("geffen".into(), 50, 60, 42));
        app.insert_resource(Warping);
        app.add_systems(OnEnter(GameState::InGame), reposition_local_player);

        let player = app
            .world_mut()
            .spawn((LocalPlayer, Transform::from_xyz(1.0, 2.0, 3.0)))
            .id();

        app.world_mut()
            .resource_mut::<NextState<GameState>>()
            .set(GameState::InGame);
        app.update();

        let expected = spawn_coords_to_world_position(50, 60);
        assert_eq!(
            app.world().get::<Transform>(player).unwrap().translation,
            expected
        );
        assert!(app.world().get_resource::<Warping>().is_none());
    }

    #[test]
    fn reposition_emits_movement_stopped_for_warped_player() {
        #[derive(Resource, Default)]
        struct StoppedFor(Option<Entity>);

        let mut app = App::new();
        app.add_plugins(StatesPlugin);
        app.init_state::<GameState>();
        app.insert_resource(MapSpawnContext::new("geffen".into(), 50, 60, 42));
        app.insert_resource(Warping);
        app.init_resource::<StoppedFor>();
        app.add_observer(
            |trigger: On<MovementStopped>, mut stopped: ResMut<StoppedFor>| {
                stopped.0 = Some(trigger.event().entity);
            },
        );
        app.add_systems(OnEnter(GameState::InGame), reposition_local_player);

        let player = app
            .world_mut()
            .spawn((LocalPlayer, Transform::from_xyz(1.0, 2.0, 3.0)))
            .id();

        app.world_mut()
            .resource_mut::<NextState<GameState>>()
            .set(GameState::InGame);
        app.update();

        assert_eq!(app.world().resource::<StoppedFor>().0, Some(player));
    }

    #[test]
    fn a_player_seated_before_the_move_enters_the_new_map_standing() {
        let mut app = App::new();
        app.add_plugins((StatesPlugin, BehaviorPlugin::<AnimationState>::default()));
        app.init_state::<GameState>();
        app.insert_resource(MapSpawnContext::new("geffen".into(), 50, 60, 42));
        app.insert_resource(Warping);
        app.add_systems(OnEnter(GameState::InGame), reposition_local_player);
        app.add_systems(Update, transition::<AnimationState>);

        let player = app
            .world_mut()
            .spawn((
                LocalPlayer,
                Transform::default(),
                AnimationState::Idle,
                Transition::Next(AnimationState::Sitting),
            ))
            .id();
        app.update();
        let state = |app: &App| *app.world().get::<AnimationState>(player).unwrap();
        assert_eq!(state(&app), AnimationState::Sitting);

        app.world_mut()
            .resource_mut::<NextState<GameState>>()
            .set(GameState::InGame);
        app.update();

        assert_eq!(state(&app), AnimationState::Idle);
    }

    #[test]
    fn reposition_is_noop_without_warping() {
        let mut app = App::new();
        app.add_plugins(StatesPlugin);
        app.init_state::<GameState>();
        app.insert_resource(MapSpawnContext::new("geffen".into(), 50, 60, 42));
        app.add_systems(OnEnter(GameState::InGame), reposition_local_player);

        let origin = Transform::from_xyz(1.0, 2.0, 3.0);
        let player = app.world_mut().spawn((LocalPlayer, origin)).id();

        app.world_mut()
            .resource_mut::<NextState<GameState>>()
            .set(GameState::InGame);
        app.update();

        assert_eq!(
            app.world().get::<Transform>(player).unwrap().translation,
            origin.translation
        );
    }
}
