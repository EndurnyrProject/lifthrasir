use bevy::prelude::*;
use bevy_auto_plugin::prelude::*;
use bevy_kira_audio::prelude::SpatialAudioEmitter;
use moonshine_behavior::prelude::Transition;
use net_contract::events::{UnitEntered, UnitHpChanged, UnitLeft};
use {
    crate::{
        core::state::GameState,
        domain::{
            entities::{
                character::{
                    components::{
                        core::{CharacterAppearance, CharacterData, CharacterStats, Grounded},
                        equipment::EquipmentSet,
                    },
                    states::{AnimationState, StatusEffects},
                },
                components::{
                    EntityName, GuildIdentity, NetworkEntity, PendingDespawn,
                    SpawnGuildIdentityKnown, UnitHealth,
                },
                markers::*,
                model_rendering::GuildFlag,
                movement::components::{MovementSpeed, MovementState},
                registry::EntityRegistry,
                spawning::events::{DespawnEntity, EntityVanishRequested, PendingSpawnBuffer},
            },
            system_sets::EntityLifecycleSystems,
            world::map_scoped::MapScoped,
        },
    },
    lifthrasir_assets::{
        Gender,
        animation::processing::PendingAnimations,
        catalogs::job::registry::{JobSpriteRegistry, WARP_JOB_ID},
    },
    lifthrasir_runtime::{
        actors::{
            ActorEmblem, Gr2Actor,
            sprites::{
                components::{
                    EntitySpriteData, EntitySpriteInfo, HomunculusSprite, PendingRenderLayers,
                    RenderLayer,
                },
                events::RequestSpriteSpawn,
                legacy::{CharacterDirection, CharacterSprite, Direction},
            },
        },
        rendering::{coordinates::spawn_coords_to_world_position, layers::LAYER_BODY},
    },
};

/// Legacy-shaped view of a `UnitEntered`, so the spawn body keeps its original
/// field names/types after the move/stand/new-entry collapse onto one event.
struct SpawnFields {
    aid: u32,
    gid: u32,
    object_type: crate::domain::entities::types::ObjectType,
    name: String,
    display_size: u32,
    position: (u16, u16),
    direction: u8,
    /// Server movement speed in ms per cell (lower = faster). Drives walk-animation cadence.
    speed: u16,
    job: u16,
    head: u16,
    gender: u8,
    head_palette: u16,
    body_palette: u16,
    weapon: u32,
    shield: u32,
    head_bottom: u16,
    head_mid: u16,
    head_top: u16,
    robe: u16,
    hp: u32,
    max_hp: u32,
    level: u16,
    guild_id: u32,
    guild_name: String,
    emblem_id: u32,
    riding: bool,
    is_boss: bool,
    aggressive: bool,
    sitting: bool,
}

impl From<&UnitEntered> for SpawnFields {
    fn from(e: &UnitEntered) -> Self {
        // remote movement is driven by snapshot interpolation, so the spawn path
        // never sets up a walking entity; `UnitEntered`'s move fields are ignored here.
        SpawnFields {
            aid: e.aid,
            gid: e.gid,
            object_type: crate::domain::entities::types::ObjectType::from(e.object_type as u8),
            name: e.name.clone(),
            display_size: e.display_size,
            position: (e.x as u16, e.y as u16),
            direction: e.dir as u8,
            speed: e.speed as u16,
            job: e.job as u16,
            head: e.head as u16,
            gender: e.sex as u8,
            head_palette: e.head_palette as u16,
            body_palette: e.body_palette as u16,
            weapon: e.weapon,
            shield: e.shield,
            head_bottom: e.accessory as u16,
            head_mid: e.accessory2 as u16,
            head_top: e.accessory3 as u16,
            robe: e.robe as u16,
            hp: e.hp,
            max_hp: e.max_hp,
            level: e.clevel as u16,
            guild_id: e.guild_id,
            guild_name: e.guild_name.clone(),
            emblem_id: e.emblem_id,
            riding: e.effect_state & crate::domain::entities::character::systems::OPTION_RIDING
                != 0,
            is_boss: e.is_boss,
            aggressive: e.aggressive,
            sitting: e.sitting,
        }
    }
}

/// Job ids of the sixteen native Homunculus appearances under `sprite/homun/`.
const HOMUNCULUS_JOB_IDS: std::ops::RangeInclusive<u32> = 6001..=6016;

type HomunculusVisuals<'w, 's> =
    Query<'w, 's, (Option<&'static EntitySpriteInfo>, Option<&'static Children>), With<Homunculus>>;

fn unit_display_scale(size: u32) -> Vec3 {
    match size {
        1 => Vec3::splat(0.5),
        2 => Vec3::splat(2.0),
        _ => Vec3::ONE,
    }
}

