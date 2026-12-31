use lifthrasir_runtime::effects::overlays::{
    AnimationPaused, BodyStateTint, FrozenOverlay, Opt3Tint, SleepOverlay, despawn_frozen_overlay,
    despawn_sleep_overlay, multiply_colors, spawn_frozen_overlay, spawn_sleep_overlay,
};

#[cfg(test)]
const FROZEN_OVERLAY_PARTS: usize = 25;

use std::collections::HashMap;

use bevy::prelude::*;
use net_contract::events::{StatusEffectChanged, UnitEntered, UnitStateChanged};

use super::assumptio::Assumptio;
use super::mirror_image::MirrorImage;
use crate::domain::entities::character::components::core::UnionFlight;
use crate::domain::entities::registry::EntityRegistry;
use lifthrasir_assets::catalogs::effect::EffectCatalog;
use lifthrasir_runtime::effects::EffectAnchor;
use lifthrasir_runtime::effects::playback::spawn_effect;
use lifthrasir_runtime::effects::{descriptor_tint, load_effect};
use lifthrasir_runtime::rendering::billboard::SharedSpriteQuad;

/// aesir `OPT1_*` body-state wire ids (`Aesir.ZoneServer.Mmo.Opt1`, the rAthena
/// `e_sc_opt1` table). Single-valued: `UnitStateChanged.body_state` carries at
/// most one of these. Stone Curse's server-side wait phase still reports
/// `:stone`, so both petrify ids render identically.
const OPT1_STONE: u32 = 1;
const OPT1_FREEZE: u32 = 2;
const OPT1_SLEEP: u32 = 4;
const OPT1_STONEWAIT: u32 = 6;

/// Frozen-solid tint (ice blue), multiplied into every sprite layer material.
const ICE_BLUE: Color = Color::srgb(0.5, 0.75, 1.0);
/// Petrified tint (stone gray).
const STONE_GRAY: Color = Color::srgb(0.5, 0.5, 0.5);

/// Latest `body_state` for units whose entity has not registered yet, keyed by
/// unit_id. On map load the local player gets a self-directed `UnitStateChange`
/// that can arrive before its entity registers in `EntityRegistry`; without this
/// a frozen local player would render unfrozen. Retried every frame until the
/// unit resolves. Latest value wins, so a freeze-then-clear pair collapses
/// correctly. Mirrors `PendingStatusParams`.
#[derive(Resource, Default)]
pub struct PendingBodyStates(HashMap<u32, u32>);

/// Maps a body-state wire id to its tint, or `None` for states with no visual
/// (0/none, stun, sleep, ...).
fn body_state_tint(body_state: u32) -> Option<Color> {
    match body_state {
        OPT1_FREEZE => Some(ICE_BLUE),
        OPT1_STONE | OPT1_STONEWAIT => Some(STONE_GRAY),
        _ => None,
    }
}

/// Reconciles a unit's freeze/stone visuals with its current `body_state`:
/// insert tint + animation pause when a petrify/freeze pose is active, remove
/// both otherwise. Consumes both channels that carry `body_state` — live
/// `UnitStateChanged` toggles and the spawn-time `UnitEntered` for units that
/// enter view already frozen (no follow-up state change arrives in that case) —
/// so it is ordered after entity spawning to resolve the entered unit.
#[allow(clippy::too_many_arguments)]
pub fn body_state_visuals(
    time: Res<Time>,
    mut state_changes: MessageReader<UnitStateChanged>,
    mut entered: MessageReader<UnitEntered>,
    registry: Res<EntityRegistry>,
    mut pending: ResMut<PendingBodyStates>,
    mut commands: Commands,
    asset_server: Res<AssetServer>,
    shared_quad: Res<SharedSpriteQuad>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    children_query: Query<&Children>,
    frozen_overlays: Query<Entity, With<FrozenOverlay>>,
    sleep_overlays: Query<Entity, With<SleepOverlay>>,
) {
    let at_ms = (time.elapsed_secs() * 1000.0) as u32;

    for event in state_changes.read() {
        let Some(entity) = registry.get_entity(event.unit_id) else {
            pending.0.insert(event.unit_id, event.body_state);
            continue;
        };
        apply_body_state(
            &mut commands,
            entity,
            event.body_state,
            at_ms,
            &asset_server,
            &shared_quad,
            &mut materials,
            &children_query,
            &frozen_overlays,
            &sleep_overlays,
        );
    }

    for event in entered.read() {
        let Some(entity) = registry.get_entity(event.gid) else {
            continue;
        };
        apply_body_state(
            &mut commands,
            entity,
            event.body_state,
            at_ms,
            &asset_server,
            &shared_quad,
            &mut materials,
            &children_query,
            &frozen_overlays,
            &sleep_overlays,
        );
    }

    pending.0.retain(|&unit_id, &mut body_state| {
        let Some(entity) = registry.get_entity(unit_id) else {
            return true;
        };
        apply_body_state(
            &mut commands,
            entity,
            body_state,
            at_ms,
            &asset_server,
            &shared_quad,
            &mut materials,
            &children_query,
            &frozen_overlays,
            &sleep_overlays,
        );
        false
    });
}

#[allow(clippy::too_many_arguments)]
fn apply_body_state(
    commands: &mut Commands,
    entity: Entity,
    body_state: u32,
    at_ms: u32,
    asset_server: &AssetServer,
    shared_quad: &SharedSpriteQuad,
    materials: &mut Assets<StandardMaterial>,
    children_query: &Query<&Children>,
    frozen_overlays: &Query<Entity, With<FrozenOverlay>>,
    sleep_overlays: &Query<Entity, With<SleepOverlay>>,
) {
    if body_state == OPT1_SLEEP {
        spawn_sleep_overlay(
            commands,
            entity,
            asset_server,
            children_query,
            sleep_overlays,
        );
    } else {
        despawn_sleep_overlay(commands, entity, children_query, sleep_overlays);
    }

    let Some(color) = body_state_tint(body_state) else {
        commands
            .entity(entity)
            .remove::<(BodyStateTint, AnimationPaused)>();
        despawn_frozen_overlay(commands, entity, children_query, frozen_overlays);
        return;
    };

    commands
        .entity(entity)
        .insert((BodyStateTint(color), AnimationPaused { at_ms }));
    if body_state == OPT1_FREEZE {
        spawn_frozen_overlay(
            commands,
            entity,
            shared_quad,
            materials,
            children_query,
            frozen_overlays,
        );
        return;
    }

    despawn_frozen_overlay(commands, entity, children_query, frozen_overlays);
}

/// aesir `OPT3_*` (`virtue`) sprite-recolor bits (`Aesir.ZoneServer.Mmo.Opt3`,
/// the rAthena `e_sc_opt3` table). Unlike `body_state`/opt1 this is a *bitmask*:
/// `UnitStateChanged.virtue` is the bitwise-OR of every active opt3 status on the
/// unit, so more than one bit can be set at once. Several statuses also share a
/// bit: Quicken covers Two-Hand, One-Hand and Spear Quicken, Overthrust covers
/// Maximum Power Thrust and Eswoo, and Energy Coat covers Eske. Aura Blade (64)
/// and the other unhandled bits carry no tint here.
const OPT3_QUICKEN: u32 = 1;
const OPT3_OVERTHRUST: u32 = 2;
const OPT3_ENERGYCOAT: u32 = 4;
const OPT3_EXPLOSIONSPIRITS: u32 = 8;
const OPT3_STEELBODY: u32 = 16;
const OPT3_BLADESTOP: u32 = 32;
const OPT3_BERSERK: u32 = 128;
const OPT3_MARIONETTE: u32 = 1024;
const OPT3_ASSUMPTIO: u32 = 0x0800;
const OPT3_WARM: u32 = 0x1000;
const OPT3_BUNSIN: u32 = 0x4000;
const OPT3_KAITE: u32 = 0x2000;
const OPT3_SOULLINK: u32 = 0x8000;
const OPT3_UNDEAD: u32 = 0x1_0000;
const EFST_ENERGYCOAT: u32 = 31;
const EFST_SPEARQUICKEN: u32 = 68;
const EFST_SOULLINK: u32 = 149;
const EFST_KAITE: u32 = 153;
const EFST_SWOO: u32 = 154;
const EFST_SG_SUN_WARM: u32 = 165;

