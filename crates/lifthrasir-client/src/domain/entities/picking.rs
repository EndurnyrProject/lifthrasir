use bevy::prelude::*;
use bevy_auto_plugin::prelude::auto_observer;
use lifthrasir_runtime::actors::ActorVisualRoot;

/// Gameplay interaction is attached by the client, never by shared rendering.
#[auto_observer(plugin = crate::domain::entities::sprite_rendering::plugin::SpriteRenderingDomainPlugin)]
fn attach_actor_visual_observers(added: On<Add<ActorVisualRoot>>, mut commands: Commands) {
    commands
        .entity(added.entity)
        .observe(on_sprite_over)
        .observe(on_sprite_out)
        .observe(on_sprite_click);
}

#[cfg(test)]
mod tests;
use net_contract::commands::{AttackRequested, PickupRequested, TalkToNpc};

use crate::domain::entities::components::NetworkEntity;
use crate::domain::entities::hover::{
    CurrentlyHoveredEntity, EntityHoverEntered, EntityHoverExited, HoveredEntity,
};
use crate::domain::entities::markers::{Mob, Npc};
use crate::domain::entities::types::ObjectType;
use crate::domain::homunculus::{HomunculusIntent, HomunculusState};
use crate::domain::input::targeting::{HomunculusUnitTargetAction, current_companion};
use crate::domain::input::terrain_raycast::TerrainRaycastCache;
use crate::domain::input::{CursorChangeRequest, CursorType, LockedTarget, TargetingMode};
use crate::domain::item_drop::HoveredFloorItem;
use crate::domain::item_drop::components::FloorItem;
use crate::domain::item_drop::pickup::{PendingPickups, PickupInfo};
use crate::domain::pet::{PetIntent, PetState, PetWindowRequested};
use crate::domain::skill::{CastTarget, SkillCastResolved};
use net_contract::dto::{HomunculusAction, PetAction};

type PickRoots<'w, 's> = Query<'w, 's, (), Or<(With<NetworkEntity>, With<FloorItem>)>>;

/// Sprites are direct children; glTF primitives may be nested several nodes below their owner.
fn pick_root(
    child: Entity,
    child_of: &Query<&ChildOf>,
    roots: &PickRoots,
    visuals: &Query<&ActorVisualRoot>,
) -> Entity {
    if let Ok(visual) = visuals.get(child) {
        return visual.0;
    }
    let fallback = child_of.get(child).map(|c| c.parent()).unwrap_or(child);
    std::iter::once(child)
        .chain(child_of.iter_ancestors(child))
        .find(|entity| roots.contains(*entity))
        .unwrap_or(fallback)
}

#[allow(clippy::too_many_arguments)]
pub fn on_sprite_over(
    over: On<PointerOver>,
    visuals: Query<&ActorVisualRoot>,
    mut commands: Commands,
    child_of: Query<&ChildOf>,
    roots: PickRoots,
    nets: Query<&NetworkEntity>,
    kinds: Query<(Has<Mob>, Has<Npc>, Has<FloorItem>)>,
    mut hovered: ResMut<CurrentlyHoveredEntity>,
    mut hovered_item: ResMut<HoveredFloorItem>,
    mut cursor: MessageWriter<CursorChangeRequest>,
) {
    let root = pick_root(over.entity, &child_of, &roots, &visuals);
    hovered.entity = Some(root);

    let net = nets.get(root).ok();
    if let Some(net) = net {
        commands.entity(root).try_insert(HoveredEntity);
        commands.trigger(EntityHoverEntered {
            entity: root,
            entity_id: net.gid,
        });
    } else if kinds.get(root).map(|(_, _, item)| item).unwrap_or(false) {
        hovered_item.0 = Some(root);
    }

    let (is_mob, is_npc, is_item) = kinds.get(root).unwrap_or((false, false, false));
    let is_skill_unit = net.is_some_and(|net| net.object_type == ObjectType::SkillUnit);
    let cursor_type = if is_mob || is_skill_unit {
        CursorType::Attack
    } else if is_npc {
        CursorType::Talk
    } else if is_item {
        CursorType::Add
    } else {
        CursorType::Default
    };
    cursor.write(CursorChangeRequest::new(cursor_type));
}

#[allow(clippy::too_many_arguments)]
pub fn on_sprite_out(
    out: On<PointerOut>,
    visuals: Query<&ActorVisualRoot>,
    mut commands: Commands,
    child_of: Query<&ChildOf>,
    roots: PickRoots,
    nets: Query<&NetworkEntity>,
    mut hovered: ResMut<CurrentlyHoveredEntity>,
    mut hovered_item: ResMut<HoveredFloorItem>,
    cache: Res<TerrainRaycastCache>,
    mut cursor: MessageWriter<CursorChangeRequest>,
) {
    let root = pick_root(out.entity, &child_of, &roots, &visuals);

    if hovered.entity == Some(root) {
        hovered.entity = None;
    }

    if nets.get(root).is_ok() {
        commands.entity(root).try_remove::<HoveredEntity>();
        commands.trigger(EntityHoverExited { entity: root });
    }

    if hovered_item.0 == Some(root) {
        hovered_item.0 = None;
    }

    let cursor_type = if cache.is_walkable {
        CursorType::Default
    } else {
        CursorType::Impossible
    };
    cursor.write(CursorChangeRequest::new(cursor_type));
}

