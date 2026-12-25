//! How the pets in view look: species, worn accessory and tricks.

use std::time::Duration;

use bevy::prelude::*;
use lifthrasir_assets::animation::asset::RoAnimationAsset;
use lifthrasir_assets::animation::processing::PendingAnimations;
use lifthrasir_assets::catalogs::{JobSpriteRegistry, PetDb};
use lifthrasir_runtime::actors::ActionType;
use lifthrasir_runtime::actors::sprites::components::{
    EntitySpriteData, EntitySpriteInfo, HomunculusSprite, PendingRenderLayers, RenderLayer,
};
use lifthrasir_runtime::actors::sprites::events::RequestSpriteSpawn;
use lifthrasir_runtime::actors::sprites::layout::{ActionLayout, HomunculusLayout};
use lifthrasir_runtime::rendering::layers::LAYER_BODY;
use net_contract::dto::PetChange;
use net_contract::events::{PetIngress, PetIngressPayload};

use super::PetState;
use crate::domain::entities::components::EntityName;
use crate::domain::entities::markers::Pet;
use crate::domain::entities::registry::EntityRegistry;
use crate::domain::entities::spawning::systems::spawn_network_entity_system;
use crate::domain::system_sets::{ClientPresentationSystems, EntityLifecycleSystems};

/// Facings per action group of an ACT.
const FACINGS: usize = 8;
/// The tricks of an ACT in order, each its own action group.
const TRICKS: [ActionType; 4] = [
    ActionType::Attack1,
    ActionType::Attack2,
    ActionType::Special,
    ActionType::Trick,
];
/// How long a trick plays when its ACT is not loaded yet.
const TRICK_FALLBACK: Duration = Duration::from_secs(1);

/// The trick a pet is doing. It shows while the pet stands still and leaves when done.
#[derive(Component, Debug, Clone, Copy, PartialEq, Eq)]
pub struct PetTrick {
    pub action: ActionType,
    until: Duration,
}

pub(super) fn build(app: &mut App) {
    app.add_systems(
        Update,
        (
            dress
                .in_set(EntityLifecycleSystems::Spawning)
                .after(spawn_network_entity_system)
                .run_if(resource_exists::<PendingAnimations>),
            name_own_pet
                .after(super::receive)
                .run_if(resource_changed::<PetState>),
            (apply_changes, end_tricks)
                .chain()
                .after(EntityLifecycleSystems::Despawning)
                .before(ClientPresentationSystems)
                .run_if(resource_exists::<Assets<RoAnimationAsset>>),
        ),
    );
}

/// The action of trick `number` (from 1) and how long it runs. An ACT with fewer tricks
/// plays its last one.
fn trick(number: u32, animation: Option<&RoAnimationAsset>) -> (ActionType, Duration) {
    let Some(animation) = animation else {
        return (TRICKS[0], TRICK_FALLBACK);
    };
    let known = TRICKS
        .iter()
        .filter(|action| {
            HomunculusLayout::action_offset(**action) + FACINGS <= animation.actions.len()
        })
        .count()
        .max(1);
    let action = TRICKS[(number.max(1) as usize).min(known) - 1];
    let length = animation
        .actions
        .get(HomunculusLayout::action_offset(action))
        .map_or(TRICK_FALLBACK, |played| {
            Duration::from_secs_f32(played.frames.len() as f32 * played.delay_ms / 1000.0)
        });
    (action, length)
}

fn apply_changes(
    time: Res<Time>,
    mut incoming: MessageReader<PetIngress>,
    registry: Res<EntityRegistry>,
    animations: Res<Assets<RoAnimationAsset>>,
    mut pets: Query<(&mut Pet, Option<&HomunculusSprite>)>,
    mut commands: Commands,
) {
    for event in incoming.read() {
        let PetIngressPayload::Changed { gid, change } = event.payload else {
            continue;
        };
        let Some(entity) = registry.get_entity(gid) else {
            continue;
        };
        let Ok((mut pet, sprite)) = pets.get_mut(entity) else {
            continue;
        };
        match change {
            PetChange::Accessory(view) if pet.accessory_view != view => pet.accessory_view = view,
            PetChange::Performed(number) => {
                let animation = sprite.and_then(|sprite| animations.get(&sprite.animation));
                let (action, length) = trick(number, animation);
                commands.entity(entity).insert(PetTrick {
                    action,
                    until: time.elapsed() + length,
                });
            }
            _ => {}
        }
    }
}

/// Puts a new name over the player's own pet: the server sends it only to its owner.
fn name_own_pet(
    state: Res<PetState>,
    registry: Res<EntityRegistry>,
    mut names: Query<&mut EntityName, With<Pet>>,
) {
    let Some(pet) = state.pet() else {
        return;
    };
    let own = registry.get_entity(pet.gid);
    if let Some(mut shown) = own.and_then(|entity| names.get_mut(entity).ok())
        && shown.name != pet.name
    {
        shown.name.clone_from(&pet.name);
    }
}