/// Spawn network entities from UnitEntered events
#[auto_add_system(
    plugin = crate::domain::entities::spawning::plugin::EntitySpawningDomainPlugin,
    schedule = Update,
    config(
        in_set = EntityLifecycleSystems::Spawning,
        run_if = in_state(GameState::InGame)
    )
)]
#[allow(clippy::too_many_arguments)]
pub fn spawn_network_entity_system(
    mut commands: Commands,
    mut spawn_events: MessageReader<UnitEntered>,
    mut entity_registry: ResMut<EntityRegistry>,
    job_registry: Option<Res<JobSpriteRegistry>>,
    mut unit_transforms: Query<&mut Transform, With<NetworkEntity>>,
    homunculus_visuals: HomunculusVisuals,
    body_layers: Query<(), With<RenderLayer>>,
    mut pending_animations: ResMut<PendingAnimations>,
) {
    let units: Vec<&UnitEntered> = spawn_events.read().collect();
    let final_homunculus = final_homunculus_entries(&units);
    for (index, unit) in units.into_iter().enumerate() {
        if final_homunculus
            .get(&unit.gid)
            .is_some_and(|last| *last != index && is_homunculus(unit))
        {
            continue;
        }
        let event = SpawnFields::from(unit);
        let is_warp = event.object_type == crate::domain::entities::types::ObjectType::Npc
            && u32::from(event.job) == WARP_JOB_ID;
        let resource_name = job_registry
            .as_ref()
            .filter(|_| {
                !is_warp && event.object_type != crate::domain::entities::types::ObjectType::Pc
            })
            .and_then(|registry| registry.get_sprite_name(event.job as u32));
        let model = resource_name
            .filter(|name| {
                name.rsplit_once('.')
                    .is_some_and(|(_, extension)| extension.eq_ignore_ascii_case("gr2"))
            })
            .map(|name| {
                lifthrasir_data::gr2::model_asset_path(name)
                    .unwrap_or_else(|| panic!("invalid GR2 actor resource name '{name}'"))
            });
        let homunculus_sprite = resource_name
            .filter(|_| model.is_none() && HOMUNCULUS_JOB_IDS.contains(&u32::from(event.job)));

        // Check if entity already exists (e.g., spawned from character selection or re-entering view)
        if let Some(existing_entity) = entity_registry.get_entity(event.gid) {
            // Re-entering view: de-queue any pending despawn. Remote movement is now driven
            // by snapshot interpolation, so we no longer forward a per-step destination here.
            if let Ok(mut transform) = unit_transforms.get_mut(existing_entity) {
                transform.scale = unit_display_scale(event.display_size);
            }
            if let Ok((rendered, children)) = homunculus_visuals.get(existing_entity) {
                refresh_homunculus(
                    &mut commands,
                    existing_entity,
                    &event,
                    homunculus_sprite,
                    rendered,
                    children,
                    &body_layers,
                    &mut pending_animations,
                );
            }
            let mut entity = commands.entity(existing_entity);
            entity.remove::<PendingDespawn>();
            entity.queue(show_posture(event.sitting));
            if event.object_type == crate::domain::entities::types::ObjectType::Mob {
                entity.insert(UnitHealth {
                    hp: event.hp,
                    max_hp: event.max_hp,
                });
            }
            if event.object_type == crate::domain::entities::types::ObjectType::Pet {
                entity.insert((pet(&event), EntityName::new(event.name.clone())));
            }
            if event.object_type == crate::domain::entities::types::ObjectType::Pc {
                entity.insert(SpawnGuildIdentityKnown);
                if event.guild_id != 0 {
                    entity.insert(GuildIdentity {
                        guild_id: event.guild_id,
                        guild_name: event.guild_name,
                        emblem_id: event.emblem_id,
                    });
                } else {
                    entity.remove::<GuildIdentity>();
                }
            } else {
                entity.remove::<(GuildIdentity, SpawnGuildIdentityKnown)>();
                if let Some(model) = model {
                    insert_model_actor(&mut entity, model, &event);
                }
            }
            continue;
        }

        let char_data = CharacterData {
            name: event.name.clone(),
            job_id: event.job,
            level: event.level as u32,
            experience: 0,
            stats: CharacterStats {
                str: 1,
                agi: 1,
                vit: 1,
                int: 1,
                dex: 1,
                luk: 1,
                max_hp: event.max_hp,
                current_hp: event.hp,
                max_sp: 0,
                current_sp: 0,
            },
            slot: 0,
        };

        let appearance = CharacterAppearance {
            gender: Gender::from(event.gender),
            hair_style: event.head,
            hair_color: event.head_palette,
            clothes_color: event.body_palette,
        };

        let equipment = EquipmentSet {
            head_top: if event.head_top > 0 {
                Some(create_equipment_item(event.head_top as u32))
            } else {
                None
            },
            head_mid: if event.head_mid > 0 {
                Some(create_equipment_item(event.head_mid as u32))
            } else {
                None
            },
            head_bottom: if event.head_bottom > 0 {
                Some(create_equipment_item(event.head_bottom as u32))
            } else {
                None
            },
            weapon: if event.weapon > 0 {
                Some(create_equipment_item(event.weapon))
            } else {
                None
            },
            shield: if event.shield > 0 {
                Some(create_equipment_item(event.shield))
            } else {
                None
            },
            armor: None,
            garment: if event.robe > 0 {
                Some(create_equipment_item(event.robe as u32))
            } else {
                None
            },
            shoes: None,
            accessories: [None, None],
        };

        let world_pos = spawn_coords_to_world_position(event.position.0, event.position.1);

        let mut entity_cmd = commands.spawn((
            NetworkEntity::new(event.aid, event.gid, event.object_type),
            Transform::from_translation(world_pos)
                .with_scale(unit_display_scale(event.display_size)),
            GlobalTransform::default(),
            Visibility::default(),
            InheritedVisibility::default(),
            ViewVisibility::default(),
            Name::new(format!(
                "{} ({:?}:{})",
                event.name, event.object_type, event.aid
            )),
            CharacterDirection {
                facing: Direction::from_ro_u8(event.direction),
            },
            MapScoped,
        ));

        // Add character-specific components only for PCs
        match event.object_type {
            crate::domain::entities::types::ObjectType::Pc => {
                entity_cmd.insert((char_data, appearance, equipment, CharacterSprite::default()));
            }
            crate::domain::entities::types::ObjectType::Mob
            | crate::domain::entities::types::ObjectType::Npc
            | crate::domain::entities::types::ObjectType::Pet
            | crate::domain::entities::types::ObjectType::Homunculus
            | crate::domain::entities::types::ObjectType::Mercenary
            | crate::domain::entities::types::ObjectType::Elemental => {
                // Simple entities don't need character-specific components
                // They will get EntitySpriteInfo added via sprite spawn event
            }
            crate::domain::entities::types::ObjectType::SkillUnit => {
                unreachable!("SkillUnit is client-spawned only, never parsed from UnitEntered")
            }
        }

        match event.object_type {
            crate::domain::entities::types::ObjectType::Pc => {
                entity_cmd.insert((
                    RemotePlayer,
                    SpatialAudioEmitter::default(),
                    SpawnGuildIdentityKnown,
                ));
                if event.guild_id != 0 {
                    entity_cmd.insert(GuildIdentity {
                        guild_id: event.guild_id,
                        guild_name: event.guild_name.clone(),
                        emblem_id: event.emblem_id,
                    });
                }
                debug!("Spawned remote player: {} (AID: {})", event.name, event.aid);
            }
            crate::domain::entities::types::ObjectType::Npc => {
                entity_cmd.insert(Npc);
                debug!("Spawned NPC: {} (AID: {})", event.name, event.aid);
            }
            crate::domain::entities::types::ObjectType::Mob => {
                entity_cmd.insert((
                    Mob,
                    SpatialAudioEmitter::default(),
                    UnitHealth {
                        hp: event.hp,
                        max_hp: event.max_hp,
                    },
                ));
                if event.is_boss {
                    entity_cmd.insert(Boss);
                }
                if event.aggressive {
                    entity_cmd.insert(Aggressive);
                }
                debug!("Spawned mob: {} (AID: {})", event.name, event.aid);
            }
            crate::domain::entities::types::ObjectType::Homunculus => {
                entity_cmd.insert((Homunculus, SpatialAudioEmitter::default()));
                debug!("Spawned homunculus: {} (AID: {})", event.name, event.aid);
            }
            crate::domain::entities::types::ObjectType::Pet => {
                entity_cmd.insert((pet(&event), SpatialAudioEmitter::default()));
                debug!("Spawned pet: {} (AID: {})", event.name, event.aid);
            }
            crate::domain::entities::types::ObjectType::Mercenary => {
                entity_cmd.insert(Mercenary);
                debug!("Spawned mercenary: {} (AID: {})", event.name, event.aid);
            }
            crate::domain::entities::types::ObjectType::Elemental => {
                entity_cmd.insert(Elemental);
                debug!("Spawned elemental: {} (AID: {})", event.name, event.aid);
            }
            crate::domain::entities::types::ObjectType::SkillUnit => {
                unreachable!("SkillUnit is client-spawned only, never parsed from UnitEntered")
            }
        }

        // The spawn already names the unit, so its plate needs no name request;
        // hovering still asks for the party and guild position.
        if !event.name.is_empty() {
            entity_cmd.insert(EntityName::new(event.name.clone()));
        }

        entity_cmd
            .insert((AnimationState::Idle, StatusEffects::default()))
            .queue(show_posture(event.sitting));

        // Remote entities are placed at rest; their position is driven by snapshot
        // interpolation via `interpolate_remote_entities_system`.
        entity_cmd.insert((
            MovementState::Idle,
            MovementSpeed::from_server_speed(event.speed),
            Grounded,
        ));

        debug!(
            "Entity {} spawned at rest at ({}, {}), sitting: {}",
            event.name, event.position.0, event.position.1, event.sitting
        );

        let entity_id = entity_cmd.id();

        entity_registry.register_entity(event.gid, entity_id);

        if is_warp {
            entity_cmd.insert(WarpZone);
            continue;
        }

        if let Some(model) = model {
            insert_model_actor(&mut commands.entity(entity_id), model, &event);
            continue;
        }

        // Route sprite spawning based on entity type
        match event.object_type {
            crate::domain::entities::types::ObjectType::Pc => {
                let sprite_data = EntitySpriteData::Character {
                    job_id: event.job,
                    gender: Gender::from(event.gender),
                    head: event.head,
                    hair_color: event.head_palette,
                    riding: event.riding,
                };

                let sprite_info = EntitySpriteInfo { sprite_data };
                debug!(
                    "Triggering RequestSpriteSpawn for PC entity {:?} (job={}, head={}) at position ({:.2}, {:.2}, {:.2})",
                    entity_id, event.job, event.head, world_pos.x, world_pos.y, world_pos.z
                );
                commands.trigger(RequestSpriteSpawn {
                    entity: entity_id,
                    position: world_pos,
                    sprite_info,
                });
            }
            crate::domain::entities::types::ObjectType::Homunculus => {
                let Some(sprite_name) = homunculus_sprite else {
                    warn!(
                        "Homunculus {} (GID {}) has unknown appearance job {}; leaving it unrendered",
                        event.name, event.gid, event.job
                    );
                    continue;
                };
                commands.trigger(RequestSpriteSpawn {
                    entity: entity_id,
                    position: world_pos,
                    sprite_info: EntitySpriteInfo {
                        sprite_data: EntitySpriteData::Homunculus {
                            sprite_name: sprite_name.to_string(),
                        },
                    },
                });
            }
            // `domain::pet` draws pets from their `Pet` component.
            crate::domain::entities::types::ObjectType::Pet => {}
            crate::domain::entities::types::ObjectType::Mob
            | crate::domain::entities::types::ObjectType::Npc
            | crate::domain::entities::types::ObjectType::Mercenary
            | crate::domain::entities::types::ObjectType::Elemental => {
                let sprite_name = if job_registry.is_some() {
                    resource_name.unwrap_or("초보자").to_string()
                } else {
                    warn!("JobSpriteRegistry not loaded yet, using fallback");
                    "초보자".to_string()
                };

                let sprite_data = match event.object_type {
                    crate::domain::entities::types::ObjectType::Mob
                    | crate::domain::entities::types::ObjectType::Mercenary
                    | crate::domain::entities::types::ObjectType::Elemental => {
                        EntitySpriteData::Mob { sprite_name }
                    }
                    crate::domain::entities::types::ObjectType::Npc => {
                        EntitySpriteData::Npc { sprite_name }
                    }
                    _ => unreachable!(),
                };

                let sprite_info = EntitySpriteInfo { sprite_data };
                debug!(
                    "Triggering RequestSpriteSpawn for {:?} entity {:?} (job={}) at position ({:.2}, {:.2}, {:.2})",
                    event.object_type, entity_id, event.job, world_pos.x, world_pos.y, world_pos.z
                );
                commands.trigger(RequestSpriteSpawn {
                    entity: entity_id,
                    position: world_pos,
                    sprite_info,
                });
            }
            crate::domain::entities::types::ObjectType::SkillUnit => {
                unreachable!("SkillUnit is client-spawned only, never parsed from UnitEntered")
            }
        }

        debug!(
            "Spawned entity: {} ({:?}) at ({}, {}) - Entity ID: {:?}",
            event.name, event.object_type, event.position.0, event.position.1, entity_id
        );
    }
}