/// Persistent aura bits also carried by unit snapshots.
#[derive(Component)]
pub(crate) struct VirtueAuras(u32);

/// Preserve the server's display size across Eswoo refreshes.
#[derive(Component)]
struct BeforeEswoo(Vec3);

/// Blue-violet tint shared by Mirror Image and Energy Coat.
const BUNSIN_VIOLET: Color = Color::srgb(0.5, 0.5, 0.85);

/// Red flush shared by Fury, Berserk and Warmth.
const FURY_RED: Color = Color::srgb(1.0, 0.5, 0.42);
/// Mental Strength (Steel Body) tint: the iconic golden metal body.
const STEEL_GOLD: Color = Color::srgb(1.0, 0.8, 0.28);

/// Latest `virtue` bitmask for units whose entity has not registered yet, keyed
/// by unit_id. Mirrors [`PendingBodyStates`] for the opt3 channel: the spawn-time
/// self-sync can arrive before the entity registers.
#[derive(Resource, Default)]
pub struct PendingVirtues(HashMap<u32, u32>);

/// Folds an opt3 (`virtue`) bitmask into a single sprite tint by multiplying the
/// tint of every recognised bit, or `None` when no tint-bearing bit is set (e.g.
/// Aura Blade alone). Fury (8) + Steel Body (16) yields red × gold.
fn virtue_tint(virtue: u32) -> Option<Color> {
    [
        (OPT3_QUICKEN, Color::srgb(1.0, 1.0, 0.0)),
        (OPT3_OVERTHRUST, Color::srgb(1.0, 0.75, 0.75)),
        (OPT3_EXPLOSIONSPIRITS, FURY_RED),
        (OPT3_STEELBODY, STEEL_GOLD),
        (OPT3_BERSERK, FURY_RED),
        (OPT3_WARM, FURY_RED),
        (OPT3_BLADESTOP, Color::srgb(0.25, 0.25, 0.25)),
        (OPT3_MARIONETTE, Color::srgb(1.0, 0.34, 0.71)),
        (OPT3_BUNSIN | OPT3_ENERGYCOAT, BUNSIN_VIOLET),
        (OPT3_UNDEAD, Color::srgb(0.65, 0.78, 0.66)),
    ]
    .into_iter()
    .filter(|(bits, _)| virtue & bits != 0)
    .fold(None, |acc, (_, color)| {
        Some(acc.map_or(color, |a| multiply_colors(a, color)))
    })
}

/// Reconciles a unit's opt3 (`virtue`) sprite recolour with its current bitmask:
/// insert [`Opt3Tint`] with the combined tint of the active bits, remove it when
/// none apply. Consumes both channels carrying `virtue` — live `UnitStateChanged`
/// toggles and the spawn-time `UnitEntered` for units that enter view already
/// buffed — so it is ordered after entity spawning, mirroring [`body_state_visuals`].
pub fn virtue_visuals(
    mut state_changes: MessageReader<UnitStateChanged>,
    mut entered: MessageReader<UnitEntered>,
    registry: Res<EntityRegistry>,
    mut left: MessageReader<net_contract::events::UnitLeft>,
    mut pending: ResMut<PendingVirtues>,
    mut commands: Commands,
) {
    // A spawn snapshot must not overwrite a newer live change during registration.
    for event in entered.read() {
        pending.0.entry(event.gid).or_insert(event.virtue);
    }
    for event in state_changes.read() {
        pending.0.insert(event.unit_id, event.virtue);
    }
    for event in left.read() {
        pending.0.remove(&event.gid);
    }

    pending.0.retain(|&unit_id, &mut virtue| {
        let Some(entity) = registry.get_entity(unit_id) else {
            return true;
        };
        apply_virtue(&mut commands, entity, virtue);
        false
    });
}

fn apply_virtue(commands: &mut Commands, entity: Entity, virtue: u32) {
    commands.entity(entity).insert(VirtueAuras(virtue));
    if virtue & OPT3_ASSUMPTIO != 0 {
        commands.entity(entity).insert_if_new(Assumptio);
    } else {
        commands.entity(entity).remove::<Assumptio>();
    }
    if virtue & OPT3_BUNSIN != 0 {
        commands
            .entity(entity)
            .insert_if_new(MirrorImage::default());
    } else {
        commands.entity(entity).remove::<MirrorImage>();
    }

    set_opt3_tint(commands, entity, virtue_tint(virtue));
}

fn set_opt3_tint(commands: &mut Commands, entity: Entity, tint: Option<Color>) {
    match tint {
        Some(color) => {
            commands.entity(entity).insert(Opt3Tint(color));
        }
        None => {
            commands.entity(entity).remove::<Opt3Tint>();
        }
    }
}

/// aesir `e_option` (`OPTION_*`) sprite effect-state bit for Sight
/// (`Aesir.ZoneServer.Mmo.Option`, `:sight => 1`; MG_SIGHT's `option: :sight`
/// applies `SC_SIGHT` with this bit). Matches rAthena `OPTION_SIGHT`.
const OPTION_SIGHT: u32 = 1;

/// aesir `e_option` bit for Ruwach (`:ruwach => 8192`; AL_RUWACH applies
/// `SC_RUWACH` with this bit). Matches rAthena `OPTION_RUWACH`.
const OPTION_RUWACH: u32 = 0x2000;
const OPTION_FLYING: u32 = 0x8000;

use bevy::ecs::system::SystemParam;
use lifthrasir_runtime::effects::overlays::{RuwachOrbit, SightOrbit};

/// Latest `effect_state` for units whose entity has not registered yet, keyed
/// by unit_id. Same shape and rationale as [`PendingBodyStates`].
#[derive(Resource, Default)]
pub struct PendingEffectStates(HashMap<u32, u32>);