fn end_tricks(time: Res<Time>, tricks: Query<(Entity, &PetTrick)>, mut commands: Commands) {
    for (entity, trick) in &tricks {
        if trick.until <= time.elapsed() {
            commands.entity(entity).remove::<PetTrick>();
        }
    }
}

type ChangedPets<'w, 's> = Query<
    'w,
    's,
    (
        Entity,
        &'static Pet,
        &'static Transform,
        Option<&'static EntitySpriteInfo>,
        Option<&'static Children>,
    ),
    Changed<Pet>,
>;

/// Gives a pet the body of its species and accessory, replacing the one it had.
fn dress(
    pets: ChangedPets,
    jobs: Option<Res<JobSpriteRegistry>>,
    pet_db: Option<Res<PetDb>>,
    layers: Query<(), With<RenderLayer>>,
    mut pending: ResMut<PendingAnimations>,
    mut commands: Commands,
) {
    for (root, pet, transform, rendered, children) in &pets {
        let Some(sprite) = jobs
            .as_deref()
            .and_then(|jobs| jobs.get_sprite_name(pet.class_id))
        else {
            warn!(
                "Pet {root} has unknown class {}; leaving it unrendered",
                pet.class_id
            );
            continue;
        };
        let act = pet_db
            .as_deref()
            .and_then(|db| db.accessory_act(pet.accessory_view));
        if let Some(EntitySpriteData::Pet {
            sprite_name,
            accessory_act,
        }) = rendered.map(|info| &info.sprite_data)
            && sprite_name == sprite
            && accessory_act.as_deref() == act
        {
            continue;
        }
        for child in children.into_iter().flatten() {
            if layers.contains(*child) {
                commands.entity(*child).despawn();
            }
        }
        pending.discard_for(root, LAYER_BODY);
        commands
            .entity(root)
            .remove::<(EntitySpriteInfo, HomunculusSprite, PendingRenderLayers)>();
        commands.trigger(RequestSpriteSpawn {
            entity: root,
            position: transform.translation,
            sprite_info: EntitySpriteInfo {
                sprite_data: EntitySpriteData::Pet {
                    sprite_name: sprite.to_string(),
                    accessory_act: act.map(str::to_string),
                },
            },
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use lifthrasir_assets::animation::asset::{ActionData, FrameData};
    use lifthrasir_data::{JobData, PetData};

    fn animation(groups: usize) -> RoAnimationAsset {
        RoAnimationAsset {
            textures: Vec::new(),
            actions: vec![
                ActionData {
                    frames: vec![FrameData::default(); 4],
                    delay_ms: 250.0,
                };
                groups * FACINGS
            ],
            layer: LAYER_BODY,
            sounds: Vec::new(),
        }
    }

    #[test]
    fn a_trick_the_sprite_lacks_plays_its_last_one() {
        let length = Duration::from_secs(1);
        assert_eq!(trick(4, Some(&animation(9))), (ActionType::Trick, length));
        assert_eq!(trick(4, Some(&animation(8))), (ActionType::Special, length));
        assert_eq!(trick(1, Some(&animation(8))), (ActionType::Attack1, length));
        assert_eq!(trick(2, None), (ActionType::Attack1, TRICK_FALLBACK));
    }

    #[derive(Resource, Default)]
    struct Requested(Vec<(String, Option<String>)>);

    #[test]
    fn an_accessory_change_redraws_the_pet_once() {
        let mut jobs = JobData::default();
        jobs.npc_sprites.insert(1002, "poring".into());
        let mut data = PetData::default();
        data.accessories.insert(10013, "poring_bag".into());
        let mut app = App::new();
        app.insert_resource(JobSpriteRegistry::from_job_data(jobs))
            .insert_resource(PetDb::from_data(data))
            .init_resource::<PendingAnimations>()
            .init_resource::<Requested>()
            .add_systems(Update, dress)
            .add_observer(
                |request: On<RequestSpriteSpawn>,
                 mut requested: ResMut<Requested>,
                 mut commands: Commands| {
                    let info = request.sprite_info.clone();
                    if let EntitySpriteData::Pet {
                        sprite_name,
                        accessory_act,
                    } = &info.sprite_data
                    {
                        requested
                            .0
                            .push((sprite_name.clone(), accessory_act.clone()));
                    }
                    commands.entity(request.entity).insert(info);
                },
            );
        let pet = app
            .world_mut()
            .spawn((
                Transform::default(),
                Pet {
                    class_id: 1002,
                    accessory_view: 0,
                },
            ))
            .id();
        app.update();
        for view in [10013, 10013] {
            app.world_mut().get_mut::<Pet>(pet).unwrap().accessory_view = view;
            app.update();
        }

        assert_eq!(
            app.world().resource::<Requested>().0,
            [
                ("poring".to_string(), None),
                ("poring".to_string(), Some("poring_bag".to_string())),
            ]
        );
    }
}