/// Shows the posture a unit has as it enters view or a map. It goes through a transition
/// so that `Idle` stays the unit's initial state, the one a revival resumes, and it runs as
/// a command so that a repeated spawn in one batch finds the unit the first one made. Not
/// sitting only stands up a seated unit and leaves any other animation running.
pub(crate) fn show_posture(sitting: bool) -> impl EntityCommand {
    move |mut unit: EntityWorldMut| {
        let shown = match unit.get::<Transition<AnimationState>>() {
            Some(Transition::Next(next)) => Some(next),
            _ => unit.get::<AnimationState>(),
        };
        if (shown == Some(&AnimationState::Sitting)) == sitting {
            return;
        }
        unit.insert(Transition::Next(if sitting {
            AnimationState::Sitting
        } else {
            AnimationState::Idle
        }));
    }
}

fn pet(event: &SpawnFields) -> Pet {
    Pet {
        class_id: event.job.into(),
        accessory_view: event.head_bottom.into(),
    }
}

fn is_homunculus(unit: &UnitEntered) -> bool {
    crate::domain::entities::types::ObjectType::from(unit.object_type as u8)
        == crate::domain::entities::types::ObjectType::Homunculus
}

/// Index of the last Homunculus entry per gid in one batch. Earlier entries are
/// superseded: their root or refresh commands are not applied yet, so processing
/// them would drop the newer appearance or queue several bodies.
fn final_homunculus_entries(units: &[&UnitEntered]) -> std::collections::HashMap<u32, usize> {
    units
        .iter()
        .enumerate()
        .filter(|(_, unit)| is_homunculus(unit))
        .map(|(index, unit)| (unit.gid, index))
        .collect()
}