/// The orbit anchors driven by option bits, plus unit transforms to start them.
#[derive(SystemParam)]
pub struct OptionOrbits<'w, 's> {
    transforms: Query<'w, 's, &'static Transform>,
    sight: Query<'w, 's, (Entity, &'static SightOrbit)>,
    ruwach: Query<'w, 's, (Entity, &'static RuwachOrbit)>,
}

/// Reconciles Union flight and the Sight and Ruwach orbits with the current
/// `effect_state`: spawns an orbit anchor when its option bit is set and none
/// exists yet, despawns it when the bit clears. Consumes both channels that
/// carry `effect_state` — live `UnitStateChanged` toggles and the spawn-time
/// `UnitEntered` for units that enter view with the bit already set —
/// mirroring [`body_state_visuals`].
pub fn option_visuals(
    mut state_changes: MessageReader<UnitStateChanged>,
    mut entered: MessageReader<UnitEntered>,
    registry: Res<EntityRegistry>,
    mut pending: ResMut<PendingEffectStates>,
    mut commands: Commands,
    orbits: OptionOrbits,
) {
    for event in state_changes.read() {
        let Some(entity) = registry.get_entity(event.unit_id) else {
            pending.0.insert(event.unit_id, event.effect_state);
            continue;
        };
        apply_option_state(&mut commands, entity, event.effect_state, &orbits);
    }

    for event in entered.read() {
        let Some(entity) = registry.get_entity(event.gid) else {
            continue;
        };
        apply_option_state(&mut commands, entity, event.effect_state, &orbits);
    }

    pending.0.retain(|&unit_id, &mut effect_state| {
        let Some(entity) = registry.get_entity(unit_id) else {
            return true;
        };
        apply_option_state(&mut commands, entity, effect_state, &orbits);
        false
    });
}

fn apply_option_state(
    commands: &mut Commands,
    entity: Entity,
    effect_state: u32,
    orbits: &OptionOrbits,
) {
    if effect_state & OPTION_FLYING != 0 {
        commands.entity(entity).insert(UnionFlight);
    } else {
        commands.entity(entity).remove::<UnionFlight>();
    }

    // Start at the unit so the first frame never flashes at the origin.
    let start = orbits
        .transforms
        .get(entity)
        .map(|t| t.translation)
        .unwrap_or_default();
    let sight = orbits
        .sight
        .iter()
        .find(|(_, orbit)| orbit.unit == entity)
        .map(|(orbit_entity, _)| orbit_entity);
    let ruwach = orbits
        .ruwach
        .iter()
        .find(|(_, orbit)| orbit.unit == entity)
        .map(|(orbit_entity, _)| orbit_entity);

    reconcile_orbit(
        commands,
        effect_state & OPTION_SIGHT != 0,
        sight,
        (
            SightOrbit { unit: entity },
            Transform::from_translation(start),
        ),
    );
    reconcile_orbit(
        commands,
        effect_state & OPTION_RUWACH != 0,
        ruwach,
        (
            RuwachOrbit { unit: entity },
            Transform::from_translation(start),
        ),
    );
}

/// Spawns `orbit` when `on` and no anchor exists; despawns `existing` when off.
fn reconcile_orbit(
    commands: &mut Commands,
    on: bool,
    existing: Option<Entity>,
    orbit: impl Bundle,
) {
    match (on, existing) {
        (true, None) => {
            commands.spawn((orbit, Visibility::default()));
        }
        (false, Some(orbit_entity)) => {
            commands.entity(orbit_entity).despawn();
        }
        _ => {}
    }
}

/// Marks a status-driven aura effect spawned as a child of the unit it
/// belongs to, tagged with the EFST that owns it so [`efst_auras`] can find
/// and despawn the right child on `on=false`.
#[derive(Component, Debug, Clone, Copy)]
pub struct StatusAura {
    pub efst: u32,
}

/// Unit status, display size and attached effects used to reconcile status changes.
#[derive(SystemParam)]
pub struct AuraUnits<'w, 's> {
    children: Query<'w, 's, &'static Children>,
    auras: Query<'w, 's, &'static StatusAura>,
    virtues: Query<'w, 's, (Entity, &'static VirtueAuras), Changed<VirtueAuras>>,
    scales: Query<'w, 's, (&'static mut Transform, Option<&'static BeforeEswoo>)>,
}

/// Attaches/detaches an `efsts`-mapped repeating STR as a child
/// of the unit named by `StatusEffectChanged.unit_id`. Most EFSTs have no
/// catalog entry (only auras like Energy Coat do), so a catalog miss is a
/// silent no-op, not a warning — the sparse catalog is by design.
///
/// A `unit_id` that has not registered yet on `on=true` is warned and
/// skipped rather than buffered: unlike Sight (a single bit reapplied from
/// `UnitEntered` at spawn), an aura can be one of many concurrent EFSTs per
/// unit, so a correct buffer would need a per-efst map — not worth it for a
/// window that only matters if the aura's `StatusEffectChanged` races ahead
/// of the unit's own spawn packet. `on=false` for an unresolved unit is a
/// silent no-op: there is nothing to despawn.
pub fn efst_auras(
    mut events: MessageReader<StatusEffectChanged>,
    registry: Res<EntityRegistry>,
    catalog: Option<Res<EffectCatalog>>,
    asset_server: Res<AssetServer>,
    mut commands: Commands,
    mut units: AuraUnits,
    mut changes: Local<HashMap<(Entity, u32), bool>>,
) {
    // A snapshot and an icon update can arrive together, before child commands flush.
    for (entity, virtue) in &units.virtues {
        changes.insert((entity, EFST_SOULLINK), virtue.0 & OPT3_SOULLINK != 0);
        changes.insert((entity, EFST_KAITE), virtue.0 & OPT3_KAITE != 0);
        changes.insert((entity, EFST_SG_SUN_WARM), virtue.0 & OPT3_WARM != 0);
    }
    for event in events.read() {
        let Some(entity) = registry.get_entity(event.unit_id) else {
            if event.on {
                warn!(
                    "StatusEffectChanged(efst {}, on) for unresolved unit {}; aura skipped",
                    event.efst, event.unit_id
                );
            }
            continue;
        };

        changes.insert((entity, event.efst), event.on);
    }

    for ((entity, efst), on) in changes.drain() {
        // Eswoo shares OPT3_OVERTHRUST with unrelated skills. Only its EFST identifies it.
        if efst == EFST_SWOO {
            let Ok((mut transform, original)) = units.scales.get_mut(entity) else {
                continue;
            };
            match (on, original) {
                (true, None) => {
                    commands.entity(entity).insert(BeforeEswoo(transform.scale));
                    transform.scale *= 0.5;
                }
                (false, Some(original)) => {
                    transform.scale = original.0;
                    commands.entity(entity).remove::<BeforeEswoo>();
                }
                _ => {}
            }
            continue;
        }

        let existing_child = units.children.get(entity).ok().and_then(|children| {
            children
                .iter()
                .find(|child| units.auras.get(*child).is_ok_and(|aura| aura.efst == efst))
        });

        if !on {
            if let Some(child) = existing_child {
                commands.entity(child).despawn();
            }
            continue;
        }

        if existing_child.is_some() {
            continue;
        }

        let Some(descriptor) = catalog.as_deref().and_then(|c| c.efst(efst)) else {
            continue;
        };
        let Some(handle) = load_effect(&asset_server, descriptor) else {
            continue;
        };
        let effect = spawn_effect(
            &mut commands,
            handle,
            EffectAnchor::Position(Vec3::ZERO),
            descriptor.repeating,
            descriptor_tint(descriptor),
            None,
        );
        commands
            .entity(effect)
            .insert((StatusAura { efst }, ChildOf(entity)));
    }
}

/// Removes the tint of a virtue bit whose status aura is attached, so one buff
/// never shows twice. A bit held without its aura (the sword Quickens, Eske, or
/// a status message that never arrived) keeps its tint.
pub(crate) fn drop_aura_tints(
    units: Query<(Entity, &VirtueAuras, Option<&Children>, Option<&Opt3Tint>)>,
    auras: Query<&StatusAura>,
    mut commands: Commands,
) {
    for (unit, virtue, children, current) in &units {
        if virtue.0 & (OPT3_QUICKEN | OPT3_ENERGYCOAT) == 0 {
            continue;
        }
        let covered = children
            .into_iter()
            .flatten()
            .filter_map(|child| auras.get(*child).ok())
            .fold(0, |bits, aura| match aura.efst {
                EFST_SPEARQUICKEN => bits | OPT3_QUICKEN,
                EFST_ENERGYCOAT => bits | OPT3_ENERGYCOAT,
                _ => bits,
            });
        let tint = virtue_tint(virtue.0 & !covered);
        if tint != current.map(|tint| tint.0) {
            set_opt3_tint(&mut commands, unit, tint);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use lifthrasir_runtime::effects::ActiveEffect;

    fn app() -> App {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, bevy::asset::AssetPlugin::default()))
            .add_message::<UnitStateChanged>()
            .add_message::<UnitEntered>()
            .init_resource::<EntityRegistry>()
            .init_resource::<PendingBodyStates>()
            .add_message::<net_contract::events::UnitLeft>()
            .init_resource::<PendingVirtues>()
            .init_asset::<Mesh>()
            .init_asset::<StandardMaterial>()
            .init_asset::<lifthrasir_assets::effects::asset::LoadedEffectAsset>()
            .add_systems(Update, (body_state_visuals, virtue_visuals));

        let mesh = app
            .world_mut()
            .resource_mut::<Assets<Mesh>>()
            .add(lifthrasir_runtime::rendering::billboard::create_sprite_quad_mesh());
        app.insert_resource(SharedSpriteQuad { mesh });
        app
    }

    fn frozen_overlay_parts(app: &mut App, unit: Entity) -> usize {
        app.world()
            .get::<Children>(unit)
            .map(|children| {
                children
                    .iter()
                    .filter(|child| app.world().get::<FrozenOverlay>(*child).is_some())
                    .count()
            })
            .unwrap_or(0)
    }

    fn sleep_overlays(app: &mut App, unit: Entity) -> usize {
        app.world()
            .get::<Children>(unit)
            .map(|children| {
                children
                    .iter()
                    .filter(|child| app.world().get::<SleepOverlay>(*child).is_some())
                    .count()
            })
            .unwrap_or(0)
    }

    fn register(app: &mut App, gid: u32, entity: Entity) {
        app.world_mut()
            .resource_mut::<EntityRegistry>()
            .register_entity(gid, entity);
    }

    fn emit_state(app: &mut App, unit_id: u32, body_state: u32) {
        app.world_mut()
            .resource_mut::<Messages<UnitStateChanged>>()
            .write(UnitStateChanged {
                unit_id,
                body_state,
                health_state: 0,
                effect_state: 0,
                virtue: 0,
            });
        app.update();
    }

    fn entered_stub() -> UnitEntered {
        UnitEntered {
            gid: 0,
            aid: 0,
            object_type: 0,
            job: 0,
            x: 0,
            y: 0,
            dir: 0,
            speed: 0,
            hp: 0,
            max_hp: 0,
            clevel: 0,
            body_state: 0,
            health_state: 0,
            effect_state: 0,
            virtue: 0,
            spirit_sphere_count: 0,
            head: 0,
            weapon: 0,
            shield: 0,
            accessory: 0,
            accessory2: 0,
            accessory3: 0,
            head_palette: 0,
            body_palette: 0,
            head_dir: 0,
            robe: 0,
            guild_id: 0,
            guild_name: String::new(),
            emblem_id: 0,
            sex: 0,
            is_boss: false,
            aggressive: false,
            sitting: false,
            name: String::new(),
            display_size: 0,
            moving: false,
            dst_x: 0,
            dst_y: 0,
            move_start_time: 0,
        }
    }

    fn emit_entered(app: &mut App, gid: u32, body_state: u32) {
        app.world_mut()
            .resource_mut::<Messages<UnitEntered>>()
            .write(UnitEntered {
                gid,
                body_state,
                ..entered_stub()
            });
        app.update();
    }

    #[test]
    fn freeze_inserts_tint_and_pause() {
        let mut app = app();
        let unit = app.world_mut().spawn_empty().id();
        register(&mut app, 7, unit);

        emit_state(&mut app, 7, OPT1_FREEZE);

        let tint = app.world().get::<BodyStateTint>(unit);
        assert_eq!(tint, Some(&BodyStateTint(ICE_BLUE)));
        assert!(app.world().get::<AnimationPaused>(unit).is_some());
    }

    #[test]
    fn sleep_attaches_one_overlay() {
        let mut app = app();
        let unit = app.world_mut().spawn_empty().id();
        register(&mut app, 7, unit);

        emit_state(&mut app, 7, OPT1_SLEEP);

        assert_eq!(sleep_overlays(&mut app, unit), 1);
        let child = app
            .world()
            .get::<Children>(unit)
            .unwrap()
            .iter()
            .find(|child| app.world().get::<SleepOverlay>(*child).is_some())
            .unwrap();
        let effect = app
            .world()
            .get::<lifthrasir_runtime::effects::ActiveEffect>(child)
            .unwrap();
        assert!(effect.repeating);
        assert_eq!(
            app.world()
                .resource::<AssetServer>()
                .get_path(effect.effect.id())
                .unwrap()
                .to_string(),
            "ro://data/texture/effect/sleep.str"
        );
    }

    #[test]
    fn clearing_sleep_removes_overlay() {
        let mut app = app();
        let unit = app.world_mut().spawn_empty().id();
        register(&mut app, 7, unit);

        emit_state(&mut app, 7, OPT1_SLEEP);
        assert_eq!(sleep_overlays(&mut app, unit), 1);

        emit_state(&mut app, 7, 0);
        assert_eq!(sleep_overlays(&mut app, unit), 0);
    }

    #[test]
    fn sleep_does_not_tint_or_pause_animation() {
        let mut app = app();
        let unit = app.world_mut().spawn_empty().id();
        register(&mut app, 7, unit);

        emit_state(&mut app, 7, OPT1_SLEEP);

        assert!(app.world().get::<BodyStateTint>(unit).is_none());
        assert!(app.world().get::<AnimationPaused>(unit).is_none());
    }

    #[test]
    fn stone_inserts_gray_tint() {
        let mut app = app();
        let unit = app.world_mut().spawn_empty().id();
        register(&mut app, 7, unit);

        emit_state(&mut app, 7, OPT1_STONE);

        assert_eq!(
            app.world().get::<BodyStateTint>(unit),
            Some(&BodyStateTint(STONE_GRAY))
        );
    }

    #[test]
    fn stonewait_inserts_gray_tint() {
        let mut app = app();
        let unit = app.world_mut().spawn_empty().id();
        register(&mut app, 7, unit);

        emit_state(&mut app, 7, OPT1_STONEWAIT);

        assert_eq!(
            app.world().get::<BodyStateTint>(unit),
            Some(&BodyStateTint(STONE_GRAY))
        );
    }

    #[test]
    fn clearing_body_state_removes_both() {
        let mut app = app();
        let unit = app.world_mut().spawn_empty().id();
        register(&mut app, 7, unit);

        emit_state(&mut app, 7, OPT1_FREEZE);
        assert!(app.world().get::<BodyStateTint>(unit).is_some());

        emit_state(&mut app, 7, 0);
        assert!(app.world().get::<BodyStateTint>(unit).is_none());
        assert!(app.world().get::<AnimationPaused>(unit).is_none());
    }

    fn emit_virtue(app: &mut App, unit_id: u32, virtue: u32) {
        app.world_mut()
            .resource_mut::<Messages<UnitStateChanged>>()
            .write(UnitStateChanged {
                unit_id,
                body_state: 0,
                health_state: 0,
                effect_state: 0,
                virtue,
            });
        app.update();
    }

    #[test]
    fn assumptio_follows_late_sprite_layers_and_clears_with_the_bit() {
        use crate::domain::effects::assumptio::sync_assumptio;
        use lifthrasir_runtime::actors::sprites::components::RenderLayer;
        use lifthrasir_runtime::rendering::layers::{LAYER_BODY, LAYER_SHADOW};

        let mut app = app();
        app.add_systems(Update, sync_assumptio.after(virtue_visuals));
        let unit = app.world_mut().spawn_empty().id();
        register(&mut app, 7, unit);
        app.world_mut().write_message(UnitEntered {
            gid: 7,
            virtue: 2048,
            ..entered_stub()
        });
        app.update();

        let world = app.world_mut();
        let source = world
            .resource_mut::<Assets<StandardMaterial>>()
            .add(StandardMaterial {
                base_color_texture: Some(Handle::default()),
                ..default()
            });
        let [body, shadow] = [LAYER_BODY, LAYER_SHADOW].map(|layer| {
            world
                .spawn((
                    ChildOf(unit),
                    RenderLayer::body(Handle::default(), layer, vec![]),
                    Mesh3d::default(),
                    MeshMaterial3d(source.clone()),
                ))
                .id()
        });
        app.update();
        let world = app.world_mut();
        assert!(world.get::<Children>(shadow).is_none());
        let halo = world.get::<Children>(body).expect("body halo")[0];
        assert_eq!(
            world.get::<Transform>(halo).unwrap().scale,
            Vec3::splat(1.15)
        );
        let handle = world
            .get::<MeshMaterial3d<StandardMaterial>>(halo)
            .unwrap()
            .0
            .clone();
        world.init_resource::<Assets<Image>>();
        let next = world.resource_mut::<Assets<Image>>().add(Image::default());
        world
            .resource_mut::<Assets<StandardMaterial>>()
            .get_mut(&source)
            .unwrap()
            .base_color_texture = Some(next.clone());
        emit_virtue(&mut app, 7, 2048 | OPT3_STEELBODY);
        let world = app.world();
        assert_eq!(world.get::<Children>(body).unwrap().len(), 1);
        let copy = world
            .resource::<Assets<StandardMaterial>>()
            .get(&handle)
            .unwrap();
        assert_eq!(copy.base_color_texture, Some(next));
        assert_eq!(copy.base_color.alpha(), 0.6);
        assert!(copy.depth_bias < 0.0);
        emit_virtue(&mut app, 7, OPT3_STEELBODY);
        assert!(app.world().get_entity(halo).is_err());
    }

    #[test]
    fn mirror_image_tints_from_spawn_until_the_status_clears() {
        let mut app = app();
        let unit = app.world_mut().spawn_empty().id();
        register(&mut app, 7, unit);
        app.world_mut().write_message(UnitEntered {
            gid: 7,
            virtue: 0x4000,
            ..entered_stub()
        });
        app.update();

        assert_eq!(
            app.world().get::<Opt3Tint>(unit),
            Some(&Opt3Tint(Color::srgb(0.5, 0.5, 0.85)))
        );
        assert!(app.world().get::<MirrorImage>(unit).is_some());

        emit_virtue(&mut app, 7, OPT3_STEELBODY);
        assert!(app.world().get::<MirrorImage>(unit).is_none());
        assert_eq!(
            app.world().get::<Opt3Tint>(unit),
            Some(&Opt3Tint(STEEL_GOLD))
        );
    }

    #[test]
    fn undead_tint_survives_registration_but_yields_to_a_live_clear() {
        let mut app = app();
        let unit = app.world_mut().spawn_empty().id();
        app.world_mut().write_message(UnitEntered {
            gid: 7,
            virtue: 65_536,
            ..entered_stub()
        });
        app.update();
        register(&mut app, 7, unit);
        app.update();
        assert_eq!(
            app.world().get::<Opt3Tint>(unit),
            Some(&Opt3Tint(Color::srgb(0.65, 0.78, 0.66)))
        );

        app.world_mut().write_message(UnitEntered {
            gid: 7,
            virtue: 65_536,
            ..entered_stub()
        });
        emit_virtue(&mut app, 7, OPT3_STEELBODY);
        assert_eq!(
            app.world().get::<Opt3Tint>(unit),
            Some(&Opt3Tint(STEEL_GOLD))
        );
    }

    #[test]
    fn fury_inserts_red_tint() {
        let mut app = app();
        let unit = app.world_mut().spawn_empty().id();
        register(&mut app, 7, unit);

        emit_virtue(&mut app, 7, OPT3_EXPLOSIONSPIRITS);

        assert_eq!(app.world().get::<Opt3Tint>(unit), Some(&Opt3Tint(FURY_RED)));
    }

    #[test]
    fn steel_body_inserts_gold_tint() {
        let mut app = app();
        let unit = app.world_mut().spawn_empty().id();
        register(&mut app, 7, unit);

        emit_virtue(&mut app, 7, OPT3_STEELBODY);

        assert_eq!(
            app.world().get::<Opt3Tint>(unit),
            Some(&Opt3Tint(STEEL_GOLD))
        );
    }

    #[test]
    fn blade_stop_alone_darkens_the_body() {
        let mut app = app();
        let unit = app.world_mut().spawn_empty().id();
        register(&mut app, 7, unit);

        emit_virtue(&mut app, 7, 32);

        assert_eq!(
            app.world().get::<Opt3Tint>(unit),
            Some(&Opt3Tint(Color::srgb(0.25, 0.25, 0.25)))
        );
    }

    #[test]
    fn buff_tints_follow_spawn_refresh_and_removal() {
        for (virtue, tint) in [
            (1, Color::srgb(1.0, 1.0, 0.0)),
            (2, Color::srgb(1.0, 0.75, 0.75)),
            (4, Color::srgb(0.5, 0.5, 0.85)),
            (1024, Color::srgb(1.0, 0.34, 0.71)),
        ] {
            let mut app = app();
            let unit = app.world_mut().spawn_empty().id();
            register(&mut app, 7, unit);
            app.world_mut().write_message(UnitEntered {
                gid: 7,
                virtue,
                ..entered_stub()
            });
            app.update();
            assert_eq!(
                app.world().get::<Opt3Tint>(unit),
                Some(&Opt3Tint(tint)),
                "{virtue} at spawn"
            );
            emit_virtue(&mut app, 7, virtue);
            assert_eq!(
                app.world().get::<Opt3Tint>(unit),
                Some(&Opt3Tint(tint)),
                "{virtue} refreshed"
            );
            emit_virtue(&mut app, 7, 0);
            assert!(
                app.world().get::<Opt3Tint>(unit).is_none(),
                "{virtue} removed"
            );
        }
    }

    #[test]
    fn overlapping_buff_tints_combine_and_clear_independently() {
        let mut app = app();
        let unit = app.world_mut().spawn_empty().id();
        register(&mut app, 7, unit);

        // Quicken, Overthrust and Aura Blade, which draws nothing. Mirror Image and
        // Energy Coat share one tint.
        for (virtue, tint) in [
            (4 | 0x4000, Some(Color::srgb(0.5, 0.5, 0.85))),
            (1 | 2 | 64, Some(Color::srgb(1.0, 0.75, 0.0))),
            (2 | 64, Some(Color::srgb(1.0, 0.75, 0.75))),
            (64, None),
        ] {
            emit_virtue(&mut app, 7, virtue);
            assert_eq!(
                app.world().get::<Opt3Tint>(unit).copied(),
                tint.map(Opt3Tint),
                "{virtue}"
            );
        }
    }

    #[test]
    fn fury_and_steel_body_combine_multiplicatively() {
        let mut app = app();
        let unit = app.world_mut().spawn_empty().id();
        register(&mut app, 7, unit);

        // Bitmask OR of Fury (8) + Steel Body (16) = 24.
        emit_virtue(&mut app, 7, OPT3_EXPLOSIONSPIRITS | OPT3_STEELBODY);

        assert_eq!(
            app.world().get::<Opt3Tint>(unit),
            Some(&Opt3Tint(multiply_colors(FURY_RED, STEEL_GOLD)))
        );
    }

    #[test]
    fn clearing_virtue_removes_tint() {
        let mut app = app();
        let unit = app.world_mut().spawn_empty().id();
        register(&mut app, 7, unit);

        emit_virtue(&mut app, 7, OPT3_STEELBODY);
        assert!(app.world().get::<Opt3Tint>(unit).is_some());

        emit_virtue(&mut app, 7, 0);
        assert!(app.world().get::<Opt3Tint>(unit).is_none());
    }

    #[test]
    fn entered_with_virtue_tints_spawn_time() {
        let mut app = app();
        let unit = app.world_mut().spawn_empty().id();
        register(&mut app, 7, unit);

        // A unit that walks into view already under Steel Body carries opt3 on
        // its spawn packet, so the tint applies without a follow-up state change.
        app.world_mut()
            .resource_mut::<Messages<UnitEntered>>()
            .write(UnitEntered {
                gid: 7,
                virtue: OPT3_STEELBODY,
                ..entered_stub()
            });
        app.update();

        assert_eq!(
            app.world().get::<Opt3Tint>(unit),
            Some(&Opt3Tint(STEEL_GOLD))
        );
    }

    #[test]
    fn virtue_before_registration_is_buffered_then_applied() {
        let mut app = app();
        let unit = app.world_mut().spawn_empty().id();

        // opt3 arrives before the entity registers (map-load self-sync race).
        emit_virtue(&mut app, 7, OPT3_STEELBODY);
        register(&mut app, 7, unit);
        app.update();

        assert_eq!(
            app.world().get::<Opt3Tint>(unit),
            Some(&Opt3Tint(STEEL_GOLD))
        );
    }

    #[test]
    fn virtue_tint_folds_only_recognised_bits() {
        assert_eq!(virtue_tint(0), None);
        assert_eq!(virtue_tint(32), Some(Color::srgb(0.25, 0.25, 0.25))); // Blade Stop only.
        assert_eq!(virtue_tint(OPT3_EXPLOSIONSPIRITS), Some(FURY_RED));
        assert_eq!(virtue_tint(OPT3_STEELBODY), Some(STEEL_GOLD));
        // Unknown high bits alongside a known one are ignored.
        assert_eq!(virtue_tint(OPT3_STEELBODY | 512), Some(STEEL_GOLD));
    }

    #[test]
    fn unit_entered_frozen_applies_at_spawn() {
        let mut app = app();
        let unit = app.world_mut().spawn_empty().id();
        register(&mut app, 7, unit);

        emit_entered(&mut app, 7, OPT1_FREEZE);

        assert_eq!(
            app.world().get::<BodyStateTint>(unit),
            Some(&BodyStateTint(ICE_BLUE))
        );
        assert!(app.world().get::<AnimationPaused>(unit).is_some());
    }

    #[test]
    fn unresolved_unit_does_not_touch_other_units() {
        let mut app = app();
        let unit = app.world_mut().spawn_empty().id();
        register(&mut app, 7, unit);

        emit_state(&mut app, 999, OPT1_FREEZE);

        assert!(app.world().get::<BodyStateTint>(unit).is_none());
        assert!(app.world().get::<AnimationPaused>(unit).is_none());
    }

    #[test]
    fn state_before_registration_applies_after_it() {
        let mut app = app();

        // Freeze arrives while the unit's entity has not registered yet (the
        // local-player zone-in race): buffered, not dropped.
        emit_state(&mut app, 7, OPT1_FREEZE);

        let unit = app.world_mut().spawn_empty().id();
        register(&mut app, 7, unit);
        app.update();

        assert_eq!(
            app.world().get::<BodyStateTint>(unit),
            Some(&BodyStateTint(ICE_BLUE))
        );
        assert!(app.world().get::<AnimationPaused>(unit).is_some());
    }

    #[test]
    fn freeze_spawns_ice_overlay_parts() {
        let mut app = app();
        let unit = app.world_mut().spawn_empty().id();
        register(&mut app, 7, unit);

        emit_state(&mut app, 7, OPT1_FREEZE);

        assert_eq!(frozen_overlay_parts(&mut app, unit), FROZEN_OVERLAY_PARTS);
    }

    #[test]
    fn clearing_freeze_despawns_ice_overlay() {
        let mut app = app();
        let unit = app.world_mut().spawn_empty().id();
        register(&mut app, 7, unit);

        emit_state(&mut app, 7, OPT1_FREEZE);
        assert_eq!(frozen_overlay_parts(&mut app, unit), FROZEN_OVERLAY_PARTS);

        emit_state(&mut app, 7, 0);
        assert_eq!(frozen_overlay_parts(&mut app, unit), 0);
    }

    #[test]
    fn stone_spawns_no_ice_overlay() {
        let mut app = app();
        let unit = app.world_mut().spawn_empty().id();
        register(&mut app, 7, unit);

        emit_state(&mut app, 7, OPT1_STONE);

        assert_eq!(frozen_overlay_parts(&mut app, unit), 0);
    }

    #[test]
    fn freeze_sleep_and_stone_transitions_keep_visuals_distinct() {
        let mut app = app();
        let unit = app.world_mut().spawn_empty().id();
        register(&mut app, 7, unit);

        emit_state(&mut app, 7, OPT1_FREEZE);
        assert_eq!(
            app.world().get::<BodyStateTint>(unit),
            Some(&BodyStateTint(ICE_BLUE))
        );
        assert!(app.world().get::<AnimationPaused>(unit).is_some());
        assert_eq!(frozen_overlay_parts(&mut app, unit), FROZEN_OVERLAY_PARTS);
        assert_eq!(sleep_overlays(&mut app, unit), 0);

        emit_state(&mut app, 7, OPT1_SLEEP);
        assert!(app.world().get::<BodyStateTint>(unit).is_none());
        assert!(app.world().get::<AnimationPaused>(unit).is_none());
        assert_eq!(frozen_overlay_parts(&mut app, unit), 0);
        assert_eq!(sleep_overlays(&mut app, unit), 1);

        emit_state(&mut app, 7, OPT1_FREEZE);
        assert_eq!(
            app.world().get::<BodyStateTint>(unit),
            Some(&BodyStateTint(ICE_BLUE))
        );
        assert!(app.world().get::<AnimationPaused>(unit).is_some());
        assert_eq!(frozen_overlay_parts(&mut app, unit), FROZEN_OVERLAY_PARTS);
        assert_eq!(sleep_overlays(&mut app, unit), 0);

        emit_state(&mut app, 7, OPT1_STONE);
        assert_eq!(
            app.world().get::<BodyStateTint>(unit),
            Some(&BodyStateTint(STONE_GRAY))
        );
        assert!(app.world().get::<AnimationPaused>(unit).is_some());
        assert_eq!(frozen_overlay_parts(&mut app, unit), 0);
        assert_eq!(sleep_overlays(&mut app, unit), 0);
    }

    #[test]
    fn freeze_then_stone_removes_overlay_and_grays_tint() {
        let mut app = app();
        let unit = app.world_mut().spawn_empty().id();
        register(&mut app, 7, unit);

        emit_state(&mut app, 7, OPT1_FREEZE);
        assert_eq!(frozen_overlay_parts(&mut app, unit), FROZEN_OVERLAY_PARTS);

        emit_state(&mut app, 7, OPT1_STONE);

        assert_eq!(frozen_overlay_parts(&mut app, unit), 0);
        assert_eq!(
            app.world().get::<BodyStateTint>(unit),
            Some(&BodyStateTint(STONE_GRAY))
        );
    }

    #[test]
    fn repeated_freeze_does_not_stack_overlay() {
        let mut app = app();
        let unit = app.world_mut().spawn_empty().id();
        register(&mut app, 7, unit);

        emit_state(&mut app, 7, OPT1_FREEZE);
        emit_state(&mut app, 7, OPT1_FREEZE);

        assert_eq!(frozen_overlay_parts(&mut app, unit), FROZEN_OVERLAY_PARTS);
    }

    /// `apply_body_state` is called from three places (state changes,
    /// `UnitEntered`, and the pending drain), and a slept unit keeps receiving
    /// `UnitStateChanged` with the same `body_state`, so the spawn guard is
    /// load-bearing rather than decorative.
    #[test]
    fn repeated_sleep_does_not_stack_overlay() {
        let mut app = app();
        let unit = app.world_mut().spawn_empty().id();
        register(&mut app, 7, unit);

        emit_state(&mut app, 7, OPT1_SLEEP);
        emit_state(&mut app, 7, OPT1_SLEEP);

        assert_eq!(sleep_overlays(&mut app, unit), 1);
    }

    fn sight_app() -> App {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, bevy::asset::AssetPlugin::default()))
            .add_message::<UnitStateChanged>()
            .add_message::<UnitEntered>()
            .init_resource::<EntityRegistry>()
            .init_resource::<PendingEffectStates>()
            .init_asset::<Mesh>()
            .init_asset::<StandardMaterial>()
            .add_systems(Update, option_visuals);
        app
    }

    fn emit_effect_state(app: &mut App, unit_id: u32, effect_state: u32) {
        app.world_mut()
            .resource_mut::<Messages<UnitStateChanged>>()
            .write(UnitStateChanged {
                unit_id,
                body_state: 0,
                health_state: 0,
                effect_state,
                virtue: 0,
            });
        app.update();
    }

    fn orbits_for(app: &mut App, unit: Entity) -> Vec<Entity> {
        app.world_mut()
            .query::<(Entity, &SightOrbit)>()
            .iter(app.world())
            .filter(|(_, orbit)| orbit.unit == unit)
            .map(|(entity, _)| entity)
            .collect()
    }

    fn ruwach_orbits_for(app: &mut App, unit: Entity) -> usize {
        app.world_mut()
            .query::<&RuwachOrbit>()
            .iter(app.world())
            .filter(|orbit| orbit.unit == unit)
            .count()
    }

    #[test]
    fn ruwach_bit_toggles_its_own_orbit() {
        let mut app = sight_app();
        let unit = app.world_mut().spawn_empty().id();
        register(&mut app, 7, unit);

        emit_effect_state(&mut app, 7, OPTION_RUWACH);
        assert_eq!(ruwach_orbits_for(&mut app, unit), 1);
        assert!(orbits_for(&mut app, unit).is_empty(), "no sight orbit");

        emit_effect_state(&mut app, 7, OPTION_RUWACH | OPTION_SIGHT);
        assert_eq!(ruwach_orbits_for(&mut app, unit), 1, "no stacking");
        assert_eq!(orbits_for(&mut app, unit).len(), 1);

        emit_effect_state(&mut app, 7, OPTION_SIGHT);
        assert_eq!(ruwach_orbits_for(&mut app, unit), 0);
        assert_eq!(orbits_for(&mut app, unit).len(), 1, "sight survives");
    }

    #[test]
    fn union_flight_follows_the_option_bit_not_the_soul_link_virtue() {
        let mut app = sight_app();
        let unit = app.world_mut().spawn_empty().id();
        register(&mut app, 7, unit);
        app.world_mut().write_message(UnitEntered {
            gid: 7,
            effect_state: 0x8000,
            ..entered_stub()
        });
        app.update();
        assert!(app.world().get::<UnionFlight>(unit).is_some());
        emit_virtue(&mut app, 7, 0x8000);
        assert!(app.world().get::<UnionFlight>(unit).is_none());
    }

    #[test]
    fn sight_bit_spawns_orbit_anchor() {
        let mut app = sight_app();
        let unit = app.world_mut().spawn_empty().id();
        register(&mut app, 7, unit);

        emit_effect_state(&mut app, 7, OPTION_SIGHT);

        assert_eq!(
            orbits_for(&mut app, unit).len(),
            1,
            "sight bit spawns a top-level orbit anchor tracking the unit"
        );
    }

    #[test]
    fn clearing_sight_bit_despawns_orbit_anchor() {
        let mut app = sight_app();
        let unit = app.world_mut().spawn_empty().id();
        register(&mut app, 7, unit);

        emit_effect_state(&mut app, 7, OPTION_SIGHT);
        assert_eq!(orbits_for(&mut app, unit).len(), 1);

        emit_effect_state(&mut app, 7, 0);
        assert!(
            orbits_for(&mut app, unit).is_empty(),
            "clearing the bit despawns the orbit anchor"
        );
    }

    #[test]
    fn repeated_sight_bit_does_not_stack_anchors() {
        let mut app = sight_app();
        let unit = app.world_mut().spawn_empty().id();
        register(&mut app, 7, unit);

        emit_effect_state(&mut app, 7, OPTION_SIGHT);
        emit_effect_state(&mut app, 7, OPTION_SIGHT | 2); // sight stays on, another bit toggles

        assert_eq!(
            orbits_for(&mut app, unit).len(),
            1,
            "re-applying the bit does not spawn a duplicate"
        );
    }

    #[test]
    fn sight_state_before_registration_applies_after_it() {
        let mut app = sight_app();

        emit_effect_state(&mut app, 7, OPTION_SIGHT);

        let unit = app.world_mut().spawn_empty().id();
        register(&mut app, 7, unit);
        app.update();

        assert_eq!(
            orbits_for(&mut app, unit).len(),
            1,
            "buffered sight state applies once the unit resolves"
        );
    }

    #[test]
    fn orbit_despawns_when_its_unit_disappears() {
        let mut app = sight_app();
        app.add_systems(
            Update,
            lifthrasir_runtime::effects::overlays::orbit_sight_visuals,
        );
        let unit = app.world_mut().spawn(Transform::default()).id();
        register(&mut app, 7, unit);

        emit_effect_state(&mut app, 7, OPTION_SIGHT);
        assert_eq!(orbits_for(&mut app, unit).len(), 1);

        app.world_mut().entity_mut(unit).despawn();
        app.update();

        assert!(
            orbits_for(&mut app, unit).is_empty(),
            "an orbit whose unit is gone self-despawns"
        );
    }

    fn seeded_catalog() -> EffectCatalog {
        let ron = include_str!("../../../../../assets/data/ron/effects.ron");
        let asset = ron::from_str::<lifthrasir_assets::catalogs::effect::EffectDataAsset>(ron)
            .expect("seed RON");
        EffectCatalog::build(&asset.0).expect("seed catalog builds")
    }

    const EFST_ENERGYCOAT: u32 = 31; // aesir Efst.id(:energycoat).
    const EFST_MAGICPOWER: u32 = 113; // aesir Efst.id(:magicpower).

    fn aura_app(catalog: EffectCatalog) -> App {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .add_plugins(bevy::asset::AssetPlugin::default())
            .init_asset::<lifthrasir_assets::effects::asset::LoadedEffectAsset>()
            .add_message::<StatusEffectChanged>()
            .init_resource::<EntityRegistry>()
            .insert_resource(catalog)
            .add_systems(Update, efst_auras);
        app
    }

    fn emit_status_effect(app: &mut App, unit_id: u32, efst: u32, on: bool) {
        app.world_mut()
            .resource_mut::<Messages<StatusEffectChanged>>()
            .write(StatusEffectChanged {
                unit_id,
                efst,
                on,
                total_ms: 0,
                remain_ms: 0,
                source_skill_id: None,
            });
        app.update();
    }

    fn aura_children(app: &mut App, unit: Entity) -> Vec<u32> {
        let world = app.world();
        world
            .get::<Children>(unit)
            .map(|children| {
                children
                    .iter()
                    .filter_map(|child| world.get::<StatusAura>(child).map(|aura| aura.efst))
                    .collect()
            })
            .unwrap_or_default()
    }

    #[test]
    fn lex_aeterna_refreshes_one_mark_until_the_server_clears_it() {
        let catalog = seeded_catalog();
        assert!(catalog.efst(22).unwrap().repeating);
        let mut app = aura_app(catalog);
        let target = app.world_mut().spawn_empty().id();
        register(&mut app, 7, target);

        emit_status_effect(&mut app, 7, 22, true);
        emit_status_effect(&mut app, 7, 22, true);
        assert_eq!(aura_children(&mut app, target), [22]);
        emit_status_effect(&mut app, 7, 22, false);
        assert!(aura_children(&mut app, target).is_empty());
    }

    #[test]
    fn efst_on_with_catalog_hit_attaches_aura_child() {
        let mut app = aura_app(seeded_catalog());
        let unit = app.world_mut().spawn_empty().id();
        register(&mut app, 7, unit);

        emit_status_effect(&mut app, 7, EFST_ENERGYCOAT, true);

        assert_eq!(aura_children(&mut app, unit), vec![EFST_ENERGYCOAT]);
    }

    #[test]
    fn efst_off_detaches_aura_child() {
        let mut app = aura_app(seeded_catalog());
        let unit = app.world_mut().spawn_empty().id();
        register(&mut app, 7, unit);

        emit_status_effect(&mut app, 7, EFST_ENERGYCOAT, true);
        assert_eq!(aura_children(&mut app, unit), vec![EFST_ENERGYCOAT]);

        emit_status_effect(&mut app, 7, EFST_ENERGYCOAT, false);
        assert!(aura_children(&mut app, unit).is_empty());
    }

    #[test]
    fn soul_link_and_kaite_follow_spawn_refresh_and_independent_removal() {
        let mut app = app();
        app.add_message::<StatusEffectChanged>()
            .insert_resource(seeded_catalog())
            .add_systems(Update, efst_auras.after(virtue_visuals));
        let unit = app.world_mut().spawn_empty().id();
        register(&mut app, 7, unit);
        app.world_mut().write_message(UnitEntered {
            gid: 7,
            virtue: 0x8000 | 0x2000,
            ..entered_stub()
        });
        app.update();
        let mut active = aura_children(&mut app, unit);
        active.sort_unstable();
        assert_eq!(active, [149, 153]);
        emit_status_effect(&mut app, 7, 149, true);
        assert_eq!(aura_children(&mut app, unit).len(), 2);
        emit_virtue(&mut app, 7, 0x2000);
        assert_eq!(aura_children(&mut app, unit), [153]);
        emit_virtue(&mut app, 7, 0);
        assert!(aura_children(&mut app, unit).is_empty());
    }

    #[test]
    fn warmth_tracks_the_caster_once_across_snapshot_and_icon_updates() {
        let mut app = app();
        app.add_message::<StatusEffectChanged>()
            .insert_resource(seeded_catalog())
            .add_systems(Update, efst_auras.after(virtue_visuals));
        let unit = app.world_mut().spawn_empty().id();
        register(&mut app, 7, unit);
        app.world_mut().write_message(UnitEntered {
            gid: 7,
            virtue: 0x1000,
            ..entered_stub()
        });
        app.update();
        assert_eq!(aura_children(&mut app, unit), [165]);
        emit_status_effect(&mut app, 7, 165, true);
        assert_eq!(aura_children(&mut app, unit), [165]);
        assert!(app.world().get::<Opt3Tint>(unit).is_some());
        emit_virtue(&mut app, 7, 0);
        assert!(aura_children(&mut app, unit).is_empty());
        assert!(app.world().get::<Opt3Tint>(unit).is_none());
    }

    #[test]
    fn an_attached_aura_replaces_the_tint_of_its_shared_bit() {
        for (efst, bit, tint) in [
            (68, 1, Color::srgb(1.0, 1.0, 0.0)),
            (31, 4, Color::srgb(0.5, 0.5, 0.85)),
        ] {
            let status = |on| StatusEffectChanged {
                unit_id: 7,
                efst,
                on,
                total_ms: 0,
                remain_ms: 0,
                source_skill_id: None,
            };
            let mut app = app();
            app.add_message::<StatusEffectChanged>()
                .insert_resource(seeded_catalog())
                .add_systems(
                    Update,
                    (efst_auras, drop_aura_tints).chain().after(virtue_visuals),
                );
            let unit = app.world_mut().spawn_empty().id();
            register(&mut app, 7, unit);
            let shown = |app: &mut App| {
                let tint = app.world().get::<Opt3Tint>(unit).map(|tint| tint.0);
                (aura_children(app, unit), tint)
            };

            app.world_mut().write_message(UnitEntered {
                gid: 7,
                virtue: bit,
                ..entered_stub()
            });
            app.update();
            assert_eq!(shown(&mut app), (vec![], Some(tint)), "{efst} snapshot");

            app.world_mut().write_message(status(true));
            app.update();
            assert_eq!(shown(&mut app), (vec![efst], None), "{efst} aura attached");

            emit_virtue(&mut app, 7, bit | 2);
            let overthrust = Some(Color::srgb(1.0, 0.75, 0.75));
            assert_eq!(shown(&mut app), (vec![efst], overthrust), "{efst} overlap");

            // Another status can hold the shared bit after the aura's own status ends.
            app.world_mut().write_message(status(false));
            emit_virtue(&mut app, 7, bit);
            assert_eq!(shown(&mut app), (vec![], Some(tint)), "{efst} shared bit");

            app.world_mut().write_message(status(true));
            emit_virtue(&mut app, 7, bit);
            assert_eq!(shown(&mut app), (vec![efst], None), "{efst} same frame");

            app.world_mut().write_message(status(false));
            emit_virtue(&mut app, 7, 0);
            assert_eq!(shown(&mut app), (vec![], None), "{efst} removed");
        }
    }

    #[test]
    fn eswoo_refresh_preserves_the_original_display_scale() {
        let mut app = aura_app(seeded_catalog());
        let unit = app
            .world_mut()
            .spawn(Transform::from_scale(Vec3::splat(2.0)))
            .id();
        register(&mut app, 7, unit);
        for _ in 0..2 {
            emit_status_effect(&mut app, 7, 154, true);
            assert_eq!(app.world().get::<Transform>(unit).unwrap().scale, Vec3::ONE);
        }
        emit_status_effect(&mut app, 7, 154, false);
        assert_eq!(
            app.world().get::<Transform>(unit).unwrap().scale,
            Vec3::splat(2.0)
        );
    }

    #[test]
    fn mage_buff_auras_loop_until_their_status_ends() {
        for efst in [EFST_ENERGYCOAT, EFST_MAGICPOWER] {
            let mut app = aura_app(seeded_catalog());
            let unit = app.world_mut().spawn_empty().id();
            register(&mut app, 7, unit);

            emit_status_effect(&mut app, 7, efst, true);
            let looping: Vec<bool> = app
                .world_mut()
                .query_filtered::<&ActiveEffect, With<StatusAura>>()
                .iter(app.world())
                .map(|effect| effect.repeating)
                .collect();
            assert_eq!(looping, [true], "EFST {efst} aura must loop");

            emit_status_effect(&mut app, 7, efst, false);
            assert!(aura_children(&mut app, unit).is_empty(), "EFST {efst}");
        }
    }

    #[test]
    fn efst_on_without_catalog_entry_is_a_noop() {
        let mut app = aura_app(seeded_catalog());
        let unit = app.world_mut().spawn_empty().id();
        register(&mut app, 7, unit);

        emit_status_effect(&mut app, 7, 9999, true);

        assert!(aura_children(&mut app, unit).is_empty());
    }

    #[test]
    fn efst_repeated_on_does_not_stack_children() {
        let mut app = aura_app(seeded_catalog());
        let unit = app.world_mut().spawn_empty().id();
        register(&mut app, 7, unit);

        emit_status_effect(&mut app, 7, EFST_ENERGYCOAT, true);
        emit_status_effect(&mut app, 7, EFST_ENERGYCOAT, true);

        assert_eq!(aura_children(&mut app, unit), vec![EFST_ENERGYCOAT]);
    }

    #[test]
    fn efst_on_for_unresolved_unit_is_warn_and_skip() {
        let mut app = aura_app(seeded_catalog());

        // No entity registered for unit_id 7: must not panic, and there is
        // nothing to attach the aura to.
        emit_status_effect(&mut app, 7, EFST_ENERGYCOAT, true);

        let mut auras = app.world_mut().query::<&StatusAura>();
        assert_eq!(auras.iter(app.world()).count(), 0);
    }
}