#[derive(bevy::ecs::system::SystemParam)]
pub struct CompanionPick<'w> {
    state: Option<Res<'w, HomunculusState>>,
    intents: Option<ResMut<'w, Messages<HomunculusIntent>>>,
    pet: Option<Res<'w, PetState>>,
    pet_intents: Option<ResMut<'w, Messages<PetIntent>>>,
    pet_window: Option<ResMut<'w, Messages<PetWindowRequested>>>,
}

#[allow(clippy::too_many_arguments)]
pub fn on_sprite_click(
    click: On<PointerClick>,
    visuals: Query<&ActorVisualRoot>,
    child_of: Query<&ChildOf>,
    roots: PickRoots,
    nets: Query<&NetworkEntity>,
    kinds: Query<(Has<Mob>, Has<Npc>)>,
    floor_items: Query<&FloorItem>,
    mut targeting: ResMut<TargetingMode>,
    mut attacks: MessageWriter<AttackRequested>,
    mut pickups: MessageWriter<PickupRequested>,
    mut talks: MessageWriter<TalkToNpc>,
    mut skills: MessageWriter<SkillCastResolved>,
    mut locked: ResMut<LockedTarget>,
    mut pending: ResMut<PendingPickups>,
    mut companion: CompanionPick,
    vending: Res<crate::domain::vending::VendingState>,
) {
    if click.button != PointerButton::Primary {
        return;
    }
    if vending.gameplay_locked() {
        return;
    }

    let root = pick_root(click.entity, &child_of, &roots, &visuals);

    if let TargetingMode::HomunculusUnit {
        durable_id,
        gid,
        action,
        ..
    } = *targeting
    {
        if !current_companion(companion.state.as_deref(), *targeting) {
            *targeting = TargetingMode::Idle;
            return;
        }
        if let Ok(net) = nets.get(root)
            && net.gid != 0
            && net.gid != gid
            && matches!(
                net.object_type,
                ObjectType::Mob | ObjectType::Pc | ObjectType::Homunculus
            )
            && let Some(out) = companion.intents.as_deref_mut()
        {
            let action = match action {
                HomunculusUnitTargetAction::Attack => {
                    HomunculusAction::Attack { target_id: net.gid }
                }
                HomunculusUnitTargetAction::CastSkill { skill_id, level } => {
                    HomunculusAction::CastSkill {
                        skill_id,
                        level,
                        target: net_contract::dto::HomunculusTarget::Unit(net.gid),
                    }
                }
            };
            out.write(HomunculusIntent::Act { durable_id, action });
            *targeting = TargetingMode::Idle;
        }
        return;
    }

    if let TargetingMode::AwaitingEntity { skill_id, level } = *targeting {
        if let Ok(net) = nets.get(root) {
            skills.write(SkillCastResolved {
                skill_id,
                level,
                target: CastTarget::Entity(net.gid),
            });
            *targeting = TargetingMode::Idle;
        }
        return;
    }

    if *targeting == TargetingMode::PetCatch {
        if let Ok(net) = nets.get(root)
            && net.object_type == ObjectType::Mob
            && let Some(out) = companion.pet_intents.as_deref_mut()
        {
            out.write(PetIntent::Act(PetAction::Catch { target_id: net.gid }));
            *targeting = TargetingMode::Idle;
        }
        return;
    }

    if *targeting != TargetingMode::Idle {
        return;
    }

    let (is_mob, is_npc) = kinds.get(root).unwrap_or((false, false));
    let net = nets.get(root).ok();
    let own_pet = companion.pet.as_deref().and_then(PetState::pet);
    if own_pet.is_some_and(|pet| net.is_some_and(|net| net.gid == pet.gid)) {
        if let Some(out) = companion.pet_window.as_deref_mut() {
            out.write(PetWindowRequested);
        }
        return;
    }
    let is_attackable = is_mob || net.is_some_and(|net| net.object_type == ObjectType::SkillUnit);
    if is_attackable {
        if let Some(net) = net {
            attacks.write(AttackRequested { target_id: net.gid });
            *locked = LockedTarget { gid: Some(net.gid) };
        }
        return;
    }

    if is_npc {
        if let Ok(net) = nets.get(root) {
            talks.write(TalkToNpc { npc_id: net.gid });
        }
        return;
    }

    if let Ok(item) = floor_items.get(root) {
        pickups.write(PickupRequested {
            ground_id: item.ground_id,
        });
        pending.0.insert(
            item.ground_id,
            PickupInfo {
                nameid: item.nameid,
                amount: item.amount,
                identified: item.identified,
            },
        );
    }
}