/// Re-entering view with the same gid refreshes the Homunculus name and, only
/// when its appearance changed, swaps the body for the new native sprite. An
/// unknown appearance drops the old body and leaves the root unrendered.
#[allow(clippy::too_many_arguments)]
fn refresh_homunculus(
    commands: &mut Commands,
    root: Entity,
    event: &SpawnFields,
    sprite_name: Option<&str>,
    rendered: Option<&EntitySpriteInfo>,
    children: Option<&Children>,
    body_layers: &Query<(), With<RenderLayer>>,
    pending_animations: &mut PendingAnimations,
) {
    if !event.name.is_empty() {
        commands.entity(root).insert((
            Name::new(format!(
                "{} ({:?}:{})",
                event.name, event.object_type, event.aid
            )),
            EntityName::new(event.name.clone()),
        ));
    }

    let current = rendered.and_then(|info| match &info.sprite_data {
        EntitySpriteData::Homunculus { sprite_name } => Some(sprite_name.as_str()),
        _ => None,
    });
    if current == sprite_name {
        return;
    }

    for child in children.into_iter().flatten() {
        if body_layers.contains(*child) {
            commands.entity(*child).despawn();
        }
    }
    pending_animations.discard_for(root, LAYER_BODY);
    commands
        .entity(root)
        .remove::<(EntitySpriteInfo, HomunculusSprite, PendingRenderLayers)>();

    let Some(sprite_name) = sprite_name else {
        warn!(
            "Homunculus GID {} changed to unknown appearance job {}; leaving it unrendered",
            event.gid, event.job
        );
        return;
    };
    commands.trigger(RequestSpriteSpawn {
        entity: root,
        position: spawn_coords_to_world_position(event.position.0, event.position.1),
        sprite_info: EntitySpriteInfo {
            sprite_data: EntitySpriteData::Homunculus {
                sprite_name: sprite_name.to_string(),
            },
        },
    });
}

/// Model actors retain the network root; only their visual and optional flag owner differ.
fn insert_model_actor(entity: &mut EntityCommands, model: String, event: &SpawnFields) {
    entity.insert((
        Gr2Actor { model },
        CharacterDirection {
            facing: Direction::from_ro_u8(event.direction),
        },
    ));
    if event.object_type == crate::domain::entities::types::ObjectType::Npc
        && u32::from(event.job) == lifthrasir_data::gr2::GUILD_FLAG_JOB_ID
    {
        entity.insert(GuildFlag {
            guild_id: event.guild_id,
            emblem_id: event.emblem_id,
        });
    } else {
        entity.remove::<(GuildFlag, ActorEmblem)>();
    }
}

/// Helper to create equipment item from ID
fn create_equipment_item(
    item_id: u32,
) -> crate::domain::entities::character::components::equipment::EquipmentItem {
    use crate::domain::entities::character::components::equipment::EquipmentItem;

    EquipmentItem {
        item_id,
        sprite_id: item_id as u16,
        refinement: 0,
        enchantments: vec![],
        options: vec![],
    }
}

/// Observer for entity despawn events
///
/// Handles DespawnEntity observer events and despawns the entity.
/// This observer is triggered when an entity needs to be removed from the game world.
#[auto_observer(plugin = crate::domain::entities::spawning::plugin::EntitySpawningDomainPlugin)]
pub fn on_despawn_entity(
    trigger: On<DespawnEntity>,
    mut commands: Commands,
    mut entity_registry: ResMut<EntityRegistry>,
) {
    let event = trigger.event();
    let entity = trigger.entity;

    commands.entity(entity).try_despawn();

    entity_registry.unregister_entity_by_aid(event.aid);

    debug!("Despawned entity {:?} with AID: {}", entity, event.aid);
}

/// Cleanup system: Remove entities from registry when they despawn
#[auto_add_system(
    plugin = crate::domain::entities::spawning::plugin::EntitySpawningDomainPlugin,
    schedule = Update,
    config(in_set = EntityLifecycleSystems::Despawning)
)]
pub fn cleanup_despawned_entities_system(
    mut entity_registry: ResMut<EntityRegistry>,
    mut removed: RemovedComponents<NetworkEntity>,
) {
    for entity in removed.read() {
        if let Some(aid) = entity_registry.get_account_id(entity) {
            entity_registry.unregister_entity(entity);
            debug!("Cleaned up despawned entity from registry: AID {}", aid);
        }
    }
}

/// Applies server `UnitHpChanged` broadcasts to the unit's `UnitHealth`. Updates
/// for gids not yet in the registry are dropped; aesir re-broadcasts on every hit.
#[auto_add_system(
    plugin = crate::domain::entities::spawning::plugin::EntitySpawningDomainPlugin,
    schedule = Update,
    config(
        in_set = EntityLifecycleSystems::Spawning,
        run_if = in_state(GameState::InGame)
    )
)]
pub fn apply_unit_hp_system(
    mut hp_events: MessageReader<UnitHpChanged>,
    entity_registry: Res<EntityRegistry>,
    mut units: Query<&mut UnitHealth>,
) {
    for event in hp_events.read() {
        let Some(entity) = entity_registry.get_entity(event.gid) else {
            continue;
        };
        let Ok(mut health) = units.get_mut(entity) else {
            continue;
        };
        health.hp = event.hp;
        health.max_hp = event.max_hp.max(1);
    }
}

/// Bridge system: Convert network RequestEntityVanish to EntityVanishRequested observer
///
/// This system reads RequestEntityVanish messages from the network layer,
/// looks up the corresponding entity from EntityRegistry, and triggers
/// EntityVanishRequested observer events.
#[auto_add_system(
    plugin = crate::domain::entities::spawning::plugin::EntitySpawningDomainPlugin,
    schedule = Update,
    config(in_set = EntityLifecycleSystems::Vanishing)
)]
pub fn bridge_vanish_requests_system(
    mut commands: Commands,
    mut vanish_requests: MessageReader<UnitLeft>,
    entity_registry: Res<EntityRegistry>,
    entity_query: Query<Entity>,
) {
    for request in vanish_requests.read() {
        let Some(entity) = entity_registry.get_entity(request.gid) else {
            warn!(
                "Vanish request for unknown entity GID: {} (may already be despawned)",
                request.gid
            );
            continue;
        };

        if entity_query.get(entity).is_err() {
            debug!(
                "Vanish request for GID {} but entity {:?} not in ECS yet (registry desync)",
                request.gid, entity
            );
            continue;
        }

        commands.trigger(EntityVanishRequested {
            entity,
            aid: request.gid,
            vanish_type: request.reason as u8,
        });
    }
}

