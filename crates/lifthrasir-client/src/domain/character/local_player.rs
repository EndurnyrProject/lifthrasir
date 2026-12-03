use crate::core::state::GameState;
use crate::domain::entities::character::components::{
    CharacterData, CharacterMeta, status::CharacterStatus,
};
use crate::domain::entities::character::{
    SpawnCharacterSpriteEvent, add_gameplay_components_to_entity,
};
use crate::domain::entities::components::{EntityName, NetworkEntity};
use crate::domain::entities::markers::LocalPlayer;
use crate::domain::entities::registry::EntityRegistry;
use crate::domain::entities::types::ObjectType;
use crate::domain::settings::Keybinds;
use crate::domain::world::spawn_context::MapSpawnContext;
use bevy::prelude::*;
use bevy_auto_plugin::prelude::*;
use bevy_kira_audio::prelude::{SpatialAudioEmitter, SpatialAudioReceiver};
use lifthrasir_runtime::rendering::coordinates::spawn_coords_to_world_position;
use net_contract::state::UserSession;

/// A status the server has not filled in yet. Levels and the weight limit start at
/// zero, which the level-up banner and the zeny/weight toasts read as "still
/// loading", so the values a hero logs in with are not announced as gains.
fn unfilled_status() -> CharacterStatus {
    CharacterStatus {
        base_level: 0,
        job_level: 0,
        max_weight: 0,
        ..default()
    }
}

/// Completes the selected character entity when the first map has loaded.
#[allow(clippy::too_many_arguments)]
#[auto_add_system(
    plugin = crate::domain::character::plugin::CharacterDomainAutoPlugin,
    schedule = OnEnter(GameState::InGame)
)]
pub fn spawn_character_sprite_on_game_start(
    mut commands: Commands,
    mut spawn_events: MessageWriter<SpawnCharacterSpriteEvent>,
    spawn_context: Res<MapSpawnContext>,
    mut entity_registry: ResMut<EntityRegistry>,
    user_session: Res<UserSession>,
    characters: Query<(Entity, &CharacterMeta, &CharacterData)>,
    existing_player: Query<(), With<LocalPlayer>>,
    keybinds: Res<Keybinds>,
) {
    // Warps preserve the local player; the warp path only needs repositioning.
    if !existing_player.is_empty() {
        return;
    }

    let Some((character_entity, _, character)) = characters
        .iter()
        .find(|(_, meta, _)| meta.char_id == spawn_context.character_id)
    else {
        error!(
            "Character entity not found for char_id: {}",
            spawn_context.character_id
        );
        return;
    };

    add_gameplay_components_to_entity(&mut commands.entity(character_entity));

    let account_id = user_session.tokens.account_id;
    let char_id = spawn_context.character_id;
    commands.entity(character_entity).insert((
        NetworkEntity::new(account_id, char_id, ObjectType::Pc),
        LocalPlayer,
        unfilled_status(),
        EntityName::new(character.name.clone()),
        SpatialAudioReceiver,
        lifthrasir_runtime::audio::ContentAudioListener,
        SpatialAudioEmitter::default(),
        keybinds.to_input_map(),
    ));
    entity_registry.set_local_player(character_entity, char_id);

    let world_position =
        spawn_coords_to_world_position(spawn_context.spawn_x, spawn_context.spawn_y);

    commands.entity(character_entity).insert((
        Transform::from_translation(world_position),
        GlobalTransform::default(),
        Visibility::default(),
        InheritedVisibility::default(),
        ViewVisibility::default(),
    ));
    spawn_events.write(SpawnCharacterSpriteEvent {
        character_entity,
        spawn_position: world_position,
    });

    info!(
        "Spawned local player {:?} (char_id: {}, account_id: {}) '{}'",
        character_entity, char_id, account_id, character.name
    );
}