/// Observer for entity vanish requests
///
/// When an entity vanishes (moves out of range, dies, logs out, or teleports),
/// death (vanish_type 1) is deferred via PendingDespawn so combat::handle_death can
/// play the death animation; every other vanish despawns immediately.
///
/// Player (Pc) corpses are the exception on death: the server keeps a dead
/// player spatially present and only sends a follow-up despawn (teleport,
/// logout, or out-of-sight) once the corpse actually leaves, so the body must
/// stay on the ground
#[auto_observer(plugin = crate::domain::entities::spawning::plugin::EntitySpawningDomainPlugin)]
pub fn on_entity_vanish_request(
    trigger: On<EntityVanishRequested>,
    mut commands: Commands,
    network_entities: Query<&NetworkEntity>,
) {
    let event = trigger.event();
    let entity = trigger.entity;

    let vanish_reason = match event.vanish_type {
        0 => "out of sight",
        1 => "died",
        2 => "logged out",
        3 => "teleported",
        _ => "unknown",
    };

    // Only death defers. Remote entities are snapshot-interpolated, so a vanished unit
    // receives no further updates to "finish" a move with - deferring on a stale Moving
    // state (its last snapshot was mid-walk) leaves it frozen on screen until the timeout.
    if event.vanish_type == 1 {
        let is_player = network_entities
            .get(entity)
            .is_ok_and(|net| net.object_type == crate::domain::entities::types::ObjectType::Pc);

        if is_player {
            debug!(
                "Entity {:?} (AID {}) died — keeping player corpse until a follow-up despawn",
                entity, event.aid
            );
            return;
        }

        debug!(
            "Entity {:?} (AID {}) deferring despawn ({})",
            entity, event.aid, vanish_reason
        );

        commands
            .entity(entity)
            .insert(PendingDespawn::new(event.vanish_type));
        return;
    }

    debug!(
        "Entity {:?} (AID {}) despawning immediately ({})",
        entity, event.aid, vanish_reason
    );

    commands.trigger(DespawnEntity {
        entity,
        aid: event.aid,
    });
}

/// Despawn death entities once their deferral timeout expires.
///
/// Only death (vanish_type 1) entities carry PendingDespawn (see on_entity_vanish_request);
/// they stay on screen for their death animation and despawn when the timeout elapses. The
/// DespawnEntity observer despawns the whole entity, so there is no component to remove here.
#[auto_add_system(
    plugin = crate::domain::entities::spawning::plugin::EntitySpawningDomainPlugin,
    schedule = Update,
    config(in_set = EntityLifecycleSystems::Spawning)
)]
pub fn check_pending_despawns_system(
    mut commands: Commands,
    query: Query<(Entity, &PendingDespawn, &NetworkEntity)>,
) {
    for (entity, pending, network_entity) in query.iter() {
        if !pending.has_timed_out() {
            continue;
        }

        debug!(
            "Pending despawn timed out for entity {:?} (AID {})",
            entity, network_entity.aid
        );

        commands.trigger(DespawnEntity {
            entity,
            aid: network_entity.gid,
        });
    }
}

/// Capture spawn events when not in InGame state
///
/// This system runs during Connecting and Loading states to buffer spawn events
/// that arrive before the game is ready to process them. The events are stored
/// in PendingSpawnBuffer and replayed when entering InGame state.
#[auto_add_system(
    plugin = crate::domain::entities::spawning::plugin::EntitySpawningDomainPlugin,
    schedule = Update,
    config(
        run_if = not(in_state(GameState::InGame))
    )
)]
pub fn buffer_spawn_events_system(
    mut spawn_events: MessageReader<UnitEntered>,
    mut buffer: ResMut<PendingSpawnBuffer>,
) {
    for event in spawn_events.read() {
        debug!(
            "Buffering spawn event for {} (AID {}) - not in InGame state",
            event.name, event.aid
        );
        buffer.events.push(event.clone());
    }
}

/// Drain buffered spawn events when entering InGame state
///
/// This system runs once when the game transitions to InGame state.
/// It replays all buffered spawn events so entities that appeared
/// during Connecting/Loading states are properly spawned.
#[auto_add_system(
    plugin = crate::domain::entities::spawning::plugin::EntitySpawningDomainPlugin,
    schedule = OnEnter(GameState::InGame)
)]
pub fn drain_spawn_buffer_system(
    mut buffer: ResMut<PendingSpawnBuffer>,
    mut spawn_writer: MessageWriter<UnitEntered>,
) {
    let count = buffer.events.len();
    if count > 0 {
        debug!(
            "Draining {} buffered spawn events on entering InGame",
            count
        );
        for event in buffer.events.drain(..) {
            spawn_writer.write(event);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::{
        entities::character::states::setup_character_state_machines, input::LockedTarget,
    };
    use crate::domain::{
        entities::{
            components::{EntityName, GuildIdentity},
            name_request_system::name_response_handler_system,
        },
        system_sets::{EntityInteractionSystems, EntityLifecycleSystems},
    };
    use bevy::time::TimeUpdateStrategy;
    use lifthrasir_runtime::{
        actors::sprites::systems::events::EquipmentChangeEvent,
        audio::events::{PlayMobSfx, PlaySkillSfx},
    };
    use net_contract::events::{DamageReceived, EntityNamed, UnitResurrected};
    use std::time::Duration;

    fn unit(guild_id: u32, guild_name: &str, emblem_id: u32) -> UnitEntered {
        UnitEntered {
            gid: 150_001,
            aid: 2_000_001,
            object_type: 0,
            job: 7,
            x: 100,
            y: 200,
            dir: 4,
            speed: 150,
            hp: 4_000,
            max_hp: 4_200,
            clevel: 99,
            body_state: 0,
            health_state: 0,
            effect_state: 0,
            virtue: 0,
            spirit_sphere_count: 0,
            head: 12,
            weapon: 0,
            shield: 0,
            accessory: 0,
            accessory2: 0,
            accessory3: 0,
            head_palette: 0,
            body_palette: 0,
            head_dir: 0,
            robe: 0,
            guild_id,
            guild_name: guild_name.into(),
            emblem_id,
            sex: 1,
            is_boss: false,
            aggressive: false,
            sitting: false,
            name: "Alice".into(),
            display_size: 0,
            moving: false,
            dst_x: 0,
            dst_y: 0,
            move_start_time: 0,
        }
    }

    fn app() -> App {
        let mut app = App::new();
        app.add_message::<UnitEntered>()
            .add_message::<EntityNamed>()
            .init_resource::<EntityRegistry>()
            .init_resource::<PendingAnimations>()
            .add_systems(
                Update,
                (
                    spawn_network_entity_system.in_set(EntityLifecycleSystems::Spawning),
                    ApplyDeferred
                        .after(EntityLifecycleSystems::Spawning)
                        .before(EntityInteractionSystems::Naming),
                    name_response_handler_system.in_set(EntityInteractionSystems::Naming),
                ),
            );
        app
    }

    #[test]
    fn display_size_scales_new_unit_root() {
        let mut app = app();
        let mut small = unit(0, "", 0);
        small.display_size = 1;
        app.world_mut().write_message(small);

        app.update();

        let mut query = app
            .world_mut()
            .query_filtered::<&Transform, With<NetworkEntity>>();
        let transform = query.single(app.world()).unwrap();
        assert_eq!(transform.scale, Vec3::splat(0.5));
    }

    #[test]
    fn repeated_spawn_updates_display_size_without_moving_unit() {
        let mut app = app();
        app.world_mut().write_message(unit(0, "", 0));
        app.update();

        let entity = app
            .world()
            .resource::<EntityRegistry>()
            .get_entity(150_001)
            .unwrap();
        let original_translation = app.world().get::<Transform>(entity).unwrap().translation;

        let mut big = unit(0, "", 0);
        big.display_size = 2;
        app.world_mut().write_message(big);
        app.update();

        let transform = app.world().get::<Transform>(entity).unwrap();
        assert_eq!(
            (transform.translation, transform.scale),
            (original_translation, Vec3::splat(2.0))
        );
    }

    #[test]
    fn mob_spawn_names_the_unit_and_marks_boss_and_aggressive() {
        let mut app = app();
        let mut mob = unit(0, "", 0);
        mob.object_type = 5;
        mob.is_boss = true;
        mob.aggressive = true;
        app.world_mut().write_message(mob);

        app.update();

        let mut query = app
            .world_mut()
            .query::<(&EntityName, Has<Boss>, Has<Aggressive>)>();
        let (name, boss, aggressive) = query.single(app.world()).unwrap();
        assert_eq!(
            (name.name.as_str(), boss, aggressive),
            ("Alice", true, true)
        );
    }

    #[test]
    fn a_pet_spawn_carries_its_species_accessory_and_name() {
        let mut app = app();
        let mut poring = unit(0, "", 0);
        poring.object_type = 2;
        poring.job = 1002;
        poring.accessory = 10013;
        poring.name = "Pip".into();
        app.world_mut().write_message(poring.clone());
        app.update();
        // A pet that evolved comes back under the same id.
        poring.job = 1090;
        app.world_mut().write_message(poring);
        app.update();

        let mut pets = app.world_mut().query::<(&Pet, &EntityName)>();
        let (pet, name) = pets.single(app.world()).unwrap();
        assert_eq!((pet.class_id, pet.accessory_view), (1090, 10013));
        assert_eq!(name.name, "Pip");
    }

    #[test]
    fn mob_spawn_seeds_unit_health_and_hp_broadcasts_apply() {
        let mut app = app();
        app.add_message::<UnitHpChanged>();
        app.add_systems(
            Update,
            apply_unit_hp_system.after(EntityLifecycleSystems::Spawning),
        );

        let mut mob = unit(0, "", 0);
        mob.object_type = 5;
        app.world_mut().write_message(mob);
        app.update();

        let mut query = app.world_mut().query::<&UnitHealth>();
        let health = query.single(app.world()).unwrap();
        assert_eq!((health.hp, health.max_hp), (4_000, 4_200));

        app.world_mut().write_message(UnitHpChanged {
            gid: 150_001,
            hp: 1_500,
            max_hp: 4_200,
        });
        app.update();

        let mut query = app.world_mut().query::<&UnitHealth>();
        let health = query.single(app.world()).unwrap();
        assert_eq!((health.hp, health.max_hp), (1_500, 4_200));
    }

    #[test]
    fn hp_broadcast_for_unknown_gid_is_a_noop() {
        let mut app = app();
        app.add_message::<UnitHpChanged>();
        app.add_systems(Update, apply_unit_hp_system);

        app.world_mut().write_message(UnitHpChanged {
            gid: 999,
            hp: 1,
            max_hp: 2,
        });
        app.update();

        let mut query = app.world_mut().query::<&UnitHealth>();
        assert_eq!(query.iter(app.world()).count(), 0);
    }

    #[test]
    fn guilded_remote_pc_receives_spawn_identity() {
        let mut app = app();
        app.world_mut()
            .write_message(unit(42, "Knights of Midgard", 9));

        app.update();

        let mut query = app.world_mut().query::<&GuildIdentity>();
        let identity = query.single(app.world()).unwrap();
        assert_eq!(identity.guild_id, 42);
        assert_eq!(identity.guild_name, "Knights of Midgard");
        assert_eq!(identity.emblem_id, 9);
    }

    /// Spawning, combat and the animation states, scheduled as the client schedules them.
    fn posture_app(state: GameState) -> App {
        let mut app = App::new();
        app.add_plugins((
            MinimalPlugins,
            bevy::state::app::StatesPlugin,
            net_contract::NetContractPlugin,
            crate::domain::entities::spawning::plugin::EntitySpawningDomainPlugin,
            crate::domain::combat::plugin::CombatPlugin,
        ))
        .insert_state(state)
        .insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_millis(
            200,
        )))
        .add_message::<EquipmentChangeEvent>()
        .add_message::<PlayMobSfx>()
        .add_message::<PlaySkillSfx>()
        .init_resource::<LockedTarget>()
        .init_resource::<EntityRegistry>()
        .init_resource::<PendingAnimations>()
        .init_resource::<PendingSpawnBuffer>();
        setup_character_state_machines(&mut app);
        app
    }

    fn alice(sitting: bool) -> UnitEntered {
        UnitEntered {
            sitting,
            ..unit(0, "", 0)
        }
    }

    fn posture_action(type_: u32) -> DamageReceived {
        DamageReceived {
            src_id: 150_001,
            target_id: 0,
            server_tick: 0,
            src_speed: 0,
            dmg_speed: 0,
            damage: 0,
            div: 0,
            type_,
            damage2: 0,
        }
    }

    fn alice_state(app: &App) -> AnimationState {
        let entity = app
            .world()
            .resource::<EntityRegistry>()
            .get_entity(150_001)
            .unwrap();
        *app.world().get::<AnimationState>(entity).unwrap()
    }

    #[test]
    fn every_spawn_of_a_unit_shows_the_posture_it_reports() {
        let mut app = posture_app(GameState::InGame);
        for (sitting, shown) in [
            (true, AnimationState::Sitting),
            (true, AnimationState::Sitting),
            (false, AnimationState::Idle),
            (true, AnimationState::Sitting),
        ] {
            app.world_mut().write_message(alice(sitting));
            app.update();
            assert_eq!(alice_state(&app), shown);
        }
    }

    #[test]
    fn a_standing_spawn_does_not_interrupt_a_swing() {
        let mut app = posture_app(GameState::InGame);
        app.world_mut().write_message(alice(false));
        app.update();
        app.world_mut().write_message(DamageReceived {
            src_speed: 2_000,
            ..posture_action(0)
        });
        app.update();

        app.world_mut().write_message(alice(false));
        app.update();

        assert_eq!(alice_state(&app), AnimationState::Attacking);
    }

    #[test]
    fn spawns_buffered_while_loading_show_the_last_posture() {
        for (first, last, shown) in [
            (false, true, AnimationState::Sitting),
            (true, false, AnimationState::Idle),
        ] {
            let mut app = posture_app(GameState::Loading);
            app.world_mut().write_message(alice(first));
            app.update();
            app.world_mut().write_message(alice(last));
            app.update();

            app.world_mut()
                .resource_mut::<NextState<GameState>>()
                .set(GameState::InGame);
            app.update();

            assert_eq!(alice_state(&app), shown);
        }
    }

    #[test]
    fn a_posture_change_read_with_the_spawn_wins_over_it() {
        for (sitting, change, shown) in [
            (true, 3, AnimationState::Idle),
            (false, 2, AnimationState::Sitting),
        ] {
            let mut app = posture_app(GameState::InGame);
            app.world_mut().write_message(posture_action(change));
            app.world_mut().write_message(alice(sitting));
            app.update();

            assert_eq!(alice_state(&app), shown);
        }
    }

    #[test]
    fn a_player_who_came_into_view_seated_is_revived_standing() {
        let mut app = posture_app(GameState::InGame);
        app.world_mut().write_message(alice(true));
        app.update();

        app.world_mut().write_message(UnitLeft {
            gid: 150_001,
            reason: 1,
        });
        for _ in 0..3 {
            app.update();
        }
        assert_eq!(alice_state(&app), AnimationState::Dead);

        app.world_mut().write_message(UnitResurrected {
            gid: 150_001,
            type_: 0,
        });
        app.update();

        assert_eq!(alice_state(&app), AnimationState::Idle);
    }

    #[derive(Resource, Default)]
    struct SpriteRequests(Vec<EntitySpriteData>);

    fn homunculus_app() -> App {
        let mut app = app();
        let mut jobs = lifthrasir_data::JobData::default();
        jobs.npc_sprites.insert(6001, "LIF".into());
        jobs.npc_sprites.insert(6009, "LIF_H".into());
        jobs.npc_sprites.insert(6017, "여활용병".into());
        app.insert_resource(JobSpriteRegistry::from_job_data(jobs))
            .init_resource::<SpriteRequests>()
            .add_observer(
                |request: On<RequestSpriteSpawn>, mut requests: ResMut<SpriteRequests>| {
                    requests.0.push(request.sprite_info.sprite_data.clone());
                },
            );
        app
    }

    fn homunculus(job: u32, name: &str) -> UnitEntered {
        let mut unit = unit(0, "", 0);
        unit.object_type = 6;
        unit.job = job;
        unit.name = name.into();
        unit
    }

    fn requested_homunculus(app: &App) -> Vec<Option<String>> {
        app.world()
            .resource::<SpriteRequests>()
            .0
            .iter()
            .map(|data| match data {
                EntitySpriteData::Homunculus { sprite_name } => Some(sprite_name.clone()),
                _ => None,
            })
            .collect()
    }

    /// Stands in for the runtime sprite spawn: records the rendered appearance
    /// and attaches a body layer child.
    fn render_homunculus(app: &mut App, root: Entity, sprite_name: &str) -> Entity {
        app.world_mut().entity_mut(root).insert(EntitySpriteInfo {
            sprite_data: EntitySpriteData::Homunculus {
                sprite_name: sprite_name.into(),
            },
        });
        app.world_mut()
            .spawn((
                lifthrasir_runtime::actors::RenderLayer::body(
                    Handle::default(),
                    lifthrasir_runtime::rendering::layers::LAYER_BODY,
                    Vec::new(),
                ),
                ChildOf(root),
            ))
            .id()
    }

    fn network_roots(app: &mut App) -> Vec<Entity> {
        app.world_mut()
            .query_filtered::<Entity, With<NetworkEntity>>()
            .iter(app.world())
            .collect()
    }

    #[test]
    fn same_gid_refresh_replaces_homunculus_visual() {
        let mut app = homunculus_app();
        app.world_mut().write_message(homunculus(6001, "Lif"));
        app.update();

        let roots = network_roots(&mut app);
        assert_eq!(roots.len(), 1);
        let root = roots[0];
        assert!(app.world().get::<Homunculus>(root).is_some());
        assert!(app.world().get::<UnitHealth>(root).is_none());
        assert_eq!(requested_homunculus(&app), vec![Some("LIF".to_string())]);

        let first_body = render_homunculus(&mut app, root, "LIF");
        app.world_mut().write_message(homunculus(6001, "Lif"));
        app.update();
        assert!(app.world().get_entity(first_body).is_ok());
        assert_eq!(requested_homunculus(&app).len(), 1);

        app.world_mut().write_message(homunculus(6009, "Vanilla"));
        app.update();

        assert_eq!(network_roots(&mut app), vec![root]);
        assert!(app.world().get_entity(first_body).is_err());
        assert_eq!(
            requested_homunculus(&app),
            vec![Some("LIF".to_string()), Some("LIF_H".to_string())]
        );
        assert_eq!(app.world().get::<EntityName>(root).unwrap().name, "Vanilla");
        assert!(
            app.world()
                .get::<Name>(root)
                .unwrap()
                .as_str()
                .starts_with("Vanilla ")
        );
    }

    #[test]
    fn same_batch_homunculus_entries_render_only_the_final_appearance() {
        let mut app = homunculus_app();
        app.world_mut().write_message(homunculus(6001, "Lif"));
        app.world_mut().write_message(homunculus(6009, "Vanilla"));
        app.update();

        let roots = network_roots(&mut app);
        assert_eq!(roots.len(), 1);
        let root = roots[0];
        assert_eq!(requested_homunculus(&app), vec![Some("LIF_H".to_string())]);
        assert_eq!(app.world().get::<EntityName>(root).unwrap().name, "Vanilla");
        assert!(app.world().get::<SpatialAudioEmitter>(root).is_some());

        let body = render_homunculus(&mut app, root, "LIF_H");
        app.world_mut().write_message(homunculus(6001, "Lif"));
        app.world_mut().write_message(homunculus(6002, "Lif"));
        app.world_mut().write_message(homunculus(6001, "Amistr"));
        app.update();

        assert_eq!(network_roots(&mut app), vec![root]);
        assert!(app.world().get_entity(body).is_err());
        assert_eq!(
            requested_homunculus(&app),
            vec![Some("LIF_H".to_string()), Some("LIF".to_string())]
        );
        assert_eq!(app.world().get::<EntityName>(root).unwrap().name, "Amistr");
    }

    #[test]
    fn unknown_homunculus_appearance_leaves_an_unrendered_root() {
        let mut app = homunculus_app();
        app.world_mut().write_message(homunculus(6017, "Odd"));
        app.update();
        assert_eq!(network_roots(&mut app).len(), 1);
        assert!(app.world().resource::<SpriteRequests>().0.is_empty());

        let mut app = homunculus_app();
        app.world_mut().write_message(homunculus(6001, "Lif"));
        app.update();
        let root = network_roots(&mut app)[0];
        let body = render_homunculus(&mut app, root, "LIF");

        app.world_mut().write_message(homunculus(6999, "Lif"));
        app.update();

        assert_eq!(network_roots(&mut app), vec![root]);
        assert!(app.world().get_entity(body).is_err());
        assert!(app.world().get::<EntitySpriteInfo>(root).is_none());
        assert_eq!(app.world().resource::<SpriteRequests>().0.len(), 1);
    }

    fn vanish_app() -> App {
        let mut app = App::new();
        app.add_observer(on_entity_vanish_request);
        app
    }

    fn trigger_death_vanish(app: &mut App, entity: Entity) {
        app.world_mut().trigger(EntityVanishRequested {
            entity,
            aid: 1,
            vanish_type: 1,
        });
        app.update();
    }

    #[test]
    fn player_death_vanish_keeps_the_corpse() {
        let mut app = vanish_app();
        let player = app
            .world_mut()
            .spawn(NetworkEntity::new(
                1,
                1,
                crate::domain::entities::types::ObjectType::Pc,
            ))
            .id();

        trigger_death_vanish(&mut app, player);

        assert!(app.world().get_entity(player).is_ok());
        assert!(app.world().get::<PendingDespawn>(player).is_none());
    }

    #[test]
    fn mob_death_vanish_defers_despawn() {
        let mut app = vanish_app();
        let mob = app
            .world_mut()
            .spawn(NetworkEntity::new(
                1,
                1,
                crate::domain::entities::types::ObjectType::Mob,
            ))
            .id();

        trigger_death_vanish(&mut app, mob);

        assert!(app.world().get::<PendingDespawn>(mob).is_some());
    }

    #[test]
    fn unguilded_remote_pc_has_no_guild_identity() {
        let mut app = app();
        app.world_mut().write_message(unit(0, "", 0));

        app.update();

        let mut query = app.world_mut().query::<&GuildIdentity>();
        assert_eq!(query.iter(app.world()).count(), 0);
    }

    #[test]
    fn non_pc_has_no_guild_identity_even_when_spawn_carries_guild_fields() {
        let mut app = app();
        let mut npc = unit(42, "Knights of Midgard", 9);
        npc.object_type = 1;
        app.world_mut().write_message(npc);

        app.update();

        let mut query = app.world_mut().query::<&GuildIdentity>();
        assert_eq!(query.iter(app.world()).count(), 0);
    }

    #[test]
    fn visibility_respawn_replaces_guild_identity_with_new_spawn_version() {
        let mut app = app();
        app.world_mut().write_message(unit(42, "Old Guild", 9));
        app.update();

        app.world_mut().write_message(unit(77, "New Guild", 10));
        app.update();

        let mut query = app.world_mut().query::<&GuildIdentity>();
        let identity = query.single(app.world()).unwrap();
        assert_eq!(identity.guild_id, 77);
        assert_eq!(identity.guild_name, "New Guild");
        assert_eq!(identity.emblem_id, 10);
    }

    #[test]
    fn visibility_respawn_as_unguilded_removes_old_identity() {
        let mut app = app();
        app.world_mut().write_message(unit(42, "Old Guild", 9));
        app.update();

        app.world_mut().write_message(unit(0, "", 0));
        app.update();

        let mut query = app.world_mut().query::<&GuildIdentity>();
        assert_eq!(query.iter(app.world()).count(), 0);
    }

    #[test]
    fn stale_name_response_cannot_restore_guild_after_unguilded_respawn() {
        let mut app = app();
        app.world_mut().write_message(unit(42, "Old Guild", 9));
        app.update();

        app.world_mut().write_message(unit(0, "", 0));
        app.update();

        app.world_mut().write_message(EntityNamed {
            gid: 150_001,
            name: "Alice".into(),
            party_name: String::new(),
            guild_name: "Old Guild".into(),
            position_name: "Old Position".into(),
        });
        app.update();

        let entity = app
            .world()
            .resource::<EntityRegistry>()
            .get_entity(150_001)
            .unwrap();
        let entity_ref = app.world().entity(entity);
        assert!(entity_ref.get::<GuildIdentity>().is_none());
        assert_eq!(
            entity_ref
                .get::<EntityName>()
                .unwrap()
                .guild_name
                .as_deref(),
            None
        );
    }

    #[test]
    fn same_frame_unguilded_respawn_precedes_stale_name_response() {
        let mut app = app();
        app.world_mut().write_message(unit(42, "Old Guild", 9));
        app.update();

        app.world_mut().write_message(unit(0, "", 0));
        app.world_mut().write_message(EntityNamed {
            gid: 150_001,
            name: "Alice".into(),
            party_name: String::new(),
            guild_name: "Old Guild".into(),
            position_name: "Old Position".into(),
        });
        app.update();

        let entity = app
            .world()
            .resource::<EntityRegistry>()
            .get_entity(150_001)
            .unwrap();
        let entity_ref = app.world().entity(entity);
        assert!(entity_ref.get::<GuildIdentity>().is_none());
        assert_eq!(
            entity_ref
                .get::<EntityName>()
                .unwrap()
                .guild_name
                .as_deref(),
            None
        );
    }
}
