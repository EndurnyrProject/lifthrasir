//! Wires the three skill domain events the network layer produces into effect
//! playback: spawn the STR effect at the right anchor, play the caster's attack
//! motion, play the per-effect sound, and (for damage) emit the existing
//! `DisplayDamageNumber`.
//!
//! Gameplay feedback (the target's damage number and the caster's attack motion)
//! plays for every skill, independent of the catalog: most skills have no `Str`
//! layer, and gating feedback on one would leave e.g. Bash with no number and no
//! swing. Only the STR visual effect and its sound are catalog-gated.
//!
//! Effects are non-critical (design D6): the visual portion early-returns on a
//! missing entity or missing catalog entry with a `debug!`, never panicking and
//! never inventing defaults.

use super::performance::is_performance;
use bevy::ecs::system::SystemParam;
use bevy::prelude::*;
use lifthrasir_data::{EffectDescriptor, EffectPlacement, SkillMotion, Visual};
use lifthrasir_runtime::effects::{descriptor_tint, load_effect, load_str_effect};
use moonshine_behavior::prelude::BehaviorMut;
use std::collections::HashMap;

use crate::domain::camera::CameraShakeRequest;
use crate::domain::combat::casting::play_cast_pose;
use crate::domain::combat::events::{DamageDisplayType, DisplayDamageNumber};
use crate::domain::combat::systems::start_attack_animation;
use crate::domain::entities::character::states::AnimationState;
use crate::domain::entities::registry::EntityRegistry;
use crate::domain::skill_units::TATAMI_GAESHI;
use crate::domain::world::components::CurrentMapAltitude;
use lifthrasir_assets::catalogs::{effect::EffectCatalog, shader_fx::ShaderFxCatalog};
#[cfg(test)]
use lifthrasir_assets::effects::asset::LoadedEffectAsset;
use lifthrasir_assets::loaders::RoAltitudeAsset;
use lifthrasir_runtime::audio::events::PlaySkillSfx;
use lifthrasir_runtime::effects::EffectAnchor;
use lifthrasir_runtime::effects::events::PlayProceduralVfx;
use lifthrasir_runtime::effects::playback::{EffectStartDelay, spawn_effect};
use lifthrasir_runtime::effects::sprites::spawn_effect_sprite_once;
use lifthrasir_runtime::rendering::coordinates::{
    RO_UNITS_PER_CELL, spawn_coords_to_world_position,
};
use net_contract::events::{
    GroundSkillPlaced, SkillDamageReceived, SkillEffectShown, SkillLevelDisplay, SpecialEffectShown,
};

/// Despawn timer for repeating `SpecialEffect` visuals: `SpecialEffect` is
/// fire-and-forget with no removal packet, so a `repeating` catalog entry
/// (e.g. EF_STORMGUST, EF_MAGNUS) would otherwise never set `finished` and
/// accumulate one entity per occurrence.
const SPECIAL_EFFECT_LIFETIME_SECS: f32 = 8.0;

/// Vertical offset from a unit's `Transform.translation` (its feet) to where a
/// feet-anchored effect plays: STR special effects (authored around the feet)
/// and `ground` shader effects that erupt out of the terrain.
const VFX_CENTER_HEIGHT: f32 = 2.0;

/// Vertical offset from a unit's feet to its body center, where shader bursts
/// and projectiles play so their billboards clear the terrain instead of
/// sinking half into it.
const VFX_BODY_HEIGHT: f32 = 9.0;

/// Delay between successive damage numbers of a multi-hit skill (bolts, Napalm
/// Beat), so `div` hits read as a sequence rather than one stacked total.
const HIT_STAGGER_SECS: f32 = 0.15;
const MG_FROSTDIVER: u32 = 15;
const NV_FIRSTAID: u32 = 142;
const NPC_BLOODDRAIN: u32 = 199;
const TK_SEVENWIND: u32 = 425;
const EF_HPTIME: u32 = 331;
const EF_SPTIME: u32 = 332;
const EF_BEGINASURA1: u32 = 467;
const SL_SMA: u32 = 469;
const NJ_KOUENKA: u32 = 534;

/// Sanity cap on hit count: no real skill exceeds ~10 hits, but a malformed or
/// hostile `div` must never drive the allocation below.
const MAX_HITS: u32 = 32;

/// Splits a skill's total damage into per-hit amounts that sum back to the
/// (clamped non-negative) total, remainder folded into the last hit.
///
/// `div` arrives over the wire as `u32`, but aesir encodes negative hit counts
/// for some skills (e.g. Fire Pillar against player targets sends
/// `div: -hit_count`) to signal different classic-client display semantics we
/// don't distinguish yet. Reinterpret the wire value as signed and take its
/// magnitude so those arrive as the same hit count rather than wrapping to
/// ~4.3 billion, then clamp to `MAX_HITS` against any other malformed value.
/// `div <= 1` always returns a single hit for the whole amount.
fn split_hits(damage: i32, div: u32) -> Vec<i32> {
    let total = damage.max(0);
    let div = (div as i32).unsigned_abs().clamp(1, MAX_HITS);
    if div == 1 {
        return vec![total];
    }
    let per_hit = total / div as i32;
    let remainder = total % div as i32;
    (0..div)
        .map(|i| {
            if i == div - 1 {
                per_hit + remainder
            } else {
                per_hit
            }
        })
        .collect()
}

/// Write a `PlayProceduralVfx` for a descriptor's `Shader` layer, anchored to the
/// resolved unit's body center. Non-critical (design §D6): skips with a `debug!`
/// when the unit has no transform, never inventing a default position.
#[allow(clippy::too_many_arguments)]
fn emit_procedural_vfx(
    proc_vfx: &mut MessageWriter<PlayProceduralVfx>,
    transforms: &Query<&Transform>,
    shader_fx: Option<&ShaderFxCatalog>,
    descriptor: &EffectDescriptor,
    anchor: Entity,
    source: Option<Entity>,
    hits: u32,
) {
    let Some(key) = descriptor.shader_key() else {
        return;
    };
    let Ok(transform) = transforms.get(anchor) else {
        debug!("No transform for procedural vfx anchor {anchor}");
        return;
    };
    let lift = if grounded(shader_fx, key) {
        Vec3::new(0.0, VFX_CENTER_HEIGHT, 0.0)
    } else {
        Vec3::new(0.0, VFX_BODY_HEIGHT, 0.0)
    };
    // The caster at the same height, for `travel` entries, so ground effects
    // skim the terrain and bursts fly body to body. Skipped when the caster is
    // the anchor (a self-targeted effect would travel zero distance) so those
    // play straight at the anchor as before.
    let source = source
        .filter(|&s| s != anchor)
        .and_then(|s| transforms.get(s).ok())
        .map(|t| t.translation + lift);
    // The per-projectile whoosh rides the message only for traveling effects; the
    // trigger plays a non-traveling effect's sound once at cast instead (see
    // `play_procedural_sound`). Riding it here would double a non-travel sound.
    let sound = travels(shader_fx, key)
        .then(|| descriptor.sound.clone())
        .flatten();
    proc_vfx.write(PlayProceduralVfx {
        key: key.to_string(),
        position: transform.translation + lift,
        source,
        hits: hits.max(1),
        sound,
        color: descriptor_tint(descriptor),
    });
}

/// Whether `key`'s shader-fx entry anchors at the feet. `false` while the
/// catalog is still loading, so an early burst plays at the body center.
fn grounded(shader_fx: Option<&ShaderFxCatalog>, key: &str) -> bool {
    shader_fx
        .and_then(|catalog| catalog.get(key))
        .is_some_and(|entry| entry.ground)
}

/// Whether `key`'s shader-fx entry declares `travel`. `false` while the catalog
/// is still loading; every `Shader` key is validated to exist once it is loaded.
fn travels(shader_fx: Option<&ShaderFxCatalog>, key: &str) -> bool {
    shader_fx
        .and_then(|catalog| catalog.get(key))
        .is_some_and(|entry| entry.travel.is_some())
}

/// Play the descriptor's sound at cast time UNLESS the effect travels — a
/// traveling effect plays its sound per projectile launch instead (carried on
/// `PlayProceduralVfx.sound`), so playing here too would double it.
fn play_procedural_sound(
    sfx: &mut MessageWriter<PlaySkillSfx>,
    shader_fx: Option<&ShaderFxCatalog>,
    descriptor: &EffectDescriptor,
    emitter: Entity,
) {
    let travels = descriptor
        .shader_key()
        .is_some_and(|key| travels(shader_fx, key));
    if !travels {
        play_sound(sfx, descriptor, emitter);
    }
}

/// Resolve a unit by the gid aesir keys in-game packets on (see
/// `combat/systems.rs`). `None` when the unit is not registered.
fn resolve_gid(registry: &EntityRegistry, gid: u32) -> Option<Entity> {
    registry.get_entity(gid)
}

/// Spawn the descriptor's one-shot visuals (STR layers, and a non-repeating
/// `Sprite` that plays once), returning the entity the sound should anchor to:
/// the spawned STR effect if present, otherwise `fallback` (sound-only skills
/// like Bash anchor their sound to the fallback unit). A sprite never anchors
/// the sound, since it despawns with its last frame and would cut the wav.
fn spawn_visuals_or_fallback(
    commands: &mut Commands,
    asset_server: &AssetServer,
    descriptor: &EffectDescriptor,
    anchor: EffectAnchor,
    fallback: Entity,
    lifetime: Option<Timer>,
) -> Entity {
    spawn_sprite_once(commands, descriptor, anchor);
    let mut emitter = None;
    for visual in &descriptor.visuals {
        let Visual::Str(name) = visual else {
            continue;
        };
        let effect = spawn_effect(
            commands,
            load_str_effect(asset_server, name),
            anchor,
            descriptor.repeating,
            descriptor_tint(descriptor),
            lifetime.clone(),
        );
        emitter.get_or_insert(effect);
    }
    emitter.unwrap_or(fallback)
}

/// Spawn a non-repeating descriptor's `Sprite` layer as a one-shot. Repeating
/// sprites belong to the skill-unit cells (`domain/skill_units`).
fn spawn_sprite_once(commands: &mut Commands, descriptor: &EffectDescriptor, anchor: EffectAnchor) {
    if descriptor.repeating {
        return;
    }
    if let Some(stem) = descriptor.sprite_stem() {
        spawn_effect_sprite_once(commands, stem, anchor, descriptor_tint(descriptor));
    }
}

/// Play the descriptor's sound (if any) anchored to `emitter`.
fn play_sound(
    sfx: &mut MessageWriter<PlaySkillSfx>,
    descriptor: &EffectDescriptor,
    emitter: Entity,
) {
    if let Some(sound) = &descriptor.sound {
        sfx.write(PlaySkillSfx {
            emitter,
            sound: sound.clone(),
        });
    }
}

/// Fire the descriptor's camera shake, if it declares one.
fn play_shake(shake: &mut MessageWriter<CameraShakeRequest>, descriptor: &EffectDescriptor) {
    if let Some(request) = descriptor.shake {
        shake.write(CameraShakeRequest {
            amplitude: request.amplitude,
            duration_secs: request.duration_secs,
        });
    }
}

/// The resources and queries the four descriptor-playing triggers share to spawn
/// an effect: the STR/shader catalog, the asset loader, the gid→entity registry,
/// the caster-animation behaviors, unit transforms, a command buffer, the sound
/// writer and the camera-shake writer. Grouped so each trigger takes one
/// parameter instead of repeating the same resource list.
#[derive(SystemParam)]
pub struct EffectSpawnCtx<'w, 's> {
    commands: Commands<'w, 's>,
    catalog: Option<Res<'w, EffectCatalog>>,
    asset_server: Res<'w, AssetServer>,
    map_altitude: Option<Res<'w, CurrentMapAltitude>>,
    altitude_assets: Option<Res<'w, Assets<RoAltitudeAsset>>>,
    registry: Res<'w, EntityRegistry>,
    behaviors: Query<'w, 's, BehaviorMut<AnimationState>>,
    transforms: Query<'w, 's, &'static Transform>,
    sfx: MessageWriter<'w, PlaySkillSfx>,
    shake: MessageWriter<'w, CameraShakeRequest>,
}

/// `SkillEffectShown` — a no-damage skill effect: spawn anchored per placement,
/// play caster motion on the source, play the sound.
pub fn on_skill_effect(
    mut events: MessageReader<SkillEffectShown>,
    mut ctx: EffectSpawnCtx,
    shader_fx: Option<Res<ShaderFxCatalog>>,
    mut proc_vfx: MessageWriter<PlayProceduralVfx>,
) {
    let shader_fx = shader_fx.as_deref();
    for event in events.read() {
        let presentation = ctx
            .catalog
            .as_ref()
            .map(|catalog| catalog.skill_presentation(event.skill_id))
            .unwrap_or_default();
        if presentation.success_only && event.result != 1 {
            continue;
        }
        let src = resolve_gid(&ctx.registry, event.src_id);
        let target = resolve_gid(&ctx.registry, event.target_id);

        if let Some(src) = src {
            match presentation.motion {
                SkillMotion::Cast => play_cast_pose(
                    &mut ctx.commands,
                    &mut ctx.behaviors,
                    &ctx.transforms,
                    src,
                    target,
                ),
                SkillMotion::Attack => start_attack_animation(
                    &mut ctx.commands,
                    &mut ctx.behaviors,
                    &ctx.transforms,
                    src,
                    target,
                    0,
                ),
                SkillMotion::None => {}
            }
        }

        // Aesir sends Mild Wind's endow level, not a separate EF_BEGINASURA packet.
        let Some(descriptor) = ctx
            .catalog
            .as_ref()
            .and_then(|catalog| match event.skill_id {
                TK_SEVENWIND if (1..=7).contains(&event.level) => {
                    catalog.special(EF_BEGINASURA1 + event.level - 1)
                }
                _ => catalog.skill(event.skill_id),
            })
        else {
            debug!("No effect catalog entry for skill {}", event.skill_id);
            continue;
        };

        let anchor_entity = match descriptor.placement {
            EffectPlacement::Caster => src,
            // Ground placement is not expected from this packet; fall back to the
            // target unit so the effect still anchors sensibly.
            EffectPlacement::Target | EffectPlacement::Ground => target,
        };

        let Some(anchor_entity) = anchor_entity else {
            debug!(
                "No entity for skill effect {} (src {}, target {})",
                event.skill_id, event.src_id, event.target_id
            );
            continue;
        };

        let anchor = if event.skill_id == NV_FIRSTAID {
            let Ok(transform) = ctx.transforms.get(anchor_entity) else {
                debug!("No transform for First Aid caster {anchor_entity}");
                continue;
            };
            EffectAnchor::Position(transform.translation)
        } else {
            EffectAnchor::Entity(anchor_entity)
        };
        let emitter = spawn_visuals_or_fallback(
            &mut ctx.commands,
            &ctx.asset_server,
            descriptor,
            anchor,
            anchor_entity,
            None,
        );

        if !is_performance(ctx.catalog.as_deref(), event.skill_id) {
            play_procedural_sound(&mut ctx.sfx, shader_fx, descriptor, emitter);
        }
        play_shake(&mut ctx.shake, descriptor);
        emit_procedural_vfx(
            &mut proc_vfx,
            &ctx.transforms,
            shader_fx,
            descriptor,
            anchor_entity,
            src,
            1,
        );
    }
}

/// How long after a caster-placed damage visual the same caster and skill stay
/// claimed, so one self-centered cast reported as one damage event per victim
/// (Raid, Meteor Assault, Magnum Break) shows its burst once.
const CASTER_BURST_WINDOW_SECS: f32 = 0.2;

/// Recent caster-placed damage visuals, keyed by caster and skill.
#[derive(Default)]
pub struct CasterBursts(HashMap<(Entity, u32), f32>);

impl CasterBursts {
    /// Claims `skill_id`'s caster visual on `src` at `now`; false while an
    /// earlier claim is inside the window.
    fn claim(&mut self, src: Entity, skill_id: u32, now: f32) -> bool {
        self.0
            .retain(|_, claimed| now - *claimed < CASTER_BURST_WINDOW_SECS);
        if self.0.contains_key(&(src, skill_id)) {
            return false;
        }
        self.0.insert((src, skill_id), now);
        true
    }
}

/// Lead Frost Diver's target burst with one ice spike per intervening cell.
fn frost_diver_trail(
    commands: &mut Commands,
    assets: &AssetServer,
    start: Vec3,
    end: Vec3,
    terrain: Option<&RoAltitudeAsset>,
    impact: Entity,
) {
    let distance = start.xz().distance(end.xz());
    // Bound the delay and spike count even for a target that teleported away.
    let steps = ((distance / RO_UNITS_PER_CELL).round() as u32).min(13);
    if steps < 2 {
        return;
    }
    let spike = load_str_effect(assets, "frost_diver_trail.strfx.ron");
    let delay =
        |step: u32| EffectStartDelay(Timer::from_seconds(step as f32 / 30.0, TimerMode::Once));
    for i in 1..steps {
        let mut position = start.lerp(end, i as f32 / steps as f32);
        if let Some(height) =
            terrain.and_then(|t| t.altitude.get_terrain_height_at_position(position))
        {
            position.y = height;
        }
        let entity = spawn_effect(
            commands,
            spike.clone(),
            EffectAnchor::Position(position),
            false,
            Color::WHITE,
            None,
        );
        commands.entity(entity).insert(delay(i - 1));
    }
    commands.entity(impact).insert(delay(steps - 1));
}

/// `SkillDamageReceived` — like `on_skill_effect`, plus the existing
/// `DisplayDamageNumber` for the target. A `Caster`-placed descriptor plays
/// once per cast on the caster instead of on every victim.
pub fn on_skill_damage(
    mut events: MessageReader<SkillDamageReceived>,
    mut ctx: EffectSpawnCtx,
    mut damage_display: MessageWriter<DisplayDamageNumber>,
    shader_fx: Option<Res<ShaderFxCatalog>>,
    mut proc_vfx: MessageWriter<PlayProceduralVfx>,
    time: Res<Time>,
    mut caster_bursts: Local<CasterBursts>,
) {
    let shader_fx = shader_fx.as_deref();
    for event in events.read() {
        let src = resolve_gid(&ctx.registry, event.src_id);
        let Some(target) = resolve_gid(&ctx.registry, event.target_id) else {
            debug!(
                "No target entity for skill damage {} (target {})",
                event.skill_id, event.target_id
            );
            continue;
        };

        // Damage number and caster motion are gameplay feedback, not part of the
        // STR visual effect: they play for every damage skill, including ones with
        // no catalog entry (e.g. Bash). Multi-hit skills (bolts, Napalm Beat) split
        // their total across `div` staggered numbers so they read as N hits.
        let hits = split_hits(event.damage, event.div);
        let hit_count = hits.len() as u32;
        let (hits, damage_type) = if event.missed {
            (vec![0], DamageDisplayType::Miss)
        } else if event.damage == SkillDamageReceived::MOTION_ONLY {
            (vec![], DamageDisplayType::Normal)
        } else {
            (hits, DamageDisplayType::Normal)
        };
        for (i, amount) in hits.into_iter().enumerate() {
            damage_display.write(DisplayDamageNumber {
                entity: target,
                amount,
                damage_type,
                delay_secs: i as f32 * HIT_STAGGER_SECS,
            });
        }

        if let Some(src) = src {
            start_attack_animation(
                &mut ctx.commands,
                &mut ctx.behaviors,
                &ctx.transforms,
                src,
                Some(target),
                event.src_delay as i32,
            );
        }

        // Aesir drains only on positive damage; reserve the caster burst for that hit.
        if event.skill_id == NPC_BLOODDRAIN && (event.missed || event.damage <= 0) {
            continue;
        }

        if event.level_display == SkillLevelDisplay::NoAnimation
            || ctx
                .catalog
                .as_ref()
                .is_some_and(|catalog| catalog.skill_effect_only(event.skill_id))
        {
            continue;
        }

        let Some(descriptor) = ctx.catalog.as_ref().and_then(|c| c.skill(event.skill_id)) else {
            warn!("No effect catalog entry for skill {}", event.skill_id);
            continue;
        };

        // Repeating descriptors (e.g. Storm Gust, Lord of Vermilion, Fire
        // Pillar) tick damage every ~450ms per victim; their persistent visual
        // belongs to the skill-unit group/cell entities (`domain/skill_units`),
        // which own the whole lifetime. Spawning the STR here on every tick
        // would leave one un-despawned effect (and sound) per tick.
        if descriptor.repeating {
            continue;
        }

        // Ground-placement visuals belong to the GroundSkillPlaced event (the
        // classic poseffect); per-victim damage keeps numbers and motion only.
        let anchor = match descriptor.placement {
            EffectPlacement::Ground => continue,
            EffectPlacement::Target => target,
            EffectPlacement::Caster => {
                let Some(src) = src else {
                    continue;
                };
                if !caster_bursts.claim(src, event.skill_id, time.elapsed_secs()) {
                    continue;
                }
                src
            }
        };

        let emitter = spawn_visuals_or_fallback(
            &mut ctx.commands,
            &ctx.asset_server,
            descriptor,
            EffectAnchor::Entity(anchor),
            anchor,
            None,
        );

        if event.skill_id == MG_FROSTDIVER
            && emitter != anchor
            && let Some(src) = src
            && let Ok([start, end]) = ctx.transforms.get_many([src, anchor])
        {
            let terrain = ctx
                .map_altitude
                .as_ref()
                .zip(ctx.altitude_assets.as_ref())
                .and_then(|(map, assets)| assets.get(&map.0));
            frost_diver_trail(
                &mut ctx.commands,
                &ctx.asset_server,
                start.translation,
                end.translation,
                terrain,
                emitter,
            );
        }

        // Aesir batches these hits in one packet. Subsequent bursts follow
        // the damage numbers without replaying the cast sound.
        if matches!(event.skill_id, NJ_KOUENKA | SL_SMA)
            && !event.missed
            && hit_count > 1
            && let Some(effect) = load_effect(&ctx.asset_server, descriptor)
        {
            for i in 1..hit_count {
                let burst = spawn_effect(
                    &mut ctx.commands,
                    effect.clone(),
                    EffectAnchor::Entity(anchor),
                    false,
                    descriptor_tint(descriptor),
                    None,
                );
                ctx.commands
                    .entity(burst)
                    .insert(EffectStartDelay(Timer::from_seconds(
                        i as f32 * HIT_STAGGER_SECS,
                        TimerMode::Once,
                    )));
            }
        }

        play_procedural_sound(&mut ctx.sfx, shader_fx, descriptor, emitter);
        play_shake(&mut ctx.shake, descriptor);
        emit_procedural_vfx(
            &mut proc_vfx,
            &ctx.transforms,
            shader_fx,
            descriptor,
            anchor,
            src,
            hit_count,
        );
    }
}

/// World position of a ground cell with terrain height applied. Effects are
/// non-critical (design D6): with no altitude data loaded yet the cell stays on
/// the y=0 grid plane rather than skipping the visual.
pub(crate) fn ground_world_position(
    x: u16,
    y: u16,
    map_altitude: Option<&CurrentMapAltitude>,
    altitude_assets: Option<&Assets<RoAltitudeAsset>>,
) -> Vec3 {
    let world = spawn_coords_to_world_position(x, y);
    map_altitude
        .zip(altitude_assets)
        .and_then(|(map_altitude, assets)| assets.get(&map_altitude.0))
        .and_then(|asset| asset.altitude.get_terrain_height_at_position(world))
        .map_or(world, |height| Vec3::new(world.x, height, world.z))
}

/// `GroundSkillPlaced` — cast-moment feedback only: caster motion, the landing
/// sound, and (for non-repeating Ground descriptors) a one-shot STR at the
/// converted cell. Target/Caster descriptors defer their visual to their
/// corresponding entity event. Repeating descriptors (e.g. Storm Gust) spawn
/// no visual here — their persistent effect belongs to the skill-unit group/cell
/// entities (`domain/skill_units`), which own the whole lifetime and never rely
/// on a client-side despawn timer.
pub fn on_ground_skill(mut events: MessageReader<GroundSkillPlaced>, mut ctx: EffectSpawnCtx) {
    for event in events.read() {
        let src = resolve_gid(&ctx.registry, event.src_id);
        if let Some(src) = src {
            play_cast_pose(
                &mut ctx.commands,
                &mut ctx.behaviors,
                &ctx.transforms,
                src,
                None,
            );
        }

        let Some(descriptor) = ctx.catalog.as_ref().and_then(|c| c.skill(event.skill_id)) else {
            warn!(
                "No effect catalog entry for ground skill {}",
                event.skill_id
            );
            continue;
        };

        // A ground skill with no `Str` layer, or a repeating one whose visual
        // now belongs to the skill unit, has no spawned effect to anchor to, so
        // its sound anchors to the caster if present.
        let ground_effect = if descriptor.repeating
            || descriptor.placement != EffectPlacement::Ground
            || event.skill_id == TATAMI_GAESHI
        {
            None
        } else {
            let position = ground_world_position(
                event.x as u16,
                event.y as u16,
                ctx.map_altitude.as_deref(),
                ctx.altitude_assets.as_deref(),
            );
            spawn_sprite_once(
                &mut ctx.commands,
                descriptor,
                EffectAnchor::Position(position),
            );
            load_effect(&ctx.asset_server, descriptor).map(|effect| {
                spawn_effect(
                    &mut ctx.commands,
                    effect,
                    EffectAnchor::Position(position),
                    false,
                    descriptor_tint(descriptor),
                    None,
                )
            })
        };

        // Sound anchors to the caster when resolved: unit entities are the
        // exercised spatial-emitter path, and they outlive a short effect (a
        // bare effect entity despawns with the visual, cutting the wav).
        if let Some(emitter) = src.or(ground_effect) {
            play_sound(&mut ctx.sfx, descriptor, emitter);
        }
        play_shake(&mut ctx.shake, descriptor);
    }
}

/// `SpecialEffectShown` — a fire-and-forget visual effect and sound keyed by an rAthena
/// `EF_*` id, spawned at the source unit's position from the same `special`
/// table map effects use. Non-critical (design D6): `debug!` + skip on an unresolved
/// source, missing transform, or unmapped effect id.
pub fn on_special_effect(mut events: MessageReader<SpecialEffectShown>, mut ctx: EffectSpawnCtx) {
    for event in events.read() {
        let Some(source) = resolve_gid(&ctx.registry, event.source_id) else {
            debug!("No entity for special effect source {}", event.source_id);
            continue;
        };

        let Ok(transform) = ctx.transforms.get(source) else {
            debug!("No transform for special effect source {source}");
            continue;
        };

        let Some(descriptor) = ctx
            .catalog
            .as_ref()
            .and_then(|c| c.special(event.effect_id))
        else {
            debug!(
                "No special effect catalog entry for effect {}",
                event.effect_id
            );
            continue;
        };

        // ponytail: descriptors whose only layer is `Bespoke`/`Shader` (e.g.
        // EF_SMOKE, EF_EMITTER) are intentionally unhandled here — a looping
        // ambient vfx doesn't fit a fire-and-forget SpecialEffect, and the
        // MapAmbientVfx bridge `spawn_map_effects` uses is out of scope for this
        // event. Add if such an EF_* id needs to render from SpecialEffect.
        let Some(effect) = load_effect(&ctx.asset_server, descriptor) else {
            debug!("Special effect {} has no STR; skipping", event.effect_id);
            continue;
        };

        let lifetime = descriptor
            .repeating
            .then(|| Timer::from_seconds(SPECIAL_EFFECT_LIFETIME_SECS, TimerMode::Once));

        let anchor = match event.effect_id {
            EF_HPTIME | EF_SPTIME => EffectAnchor::Entity(source),
            _ => EffectAnchor::Position(transform.translation + Vec3::Y * VFX_CENTER_HEIGHT),
        };
        let emitter = spawn_effect(
            &mut ctx.commands,
            effect,
            anchor,
            descriptor.repeating,
            descriptor_tint(descriptor),
            lifetime,
        );
        play_sound(&mut ctx.sfx, descriptor, emitter);
        play_shake(&mut ctx.shake, descriptor);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::effects::on_performance_skill;
    use crate::domain::entities::components::NetworkEntity;
    use crate::domain::entities::types::ObjectType;
    use bevy::time::TimeUpdateStrategy;
    use lifthrasir_assets::catalogs::effect::EffectDataAsset;
    use lifthrasir_runtime::audio::events::ControlSkillSfx;
    use lifthrasir_runtime::effects::playback::despawn_finished_effects;
    use lifthrasir_runtime::effects::sprites::{EffectSprite, EffectSpriteOnce};
    use lifthrasir_runtime::effects::{ActiveEffect, EffectLifetime};
    use std::time::Duration;

    fn seeded_catalog() -> EffectCatalog {
        let ron = include_str!("../../../../../assets/data/ron/effects.ron");
        let asset = ron::from_str::<EffectDataAsset>(ron).expect("seed RON");
        EffectCatalog::build(&asset.0).expect("seed catalog builds")
    }

    /// A single-entry `skills` catalog, for the paths no shipped descriptor
    /// exercises (a non-repeating Ground landing flash, a sound-only entry).
    fn skill_catalog(skill_id: u32, descriptor: EffectDescriptor) -> EffectCatalog {
        let mut data = lifthrasir_data::EffectData::default();
        data.skills.insert(skill_id, descriptor);
        EffectCatalog::build(&data).expect("catalog builds")
    }

    fn test_app() -> App {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .add_plugins(bevy::asset::AssetPlugin::default())
            .init_asset::<LoadedEffectAsset>()
            .add_message::<SkillEffectShown>()
            .add_message::<SkillDamageReceived>()
            .add_message::<GroundSkillPlaced>()
            .add_message::<DisplayDamageNumber>()
            .add_message::<PlaySkillSfx>()
            .add_message::<ControlSkillSfx>()
            .add_message::<PlayProceduralVfx>()
            .add_message::<SpecialEffectShown>()
            .add_message::<CameraShakeRequest>()
            .init_resource::<EntityRegistry>()
            .insert_resource(seeded_catalog());
        app
    }

    /// Spawns a `NetworkEntity` unit and registers it in `EntityRegistry`,
    /// mirroring how `spawning/systems.rs` and `skill_units` register real
    /// entities — `resolve_gid` looks units up through the registry, not by
    /// scanning `NetworkEntity` components.
    fn spawn_unit(app: &mut App, gid: u32) -> Entity {
        let entity = app
            .world_mut()
            .spawn((
                NetworkEntity::new(gid, gid, ObjectType::Pc),
                Transform::default(),
            ))
            .id();
        app.world_mut()
            .resource_mut::<EntityRegistry>()
            .register_entity(gid, entity);
        entity
    }

    fn active_effects(app: &mut App) -> usize {
        app.world_mut()
            .query::<&ActiveEffect>()
            .iter(app.world())
            .count()
    }

    fn position_anchored(app: &mut App) -> Vec<Vec3> {
        app.world_mut()
            .query::<&EffectAnchor>()
            .iter(app.world())
            .filter_map(|anchor| match anchor {
                EffectAnchor::Position(p) => Some(*p),
                EffectAnchor::Entity(_) => None,
            })
            .collect()
    }

    #[test]
    fn soul_siphon_plays_one_effect_on_the_affected_unit() {
        for level in 1..=5 {
            for affected_id in [100, 200] {
                let mut app = App::new();
                app.add_plugins(MinimalPlugins)
                    .add_plugins(bevy::asset::AssetPlugin::default())
                    .init_asset::<LoadedEffectAsset>()
                    .add_message::<SkillEffectShown>()
                    .add_message::<SkillDamageReceived>()
                    .add_message::<DisplayDamageNumber>()
                    .add_message::<PlaySkillSfx>()
                    .add_message::<PlayProceduralVfx>()
                    .add_message::<CameraShakeRequest>()
                    .init_resource::<EntityRegistry>();
                let ron = include_str!("../../../../../assets/data/ron/effects.ron");
                let mut data = ron::from_str::<EffectDataAsset>(ron).unwrap().0;
                data.skills.retain(|id, _| *id == 375);
                app.insert_resource(EffectCatalog::build(&data).unwrap());
                app.add_systems(Update, (on_skill_effect, on_skill_damage));
                let caster = spawn_unit(&mut app, 100);
                let target = spawn_unit(&mut app, 200);
                let affected = if affected_id == 100 { caster } else { target };
                app.world_mut().write_message(SkillEffectShown {
                    skill_id: 375,
                    level,
                    src_id: 100,
                    target_id: affected_id,
                    result: 1,
                    level_display: SkillLevelDisplay::Level,
                });
                if level == 5 {
                    app.world_mut().write_message(SkillDamageReceived {
                        skill_id: 375,
                        level,
                        src_id: 100,
                        target_id: affected_id,
                        server_tick: 0,
                        damage: 123,
                        div: 1,
                        type_: 0,
                        src_delay: 0,
                        dst_delay: 0,
                        missed: false,
                        level_display: SkillLevelDisplay::Level,
                    });
                }
                app.update();

                let anchors: Vec<_> = app
                    .world_mut()
                    .query::<&EffectAnchor>()
                    .iter(app.world())
                    .filter_map(|anchor| match anchor {
                        EffectAnchor::Entity(entity) => Some(*entity),
                        EffectAnchor::Position(_) => None,
                    })
                    .collect();
                assert_eq!(
                    anchors,
                    vec![affected],
                    "level {level}, affected {affected_id}"
                );
                let messages = app.world().resource::<Messages<DisplayDamageNumber>>();
                let numbers: Vec<_> = messages.iter_current_update_messages().collect();
                assert_eq!(numbers.len(), usize::from(level == 5));
                if let [number] = numbers.as_slice() {
                    assert_eq!(number.entity, affected);
                    assert_eq!(number.amount, 123);
                }
            }
        }
    }

    #[test]
    fn frost_diver_staggers_ground_spikes_before_the_target_burst() {
        let mut app = test_app();
        app.add_systems(Update, on_skill_damage);
        spawn_unit(&mut app, 100);
        let target = spawn_unit(&mut app, 200);
        app.world_mut()
            .entity_mut(target)
            .insert(Transform::from_xyz(15.0, 0.0, 0.0));
        app.world_mut().write_message(SkillDamageReceived {
            skill_id: 15,
            level: 1,
            src_id: 100,
            target_id: 200,
            server_tick: 0,
            damage: 100,
            div: 1,
            type_: 0,
            src_delay: 100,
            dst_delay: 100,
            missed: false,
            level_display: SkillLevelDisplay::Level,
        });
        app.update();

        let world = app.world_mut();
        let mut spikes: Vec<_> = world
            .query_filtered::<(&EffectAnchor, Option<&EffectStartDelay>), With<ActiveEffect>>()
            .iter(world)
            .map(|(anchor, delay)| (delay.map_or(Duration::ZERO, |d| d.0.duration()), *anchor))
            .collect();
        spikes.sort_by_key(|s| s.0);
        assert_eq!(spikes.len(), 3);
        assert!(spikes[0].0 < spikes[1].0 && spikes[1].0 < spikes[2].0);
        assert!(matches!(spikes[0].1, EffectAnchor::Position(p) if p == Vec3::X * 5.0));
        assert!(matches!(spikes[1].1, EffectAnchor::Position(p) if p == Vec3::X * 10.0));
        assert!(matches!(spikes[2].1, EffectAnchor::Entity(e) if e == target));
    }

    #[test]
    fn fire_petal_plays_one_staggered_native_burst_per_hit() {
        assert_staggered_bursts(534);
    }

    #[test]
    fn esma_staggers_impacts_but_plays_one_sound() {
        assert_staggered_bursts(469);
    }

    fn assert_staggered_bursts(skill_id: u32) {
        let mut app = test_app();
        app.add_systems(Update, on_skill_damage);
        spawn_unit(&mut app, 100);
        let target = spawn_unit(&mut app, 200);
        app.world_mut().write_message(SkillDamageReceived {
            skill_id,
            level: 3,
            src_id: 100,
            target_id: 200,
            server_tick: 0,
            damage: 300,
            div: 3,
            type_: 0,
            src_delay: 100,
            dst_delay: 100,
            missed: false,
            level_display: SkillLevelDisplay::Level,
        });
        app.update();
        let world = app.world_mut();
        let mut delays: Vec<_> = world
            .query_filtered::<(&EffectAnchor, Option<&EffectStartDelay>), With<ActiveEffect>>()
            .iter(world)
            .filter(|(anchor, _)| matches!(anchor, EffectAnchor::Entity(e) if *e == target))
            .map(|(_, delay)| delay.map_or(0.0, |delay| delay.0.duration().as_secs_f32()))
            .collect();
        delays.sort_by(f32::total_cmp);
        assert_eq!(delays, [0.0, 0.15, 0.3]);
        assert_eq!(world.resource::<Messages<PlaySkillSfx>>().len(), 1);
    }

    #[test]
    fn elemental_changes_and_lex_flash_only_on_the_successful_recipient() {
        let mut app = test_app();
        app.add_systems(Update, on_skill_effect);
        spawn_unit(&mut app, 100);
        let target = spawn_unit(&mut app, 200);
        for skill_id in [78, 161, 162, 163, 164, 165, 166, 167, 168, 169] {
            for result in [0, 1] {
                app.world_mut().write_message(SkillEffectShown {
                    skill_id,
                    level: 1,
                    src_id: 100,
                    target_id: 200,
                    result,
                    level_display: SkillLevelDisplay::Level,
                });
                app.update();
                let world = app.world_mut();
                let mut effects =
                    world.query_filtered::<(Entity, &EffectAnchor), With<ActiveEffect>>();
                if result == 0 {
                    assert!(
                        effects.iter(world).next().is_none(),
                        "resisted skill {skill_id}"
                    );
                } else {
                    let (effect, anchor) = effects.single(world).unwrap();
                    assert!(matches!(anchor, EffectAnchor::Entity(e) if *e == target));
                    world.despawn(effect);
                }
            }
        }
    }

    #[test]
    fn first_aid_flashes_at_the_cast_position_only_on_success() {
        let mut app = test_app();
        app.add_systems(Update, on_skill_effect);
        let caster = spawn_unit(&mut app, 100);
        let position = Vec3::new(25.0, 3.0, -10.0);
        app.world_mut()
            .entity_mut(caster)
            .insert(Transform::from_translation(position));

        for result in [0, 1] {
            app.world_mut().write_message(SkillEffectShown {
                skill_id: 142,
                level: 5,
                src_id: 100,
                target_id: 100,
                result,
                level_display: SkillLevelDisplay::Level,
            });
            app.update();
            assert_eq!(active_effects(&mut app), result as usize);
            let sounds = app.world().resource::<Messages<PlaySkillSfx>>();
            assert_eq!(sounds.len(), result as usize);
        }
        assert_eq!(position_anchored(&mut app), [position]);
    }

    #[test]
    fn mild_wind_plays_only_the_successful_endows_glyph() {
        for (level, element) in
            (1..=7).zip(["earth", "wind", "water", "fire", "ghost", "shadow", "holy"])
        {
            let mut app = test_app();
            app.add_systems(Update, on_skill_effect);
            spawn_unit(&mut app, 100);
            for (level, result) in [(level, 1), (level, 0), (0, 1), (8, 1)] {
                app.world_mut().write_message(SkillEffectShown {
                    skill_id: 425,
                    level,
                    src_id: 100,
                    target_id: 100,
                    result,
                    level_display: SkillLevelDisplay::Level,
                });
            }
            app.update();

            let world = app.world_mut();
            let effect = world.query::<&ActiveEffect>().single(world).unwrap();
            let path = effect.effect.path().unwrap();
            assert!(
                path.path()
                    .ends_with(format!("mild_wind_{element}.strfx.ron")),
                "{path}"
            );
            assert_eq!(world.resource::<Messages<PlaySkillSfx>>().len(), 1);
        }
    }

    #[test]
    fn tornado_kick_spins_once_on_the_caster_and_keeps_splash_numbers() {
        let mut app = test_app();
        app.add_systems(Update, (on_skill_effect, on_skill_damage));
        let caster = spawn_unit(&mut app, 100);
        app.world_mut().write_message(SkillEffectShown {
            skill_id: 413,
            level: 1,
            src_id: 100,
            target_id: 200,
            result: 1,
            level_display: SkillLevelDisplay::Level,
        });
        for target_id in [200, 300] {
            spawn_unit(&mut app, target_id);
            app.world_mut().write_message(SkillDamageReceived {
                skill_id: 413,
                level: 1,
                src_id: 100,
                target_id,
                server_tick: 1,
                damage: 120,
                div: 1,
                type_: 0,
                src_delay: 0,
                dst_delay: 0,
                missed: false,
                level_display: SkillLevelDisplay::Level,
            });
        }
        app.update();

        let world = app.world_mut();
        let anchor = world
            .query_filtered::<&EffectAnchor, With<ActiveEffect>>()
            .single(world)
            .unwrap();
        assert!(matches!(anchor, EffectAnchor::Entity(entity) if *entity == caster));
        assert_eq!(world.resource::<Messages<PlaySkillSfx>>().len(), 1);
        assert_eq!(world.resource::<Messages<DisplayDamageNumber>>().len(), 2);
    }

    #[test]
    fn raging_fire_dragon_plays_on_the_primary_target_but_not_on_damage_ticks() {
        let mut app = test_app();
        app.add_systems(Update, (on_skill_effect, on_skill_damage));
        spawn_unit(&mut app, 100);
        let primary = spawn_unit(&mut app, 200);
        spawn_unit(&mut app, 300);
        app.world_mut().write_message(SkillEffectShown {
            skill_id: 536,
            level: 5,
            src_id: 100,
            target_id: 200,
            result: 1,
            level_display: SkillLevelDisplay::Level,
        });
        app.world_mut().write_message(SkillDamageReceived {
            skill_id: 536,
            level: 5,
            src_id: 100,
            target_id: 300,
            server_tick: 1,
            damage: 120,
            div: 1,
            type_: 0,
            src_delay: 0,
            dst_delay: 0,
            missed: false,
            level_display: SkillLevelDisplay::Level,
        });
        app.update();

        let world = app.world_mut();
        let anchor = world
            .query_filtered::<&EffectAnchor, With<ActiveEffect>>()
            .single(world)
            .expect("only the effect event plays the dragon");
        assert!(matches!(anchor, EffectAnchor::Entity(entity) if *entity == primary));
        assert_eq!(
            world.resource::<Messages<DisplayDamageNumber>>().len(),
            1,
            "suppressing duplicate VFX must not suppress field damage numbers"
        );
    }

    #[test]
    fn full_strip_spawns_all_layers_on_target_and_plays_one_sound() {
        let mut app = test_app();
        app.add_systems(Update, on_skill_effect);
        spawn_unit(&mut app, 100);
        let target = spawn_unit(&mut app, 200);
        app.world_mut().write_message(SkillEffectShown {
            skill_id: 476,
            level: 1,
            src_id: 100,
            target_id: 200,
            result: 1,
            level_display: SkillLevelDisplay::Level,
        });
        app.update();

        let anchors: Vec<_> = app
            .world_mut()
            .query::<&EffectAnchor>()
            .iter(app.world())
            .filter_map(|anchor| match anchor {
                EffectAnchor::Entity(entity) => Some(*entity),
                EffectAnchor::Position(_) => None,
            })
            .collect();
        assert_eq!(anchors, vec![target; 4]);
        let sounds = app.world().resource::<Messages<PlaySkillSfx>>();
        assert_eq!(sounds.iter_current_update_messages().count(), 1);
    }

    #[test]
    fn performance_sound_is_not_fire_and_forget() {
        let mut app = test_app();
        app.add_systems(Update, (on_skill_effect, on_performance_skill));
        let caster = spawn_unit(&mut app, 100);
        app.world_mut().write_message(SkillEffectShown {
            skill_id: 322,
            level: 1,
            src_id: 100,
            target_id: 100,
            result: 1,
            level_display: SkillLevelDisplay::Level,
        });
        app.update();

        let sounds = app.world().resource::<Messages<PlaySkillSfx>>();
        assert_eq!(
            sounds.get_cursor().read(sounds).count(),
            0,
            "a performance needs cancellable audio, not a fire-and-forget sound"
        );
        let controlled = app.world().resource::<Messages<ControlSkillSfx>>();
        let mut cursor = controlled.get_cursor();
        let requests: Vec<_> = cursor.read(controlled).collect();
        assert!(matches!(
            requests.as_slice(),
            [ControlSkillSfx::Play { emitter, .. }] if *emitter == caster
        ));
    }

    #[test]
    fn only_successful_adaptation_stops_its_casters_sound_without_a_catalog() {
        let mut app = test_app();
        app.add_systems(Update, (on_skill_effect, on_performance_skill));
        spawn_unit(&mut app, 100);
        let other_caster = spawn_unit(&mut app, 200);
        app.world_mut().remove_resource::<EffectCatalog>();
        for (src_id, result) in [(100, 0), (200, 1)] {
            app.world_mut().write_message(SkillEffectShown {
                skill_id: 304,
                level: 1,
                src_id,
                target_id: src_id,
                result,
                level_display: SkillLevelDisplay::Level,
            });
        }
        app.update();

        let controlled = app.world().resource::<Messages<ControlSkillSfx>>();
        let mut cursor = controlled.get_cursor();
        let requests: Vec<_> = cursor.read(controlled).collect();
        assert!(matches!(
            requests.as_slice(),
            [ControlSkillSfx::Stop { emitter }] if *emitter == other_caster
        ));
    }

    #[test]
    fn missed_multi_hit_skill_emits_one_miss_instead_of_zero_damage_hits() {
        let mut app = test_app();
        app.add_systems(Update, on_skill_damage);
        let target = spawn_unit(&mut app, 200);
        spawn_unit(&mut app, 100);
        app.world_mut().write_message(SkillDamageReceived {
            skill_id: 11,
            level: 1,
            src_id: 100,
            target_id: 200,
            server_tick: 0,
            damage: 0,
            div: 3,
            type_: 0,
            src_delay: 200,
            dst_delay: 100,
            missed: true,
            level_display: SkillLevelDisplay::Level,
        });
        app.update();

        let messages = app.world().resource::<Messages<DisplayDamageNumber>>();
        let emitted: Vec<_> = messages.iter_current_update_messages().collect();
        assert_eq!(emitted.len(), 1);
        assert_eq!(emitted[0].entity, target);
        assert_eq!(emitted[0].damage_type, DamageDisplayType::Miss);
        assert_eq!(emitted[0].amount, 0);
        assert_eq!(emitted[0].delay_secs, 0.0);
        let vfx = app.world().resource::<Messages<PlayProceduralVfx>>();
        let effects: Vec<_> = vfx.iter_current_update_messages().collect();
        assert_eq!(effects.len(), 1);
        assert_eq!(
            effects[0].hits, 3,
            "cast visuals retain the original hit count"
        );
    }

    #[test]
    fn zero_damage_skill_without_missed_flag_still_displays_a_normal_hit() {
        let mut app = test_app();
        app.add_systems(Update, on_skill_damage);
        spawn_unit(&mut app, 200);
        spawn_unit(&mut app, 100);
        app.world_mut().write_message(SkillDamageReceived {
            skill_id: 28,
            level: 1,
            src_id: 100,
            target_id: 200,
            server_tick: 0,
            damage: 0,
            div: 1,
            type_: 0,
            src_delay: 0,
            dst_delay: 0,
            missed: false,
            level_display: SkillLevelDisplay::Level,
        });
        app.update();

        let messages = app.world().resource::<Messages<DisplayDamageNumber>>();
        let emitted: Vec<_> = messages.iter_current_update_messages().collect();
        assert_eq!(emitted.len(), 1);
        assert_eq!(emitted[0].damage_type, DamageDisplayType::Normal);
        assert_eq!(emitted[0].amount, 0);
    }

    #[test]
    fn skill_damage_spawns_effect_and_emits_damage_number() {
        let mut app = test_app();
        app.add_systems(Update, on_skill_damage);

        let target = spawn_unit(&mut app, 200);
        let _src = spawn_unit(&mut app, 100);

        app.world_mut().write_message(SkillDamageReceived {
            skill_id: 28, // AL_HEAL (seeded Target)
            missed: false,
            level: 1,
            src_id: 100,
            target_id: 200,
            server_tick: 0,
            damage: 123,
            div: 1,
            type_: 0,
            src_delay: 200,
            dst_delay: 100,
            level_display: SkillLevelDisplay::Level,
        });

        app.update();

        assert_eq!(active_effects(&mut app), 1, "one effect instance spawned");

        let messages = app
            .world_mut()
            .resource_mut::<Messages<DisplayDamageNumber>>();
        let mut cursor = messages.get_cursor();
        let emitted: Vec<_> = cursor.read(&messages).collect();
        assert_eq!(emitted.len(), 1, "one damage number emitted");
        assert_eq!(emitted[0].entity, target);
        assert_eq!(emitted[0].amount, 123);
        assert_eq!(emitted[0].delay_secs, 0.0, "div: 1 has no stagger");
    }

    #[test]
    fn acid_demonstration_damage_requests_the_camera_shake() {
        let mut app = test_app();
        app.add_systems(Update, on_skill_damage);

        let _target = spawn_unit(&mut app, 200);
        let _src = spawn_unit(&mut app, 100);

        app.world_mut().write_message(SkillDamageReceived {
            skill_id: 490, // CR_ACIDDEMONSTRATION -- EF_ACIDDEMON's 650 ms quake
            missed: false,
            level: 10,
            src_id: 100,
            target_id: 200,
            server_tick: 0,
            damage: 900,
            div: 10,
            type_: 0,
            src_delay: 0,
            dst_delay: 0,
            level_display: SkillLevelDisplay::Level,
        });

        app.update();

        let messages = app
            .world_mut()
            .resource_mut::<Messages<CameraShakeRequest>>();
        let mut cursor = messages.get_cursor();
        let emitted: Vec<_> = cursor.read(&messages).copied().collect();
        assert_eq!(
            emitted,
            vec![CameraShakeRequest {
                amplitude: 6.0,
                duration_secs: 0.65,
            }]
        );
    }

    #[test]
    fn meteor_damage_does_not_repeat_the_ground_burst() {
        let mut app = test_app();
        app.add_systems(Update, on_skill_damage);

        let _target = spawn_unit(&mut app, 200);
        let _src = spawn_unit(&mut app, 100);

        app.world_mut().write_message(SkillDamageReceived {
            skill_id: 83, // WZ_METEOR
            missed: false,
            level: 10,
            src_id: 100,
            target_id: 200,
            server_tick: 0,
            damage: 500,
            div: 1,
            type_: 0,
            src_delay: 0,
            dst_delay: 0,
            level_display: SkillLevelDisplay::Level,
        });

        app.update();

        assert_eq!(active_effects(&mut app), 0);
        assert!(app.world().resource::<Messages<PlaySkillSfx>>().is_empty());

        let vfx = app
            .world_mut()
            .resource_mut::<Messages<PlayProceduralVfx>>();
        let mut cursor = vfx.get_cursor();
        assert_eq!(cursor.read(&vfx).count(), 0);
    }

    #[test]
    fn multi_hit_skill_splits_damage_into_staggered_numbers() {
        let mut app = test_app();
        app.add_systems(Update, on_skill_damage);

        let target = spawn_unit(&mut app, 200);
        let _src = spawn_unit(&mut app, 100);

        app.world_mut().write_message(SkillDamageReceived {
            skill_id: 28, // AL_HEAL (seeded Target); catalog entry irrelevant here
            missed: false,
            level: 1,
            src_id: 100,
            target_id: 200,
            server_tick: 0,
            damage: 300,
            div: 3,
            type_: 0,
            src_delay: 0,
            dst_delay: 0,
            level_display: SkillLevelDisplay::Level,
        });

        app.update();

        assert_eq!(
            active_effects(&mut app),
            1,
            "STR effect still spawns once, not per hit"
        );

        let messages = app
            .world_mut()
            .resource_mut::<Messages<DisplayDamageNumber>>();
        let mut cursor = messages.get_cursor();
        let emitted: Vec<_> = cursor.read(&messages).collect();
        assert_eq!(emitted.len(), 3, "div: 3 emits three hits");
        assert_eq!(
            emitted.iter().map(|e| e.amount).sum::<i32>(),
            300,
            "hits sum to the total damage"
        );
        for e in &emitted {
            assert_eq!(e.entity, target);
        }
        assert_eq!(
            emitted.iter().map(|e| e.delay_secs).collect::<Vec<_>>(),
            vec![0.0, HIT_STAGGER_SECS, 2.0 * HIT_STAGGER_SECS],
            "hits stagger by increasing multiples of the const"
        );
    }

    #[test]
    fn split_hits_reinterprets_wire_negative_div_as_hit_count() {
        // aesir encodes negative hit counts for some skills (e.g. Fire Pillar
        // against player targets sends div: -3), which arrive over the u32
        // wire as u32::MAX - 2.
        let wire_div = (-3i32) as u32;
        let hits = split_hits(300, wire_div);
        assert_eq!(hits.len(), 3, "magnitude of -3 is 3 hits");
        assert_eq!(hits.iter().sum::<i32>(), 300);
    }

    #[test]
    fn split_hits_div_zero_is_a_single_hit() {
        let hits = split_hits(50, 0);
        assert_eq!(hits, vec![50]);
    }

    #[test]
    fn split_hits_absurd_div_is_clamped_to_max_hits() {
        let hits = split_hits(3200, 1000);
        assert_eq!(hits.len(), MAX_HITS as usize, "clamped to the sanity cap");
        assert_eq!(hits.iter().sum::<i32>(), 3200);
    }

    #[test]
    fn a_hit_without_animation_shows_only_its_number() {
        let mut app = test_app();
        app.add_systems(Update, on_skill_damage);
        spawn_unit(&mut app, 100);
        spawn_unit(&mut app, 200);
        let hit = |level_display| SkillDamageReceived {
            skill_id: NJ_KOUENKA,
            level: 1,
            src_id: 100,
            target_id: 200,
            server_tick: 0,
            damage: 100,
            div: 1,
            type_: 0,
            src_delay: 0,
            dst_delay: 0,
            missed: false,
            level_display,
        };

        app.world_mut()
            .write_message(hit(SkillLevelDisplay::NoAnimation));
        app.update();
        assert_eq!(active_effects(&mut app), 0);
        assert_eq!(
            app.world()
                .resource::<Messages<DisplayDamageNumber>>()
                .len(),
            1
        );

        app.world_mut()
            .write_message(hit(SkillLevelDisplay::Unleveled));
        app.update();
        assert_eq!(active_effects(&mut app), 1);
    }

    #[test]
    fn motion_only_skill_damage_swings_without_a_number() {
        let mut app = test_app();
        app.add_systems(Update, on_skill_damage);
        spawn_unit(&mut app, 200);
        let src = spawn_unit(&mut app, 100);

        app.world_mut().write_message(SkillDamageReceived {
            skill_id: 525,
            level: 1,
            src_id: 100,
            target_id: 200,
            server_tick: 0,
            damage: SkillDamageReceived::MOTION_ONLY,
            missed: false,
            div: 1,
            type_: 0,
            src_delay: 300,
            dst_delay: 0,
            level_display: SkillLevelDisplay::Level,
        });
        app.update();

        let world = app.world();
        assert!(world.resource::<Messages<DisplayDamageNumber>>().is_empty());
        assert!(
            world
                .get::<crate::domain::combat::components::AttackTimer>(src)
                .is_some()
        );
    }

    #[test]
    fn multi_hit_skill_rounds_remainder_onto_last_hit() {
        let mut app = test_app();
        app.add_systems(Update, on_skill_damage);

        let target = spawn_unit(&mut app, 200);
        let _src = spawn_unit(&mut app, 100);

        app.world_mut().write_message(SkillDamageReceived {
            skill_id: 28,
            level: 1,
            src_id: 100,
            target_id: 200,
            server_tick: 0,
            damage: 100,
            missed: false,
            div: 3,
            type_: 0,
            src_delay: 0,
            dst_delay: 0,
            level_display: SkillLevelDisplay::Level,
        });

        app.update();

        let messages = app
            .world_mut()
            .resource_mut::<Messages<DisplayDamageNumber>>();
        let mut cursor = messages.get_cursor();
        let emitted: Vec<_> = cursor.read(&messages).collect();
        assert_eq!(
            emitted.iter().map(|e| e.amount).collect::<Vec<_>>(),
            vec![33, 33, 34],
            "remainder lands on the last hit"
        );
        assert!(emitted.iter().all(|e| e.entity == target));
    }

    #[test]
    fn skill_damage_repeating_descriptor_spawns_no_effect_or_sound() {
        let mut app = test_app();
        app.add_systems(Update, on_skill_damage);

        let target = spawn_unit(&mut app, 200);
        let _src = spawn_unit(&mut app, 100);

        app.world_mut().write_message(SkillDamageReceived {
            skill_id: 89, // WZ_STORMGUST (seeded skills entry, repeating: true)
            missed: false,
            level: 10,
            src_id: 100,
            target_id: 200,
            server_tick: 0,
            damage: 80,
            div: 1,
            type_: 0,
            src_delay: 0,
            dst_delay: 0,
            level_display: SkillLevelDisplay::Level,
        });

        app.update();

        assert_eq!(
            active_effects(&mut app),
            0,
            "repeating skill damage spawns no per-tick STR effect"
        );

        let sfx = app.world_mut().resource_mut::<Messages<PlaySkillSfx>>();
        let mut sfx_cursor = sfx.get_cursor();
        assert_eq!(
            sfx_cursor.read(&sfx).count(),
            0,
            "repeating skill damage plays no per-tick sound"
        );

        let messages = app
            .world_mut()
            .resource_mut::<Messages<DisplayDamageNumber>>();
        let mut cursor = messages.get_cursor();
        let emitted: Vec<_> = cursor.read(&messages).collect();
        assert_eq!(emitted.len(), 1, "damage number still emitted");
        assert_eq!(emitted[0].entity, target);
        assert_eq!(emitted[0].amount, 80);
    }

    #[test]
    fn ground_skill_repeating_descriptor_spawns_no_effect() {
        let mut app = test_app();
        app.add_systems(Update, on_ground_skill);

        let _src = spawn_unit(&mut app, 100);

        app.world_mut().write_message(GroundSkillPlaced {
            skill_id: 89, // WZ_STORMGUST (seeded Ground, repeating: true)
            src_id: 100,
            level: 10,
            x: 40,
            y: 50,
            server_tick: 0,
        });

        app.update();

        assert_eq!(
            active_effects(&mut app),
            0,
            "repeating ground visuals belong to the skill-unit entity, not the trigger"
        );
    }

    #[test]
    fn ground_skill_non_repeating_descriptor_spawns_landing_effect_at_cell() {
        let mut app = test_app();
        // No non-repeating Ground skill is seeded in effects.ron today, so this
        // fabricates one to exercise the landing-flash path (e.g. Thunder Storm's
        // strike).
        app.insert_resource(skill_catalog(
            900_001,
            EffectDescriptor {
                visuals: vec![lifthrasir_data::Visual::Str("stonecurse.str".to_string())],
                placement: EffectPlacement::Ground,
                color: [1.0, 1.0, 1.0, 1.0],
                repeating: false,
                ..Default::default()
            },
        ));
        app.add_systems(Update, on_ground_skill);

        let _src = spawn_unit(&mut app, 100);

        app.world_mut().write_message(GroundSkillPlaced {
            skill_id: 900_001,
            src_id: 100,
            level: 10,
            x: 40,
            y: 50,
            server_tick: 0,
        });

        app.update();

        let positions = position_anchored(&mut app);
        assert_eq!(positions.len(), 1, "one landing effect spawned at the cell");
        assert_eq!(positions[0], spawn_coords_to_world_position(40, 50));
    }

    #[test]
    fn sprite_skill_damage_spawns_a_one_shot_sprite_on_the_target() {
        let mut app = test_app();
        app.insert_resource(skill_catalog(
            900_002,
            EffectDescriptor {
                visuals: vec![lifthrasir_data::Visual::Sprite("이팩트/poisonhit".into())],
                placement: EffectPlacement::Target,
                color: [1.0, 1.0, 1.0, 1.0],
                ..Default::default()
            },
        ));
        app.add_systems(Update, on_skill_damage);
        let target = spawn_unit(&mut app, 200);
        let _src = spawn_unit(&mut app, 100);

        app.world_mut().write_message(SkillDamageReceived {
            skill_id: 900_002,
            missed: false,
            level: 1,
            src_id: 100,
            target_id: 200,
            server_tick: 0,
            damage: 10,
            div: 1,
            type_: 0,
            src_delay: 0,
            dst_delay: 0,
            level_display: SkillLevelDisplay::Level,
        });
        app.update();

        let sprites: Vec<_> = app
            .world_mut()
            .query_filtered::<(&EffectSprite, &EffectAnchor), With<EffectSpriteOnce>>()
            .iter(app.world())
            .map(|(sprite, anchor)| (sprite.path.clone(), *anchor))
            .collect();
        assert_eq!(sprites.len(), 1);
        assert_eq!(sprites[0].0, "이팩트/poisonhit");
        assert!(matches!(sprites[0].1, EffectAnchor::Entity(e) if e == target));
    }

    #[test]
    fn sprite_ground_skill_spawns_a_one_shot_sprite_at_the_cell() {
        let mut app = test_app();
        app.insert_resource(skill_catalog(
            900_003,
            EffectDescriptor {
                visuals: vec![lifthrasir_data::Visual::Sprite("이팩트/quake".into())],
                placement: EffectPlacement::Ground,
                color: [1.0, 1.0, 1.0, 1.0],
                ..Default::default()
            },
        ));
        app.add_systems(Update, on_ground_skill);
        let _src = spawn_unit(&mut app, 100);

        app.world_mut().write_message(GroundSkillPlaced {
            skill_id: 900_003,
            src_id: 100,
            level: 1,
            x: 40,
            y: 50,
            server_tick: 0,
        });
        app.update();

        let anchors: Vec<_> = app
            .world_mut()
            .query_filtered::<&EffectAnchor, With<EffectSpriteOnce>>()
            .iter(app.world())
            .copied()
            .collect();
        let cell = spawn_coords_to_world_position(40, 50);
        assert!(matches!(anchors[..], [EffectAnchor::Position(p)] if p == cell));
    }

    #[test]
    fn meteor_falls_at_the_announced_cell_even_without_a_victim() {
        let mut app = test_app();
        app.add_systems(Update, on_ground_skill);

        let _src = spawn_unit(&mut app, 100);
        app.world_mut().write_message(GroundSkillPlaced {
            skill_id: 83, // WZ_METEOR
            src_id: 100,
            level: 10,
            x: 40,
            y: 50,
            server_tick: 0,
        });

        app.update();

        assert_eq!(
            position_anchored(&mut app),
            vec![spawn_coords_to_world_position(40, 50)]
        );
        let world = app.world_mut();
        let meteor = world.query::<&ActiveEffect>().single(world).unwrap();
        let path = world
            .resource::<AssetServer>()
            .get_path(meteor.effect.id())
            .unwrap();
        assert_eq!(path.to_string(), "ro://data/texture/effect/meteor1.str");
        assert_eq!(world.resource::<Messages<PlaySkillSfx>>().len(), 1);
    }

    #[test]
    fn heavens_drive_ground_cast_spawns_authored_str_at_cell() {
        let mut app = test_app();
        app.add_systems(Update, on_ground_skill);

        let _src = spawn_unit(&mut app, 100);
        app.world_mut().write_message(GroundSkillPlaced {
            skill_id: 91, // WZ_HEAVENDRIVE (seeded Ground, authored strfx)
            src_id: 100,
            level: 5,
            x: 40,
            y: 50,
            server_tick: 0,
        });

        app.update();

        assert_eq!(
            active_effects(&mut app),
            1,
            "one authored eruption at the announced cell"
        );
        let expected = spawn_coords_to_world_position(40, 50);
        assert_eq!(position_anchored(&mut app), vec![expected]);
    }

    #[test]
    fn heavens_drive_damage_defers_vfx_to_ground_event() {
        let mut app = test_app();
        app.add_systems(Update, on_skill_damage);

        let _target = spawn_unit(&mut app, 200);
        let _src = spawn_unit(&mut app, 100);

        app.world_mut().write_message(SkillDamageReceived {
            skill_id: 91, // WZ_HEAVENDRIVE (seeded Ground)
            missed: false,
            level: 5,
            src_id: 100,
            target_id: 200,
            server_tick: 0,
            damage: 500,
            div: 1,
            type_: 0,
            src_delay: 200,
            dst_delay: 100,
            level_display: SkillLevelDisplay::Level,
        });

        app.update();

        assert_eq!(active_effects(&mut app), 0, "no per-victim STR");

        let vfx = app
            .world_mut()
            .resource_mut::<Messages<PlayProceduralVfx>>();
        let mut cursor = vfx.get_cursor();
        assert_eq!(
            cursor.read(&vfx).count(),
            0,
            "Ground placement defers the burst to GroundSkillPlaced"
        );

        let numbers = app
            .world_mut()
            .resource_mut::<Messages<DisplayDamageNumber>>();
        let mut cursor = numbers.get_cursor();
        assert_eq!(
            cursor.read(&numbers).count(),
            1,
            "damage number still shows"
        );
    }

    #[test]
    fn desperado_plays_once_on_placement_even_without_a_hit() {
        let mut app = test_app();
        app.add_systems(Update, (on_ground_skill, on_skill_damage));
        let caster = spawn_unit(&mut app, 100);
        spawn_unit(&mut app, 200);

        app.world_mut().write_message(GroundSkillPlaced {
            skill_id: 516,
            src_id: 100,
            level: 10,
            x: 40,
            y: 50,
            server_tick: 0,
        });
        app.update();
        assert_eq!(
            position_anchored(&mut app),
            [spawn_coords_to_world_position(40, 50)]
        );

        app.world_mut().write_message(SkillDamageReceived {
            skill_id: 516,
            level: 10,
            src_id: 100,
            target_id: 200,
            server_tick: 1,
            damage: 120,
            div: 1,
            type_: 0,
            src_delay: 0,
            dst_delay: 0,
            missed: false,
            level_display: SkillLevelDisplay::Level,
        });
        app.update();

        let world = app.world_mut();
        let (sprite, anchor) = world
            .query_filtered::<(&EffectSprite, &EffectAnchor), With<EffectSpriteOnce>>()
            .single(world)
            .expect("one Desperado burst, unaffected by damage ticks");
        assert_eq!(sprite.path, "이팩트/데스페라도");
        assert!(
            matches!(anchor, EffectAnchor::Position(p) if *p == spawn_coords_to_world_position(40, 50))
        );
        let sounds: Vec<_> = world
            .resource_mut::<Messages<PlaySkillSfx>>()
            .drain()
            .collect();
        assert_eq!(sounds.len(), 1);
        assert_eq!(sounds[0].emitter, caster);
        assert_eq!(sounds[0].sound, "effect/데스페라도.wav");
    }

    #[test]
    fn warmth_plays_once_on_placement_not_on_refusal_or_damage_ticks() {
        for skill_id in 428..=430 {
            let mut app = test_app();
            app.add_systems(Update, (on_skill_effect, on_ground_skill, on_skill_damage));
            spawn_unit(&mut app, 100);
            spawn_unit(&mut app, 200);
            app.world_mut().write_message(SkillEffectShown {
                skill_id,
                src_id: 100,
                target_id: 100,
                level: 1,
                result: 0,
                level_display: SkillLevelDisplay::Level,
            });
            app.update();
            assert_eq!(active_effects(&mut app), 0);
            assert!(app.world().resource::<Messages<PlaySkillSfx>>().is_empty());

            app.world_mut().write_message(GroundSkillPlaced {
                skill_id,
                src_id: 100,
                level: 1,
                x: 40,
                y: 50,
                server_tick: 0,
            });
            for server_tick in 1..=2 {
                app.world_mut().write_message(SkillDamageReceived {
                    skill_id,
                    src_id: 100,
                    target_id: 200,
                    level: 1,
                    server_tick,
                    damage: 120,
                    div: 1,
                    type_: 0,
                    src_delay: 0,
                    dst_delay: 0,
                    missed: false,
                    level_display: SkillLevelDisplay::Level,
                });
            }
            app.update();
            assert_eq!(active_effects(&mut app), 1);
            assert_eq!(
                position_anchored(&mut app),
                [spawn_coords_to_world_position(40, 50)]
            );
            assert_eq!(app.world().resource::<Messages<PlaySkillSfx>>().len(), 1);
            assert_eq!(
                app.world()
                    .resource::<Messages<DisplayDamageNumber>>()
                    .len(),
                2
            );
        }
    }

    #[test]
    fn grand_cross_ground_event_spawns_one_effect_and_damage_ticks_add_nothing() {
        let mut app = test_app();
        app.add_systems(Update, (on_ground_skill, on_skill_damage));

        let src = spawn_unit(&mut app, 100);
        let target = spawn_unit(&mut app, 200);

        app.world_mut().write_message(GroundSkillPlaced {
            skill_id: 254, // CR_GRANDCROSS (seeded Ground, repeating: false)
            src_id: 100,
            level: 10,
            x: 40,
            y: 50,
            server_tick: 0,
        });
        app.update();

        assert_eq!(
            active_effects(&mut app),
            1,
            "one visual from the single ground event"
        );
        let expected = spawn_coords_to_world_position(40, 50);
        assert_eq!(position_anchored(&mut app), vec![expected]);

        // The three timed ticks across victims: damage numbers and caster
        // motion only, because Ground placement defers the visual to the
        // GroundSkillPlaced above.
        for tick in 0..3u64 {
            app.world_mut().write_message(SkillDamageReceived {
                skill_id: 254,
                missed: false,
                level: 10,
                src_id: 100,
                target_id: 200,
                server_tick: tick,
                damage: 120,
                div: 1,
                type_: 0,
                src_delay: 0,
                dst_delay: 0,
                level_display: SkillLevelDisplay::Level,
            });
        }
        app.update();

        assert_eq!(
            active_effects(&mut app),
            1,
            "damage ticks spawn no additional visual"
        );

        let effect_handle = {
            let world = app.world_mut();
            let mut query = world.query::<&ActiveEffect>();
            query
                .single(world)
                .expect("one Grand Cross effect")
                .effect
                .clone()
        };
        let path = app
            .world()
            .resource::<AssetServer>()
            .get_path(effect_handle.id())
            .expect("Grand Cross effect has an asset path");
        assert_eq!(path.to_string(), "ro://effects/grand_cross.strfx.ron");

        let numbers = app
            .world_mut()
            .resource_mut::<Messages<DisplayDamageNumber>>();
        let mut cursor = numbers.get_cursor();
        let emitted: Vec<_> = cursor.read(&numbers).collect();
        assert_eq!(emitted.len(), 3, "one damage number per tick");
        assert!(
            emitted
                .iter()
                .all(|e| e.entity == target && e.amount == 120)
        );

        let sfx = app.world_mut().resource_mut::<Messages<PlaySkillSfx>>();
        let mut sfx_cursor = sfx.get_cursor();
        let sounds: Vec<_> = sfx_cursor.read(&sfx).collect();
        assert_eq!(sounds.len(), 1, "only the landing sound; ticks are silent");
        assert_eq!(
            sounds[0].emitter, src,
            "landing sound anchors to the caster"
        );
    }

    #[test]
    fn unknown_skill_id_shows_damage_without_effect() {
        let mut app = test_app();
        app.add_systems(Update, on_skill_damage);

        let target = spawn_unit(&mut app, 200);
        let _src = spawn_unit(&mut app, 100);

        app.world_mut().write_message(SkillDamageReceived {
            skill_id: 999_999, // not in the catalog (e.g. Bash has no STR effect)
            missed: false,
            level: 1,
            src_id: 100,
            target_id: 200,
            server_tick: 0,
            damage: 50,
            div: 1,
            type_: 0,
            src_delay: 0,
            dst_delay: 0,
            level_display: SkillLevelDisplay::Level,
        });

        app.update();

        assert_eq!(
            active_effects(&mut app),
            0,
            "no STR effect for unknown skill"
        );

        let messages = app
            .world_mut()
            .resource_mut::<Messages<DisplayDamageNumber>>();
        let mut cursor = messages.get_cursor();
        let emitted: Vec<_> = cursor.read(&messages).collect();
        assert_eq!(emitted.len(), 1, "damage number still emitted");
        assert_eq!(emitted[0].entity, target);
        assert_eq!(emitted[0].amount, 50);
    }

    #[test]
    fn sound_only_skill_plays_sound_without_spawning_effect() {
        let mut app = test_app();
        app.add_systems(Update, on_skill_damage);

        // No shipped skill is sound-only anymore; seed a synthetic descriptor.
        let descriptor = EffectDescriptor {
            visuals: Vec::new(),
            sound: Some("effect/ef_bash.wav".to_string()),
            placement: EffectPlacement::Target,
            color: [1.0, 1.0, 1.0, 1.0],
            repeating: false,
            ..Default::default()
        };
        app.insert_resource(skill_catalog(9999, descriptor));

        let target = spawn_unit(&mut app, 200);
        let _src = spawn_unit(&mut app, 100);

        app.world_mut().write_message(SkillDamageReceived {
            skill_id: 9999,
            missed: false,
            level: 1,
            src_id: 100,
            target_id: 200,
            server_tick: 0,
            damage: 75,
            div: 1,
            type_: 0,
            src_delay: 0,
            dst_delay: 0,
            level_display: SkillLevelDisplay::Level,
        });

        app.update();

        assert_eq!(
            active_effects(&mut app),
            0,
            "no STR effect for a sound-only skill"
        );

        let sfx = app.world_mut().resource_mut::<Messages<PlaySkillSfx>>();
        let mut cursor = sfx.get_cursor();
        let emitted: Vec<_> = cursor.read(&sfx).collect();
        assert_eq!(emitted.len(), 1, "sound-only skill still plays its sound");
        assert_eq!(
            emitted[0].emitter, target,
            "sound anchors to the target unit"
        );
    }

    #[test]
    fn caster_placed_damage_skill_plays_once_on_the_caster() {
        let mut app = test_app();
        app.add_systems(Update, on_skill_damage);
        app.insert_resource(skill_catalog(
            9998,
            EffectDescriptor {
                visuals: vec![Visual::Str("raid.strfx.ron".to_string())],
                sound: Some("effect/ef_bash.wav".to_string()),
                placement: EffectPlacement::Caster,
                color: [1.0, 1.0, 1.0, 1.0],
                repeating: false,
                ..Default::default()
            },
        ));
        let caster = spawn_unit(&mut app, 100);
        spawn_unit(&mut app, 200);
        spawn_unit(&mut app, 300);
        let hit = |target_id| SkillDamageReceived {
            skill_id: 9998,
            missed: false,
            level: 1,
            src_id: 100,
            target_id,
            server_tick: 0,
            damage: 10,
            div: 1,
            type_: 0,
            src_delay: 0,
            dst_delay: 0,
            level_display: SkillLevelDisplay::Level,
        };

        app.world_mut().write_message(hit(200));
        app.world_mut().write_message(hit(300));
        app.update();
        app.world_mut().write_message(hit(300));
        app.update();

        let anchors: Vec<_> = app
            .world_mut()
            .query::<&EffectAnchor>()
            .iter(app.world())
            .map(|anchor| match anchor {
                EffectAnchor::Entity(entity) => Some(*entity),
                EffectAnchor::Position(_) => None,
            })
            .collect();
        assert_eq!(anchors, vec![Some(caster)], "one cast, one caster burst");
        let sfx = app.world().resource::<Messages<PlaySkillSfx>>();
        assert_eq!(sfx.get_cursor().read(sfx).count(), 1);
    }

    #[test]
    fn blood_drain_plays_on_the_caster_only_after_a_positive_hit() {
        use crate::domain::combat::components::AttackTimer;

        let mut app = test_app();
        app.add_systems(Update, on_skill_damage)
            .insert_resource(TimeUpdateStrategy::ManualDuration(Duration::ZERO))
            .insert_resource(skill_catalog(
                199,
                EffectDescriptor {
                    visuals: vec![Visual::Str("blood_drain.strfx.ron".to_string())],
                    placement: EffectPlacement::Caster,
                    ..Default::default()
                },
            ));
        let caster = spawn_unit(&mut app, 100);
        let target = spawn_unit(&mut app, 200);
        let mut numbers = app
            .world()
            .resource::<Messages<DisplayDamageNumber>>()
            .get_cursor();

        for (missed, damage, number, effects) in [
            (true, 10, Some((DamageDisplayType::Miss, 0)), 0),
            (false, 0, Some((DamageDisplayType::Normal, 0)), 0),
            (false, SkillDamageReceived::MOTION_ONLY, None, 0),
            (false, 10, Some((DamageDisplayType::Normal, 10)), 1),
        ] {
            app.world_mut().write_message(SkillDamageReceived {
                skill_id: 199,
                missed,
                level: 1,
                src_id: 100,
                target_id: 200,
                server_tick: 0,
                damage,
                div: 1,
                type_: 0,
                src_delay: 300,
                dst_delay: 0,
                level_display: SkillLevelDisplay::Level,
            });
            app.update();

            assert_eq!(
                active_effects(&mut app),
                effects,
                "missed={missed}, damage={damage}"
            );
            let mut emitted = numbers
                .read(app.world().resource::<Messages<DisplayDamageNumber>>())
                .map(|msg| (msg.entity, msg.damage_type, msg.amount));
            assert_eq!(
                emitted.next(),
                number.map(|(kind, amount)| (target, kind, amount))
            );
            assert_eq!(emitted.next(), None);
            assert!(app.world().get::<AttackTimer>(caster).is_some());
            app.world_mut().entity_mut(caster).remove::<AttackTimer>();
        }

        let anchor = app.world_mut().query::<&EffectAnchor>().single(app.world());
        assert!(matches!(anchor, Ok(EffectAnchor::Entity(entity)) if *entity == caster));
    }

    /// Plays `skill_id` as a single hit on a unit at `target_pos` with the real
    /// shader catalog loaded, returning where its procedural vfx anchored.
    fn procedural_anchor(skill_id: u32, target_pos: Vec3) -> Vec3 {
        let mut app = test_app();
        let ron = include_str!("../../../../../assets/data/ron/effects.ron");
        let asset = ron::from_str::<EffectDataAsset>(ron).expect("seed RON");
        app.insert_resource(ShaderFxCatalog::from_entries(asset.0.shader_fx))
            .add_systems(Update, on_skill_damage);
        let target = spawn_unit(&mut app, 200);
        app.world_mut()
            .entity_mut(target)
            .insert(Transform::from_translation(target_pos));
        spawn_unit(&mut app, 100);
        app.world_mut().write_message(SkillDamageReceived {
            skill_id,
            missed: false,
            level: 1,
            src_id: 100,
            target_id: 200,
            server_tick: 0,
            damage: 75,
            div: 1,
            type_: 0,
            src_delay: 0,
            dst_delay: 0,
            level_display: SkillLevelDisplay::Level,
        });
        app.update();

        let vfx = app.world().resource::<Messages<PlayProceduralVfx>>();
        let positions: Vec<_> = vfx.get_cursor().read(vfx).map(|m| m.position).collect();
        assert_eq!(
            positions.len(),
            1,
            "skill {skill_id} emits one procedural vfx"
        );
        positions[0]
    }

    #[test]
    fn ground_shader_effects_anchor_at_the_feet_and_bursts_at_the_body() {
        let target_pos = Vec3::new(3.0, 0.0, 7.0);
        assert_eq!(
            procedural_anchor(152, target_pos), // TF_THROWSTONE, a `ground` entry
            target_pos + Vec3::new(0.0, VFX_CENTER_HEIGHT, 0.0)
        );
        assert_eq!(
            procedural_anchor(11, target_pos), // MG_NAPALMBEAT, a burst
            target_pos + Vec3::new(0.0, VFX_BODY_HEIGHT, 0.0)
        );
    }

    #[test]
    fn procedural_skill_emits_vfx_without_spawning_effect() {
        let mut app = test_app();
        app.add_systems(Update, on_skill_damage);

        let target = spawn_unit(&mut app, 200);
        let target_pos = Vec3::new(3.0, 0.0, 7.0);
        app.world_mut()
            .entity_mut(target)
            .insert(Transform::from_translation(target_pos));
        let _src = spawn_unit(&mut app, 100);

        app.world_mut().write_message(SkillDamageReceived {
            skill_id: 11, // MG_NAPALMBEAT — procedural vfx "napalm_beat", no STR effect
            missed: false,
            level: 1,
            src_id: 100,
            target_id: 200,
            server_tick: 0,
            damage: 75,
            div: 1,
            type_: 0,
            src_delay: 0,
            dst_delay: 0,
            level_display: SkillLevelDisplay::Level,
        });

        app.update();

        assert_eq!(
            active_effects(&mut app),
            0,
            "procedural skill spawns no STR effect"
        );

        let vfx = app
            .world_mut()
            .resource_mut::<Messages<PlayProceduralVfx>>();
        let mut cursor = vfx.get_cursor();
        let emitted: Vec<_> = cursor.read(&vfx).collect();
        assert_eq!(emitted.len(), 1, "one procedural vfx emitted");
        assert_eq!(emitted[0].key, "napalm_beat");
        assert_eq!(
            emitted[0].position,
            target_pos + Vec3::new(0.0, VFX_BODY_HEIGHT, 0.0)
        );

        let damage = app
            .world_mut()
            .resource_mut::<Messages<DisplayDamageNumber>>();
        let mut damage_cursor = damage.get_cursor();
        assert_eq!(
            damage_cursor.read(&damage).count(),
            1,
            "damage number still emitted"
        );

        let sfx = app.world_mut().resource_mut::<Messages<PlaySkillSfx>>();
        let mut sfx_cursor = sfx.get_cursor();
        assert_eq!(
            sfx_cursor.read(&sfx).count(),
            1,
            "sound still played for the procedural skill"
        );
    }

    #[test]
    fn unknown_gid_is_a_noop() {
        let mut app = test_app();
        app.add_systems(Update, on_skill_damage);

        // No units spawned: the target gid resolves to nothing.
        app.world_mut().write_message(SkillDamageReceived {
            skill_id: 28,
            level: 1,
            src_id: 100,
            target_id: 200,
            server_tick: 0,
            damage: 50,
            missed: false,
            div: 1,
            type_: 0,
            src_delay: 0,
            dst_delay: 0,
            level_display: SkillLevelDisplay::Level,
        });

        app.update();

        assert_eq!(active_effects(&mut app), 0, "no effect for unknown gid");
    }

    #[test]
    fn special_effect_spawns_at_source_position() {
        let mut app = test_app();
        app.add_systems(Update, on_special_effect);

        let source_pos = Vec3::new(5.0, 0.0, 9.0);
        let source = spawn_unit(&mut app, 100);
        app.world_mut()
            .entity_mut(source)
            .insert(Transform::from_translation(source_pos));

        app.world_mut().write_message(SpecialEffectShown {
            source_id: 100,
            effect_id: 89, // EF_STORMGUST (seeded map entry)
        });

        app.update();

        let positions = position_anchored(&mut app);
        assert_eq!(positions.len(), 1, "one position-anchored effect spawned");
        assert_eq!(
            positions[0],
            source_pos + Vec3::new(0.0, VFX_CENTER_HEIGHT, 0.0)
        );
    }

    #[test]
    fn special_effect_reflect_shield_spawns_one_finite_effect_at_source() {
        assert_finite_special_effect_at_source(252, "ro://effects/reflect_shield.strfx.ron");
    }

    #[test]
    fn simultaneous_hp_and_sp_regen_follow_the_player_and_play_both_sounds() {
        let mut app = test_app();
        app.add_systems(Update, on_special_effect);
        let player = spawn_unit(&mut app, 100);
        for effect_id in [331, 332] {
            app.world_mut().write_message(SpecialEffectShown {
                source_id: 100,
                effect_id,
            });
        }
        app.update();

        let world = app.world_mut();
        let mut effects = world.query::<(&ActiveEffect, &EffectAnchor)>();
        assert_eq!(effects.iter(world).count(), 2);
        for (effect, anchor) in effects.iter(world) {
            assert!(!effect.repeating);
            assert!(matches!(anchor, EffectAnchor::Entity(e) if *e == player));
        }
        let sounds = world.resource::<Messages<PlaySkillSfx>>();
        assert_eq!(sounds.len(), 2);
    }

    #[test]
    fn special_effect_guard_spawns_one_finite_effect_at_source() {
        assert_finite_special_effect_at_source(336, "ro://effects/guard.strfx.ron");
    }

    #[test]
    fn kaite_reflection_and_kaupe_dodge_play_at_the_holder() {
        assert_finite_special_effect_at_source(438, "ro://effects/kaite_reflect.strfx.ron");
        assert_finite_special_effect_at_source(462, "ro://effects/kaupe_dodge.strfx.ron");
    }

    /// One `SpecialEffectShown` for a known proc id spawns exactly one
    /// non-repeating visual (no despawn timer) anchored at the resolved source
    /// body position.
    fn assert_finite_special_effect_at_source(effect_id: u32, expected_path: &str) {
        let mut app = test_app();
        app.add_systems(Update, on_special_effect);

        let source_pos = Vec3::new(5.0, 0.0, 9.0);
        let source = spawn_unit(&mut app, 100);
        app.world_mut()
            .entity_mut(source)
            .insert(Transform::from_translation(source_pos));

        app.world_mut().write_message(SpecialEffectShown {
            source_id: 100,
            effect_id,
        });
        app.update();

        let positions = position_anchored(&mut app);
        assert_eq!(positions.len(), 1, "one position-anchored effect spawned");
        assert_eq!(
            positions[0],
            source_pos + Vec3::new(0.0, VFX_CENTER_HEIGHT, 0.0)
        );

        let (repeating, has_lifetime, effect_handle) = {
            let world = app.world_mut();
            let mut query = world.query::<(&ActiveEffect, Option<&EffectLifetime>)>();
            let (active, lifetime) = query.single(world).expect("one special effect");
            (active.repeating, lifetime.is_some(), active.effect.clone())
        };
        assert!(!repeating, "proc flash must not repeat");
        assert!(!has_lifetime, "finite effect carries no despawn timer");

        let path = app
            .world()
            .resource::<AssetServer>()
            .get_path(effect_handle.id())
            .expect("special effect has an asset path");
        assert_eq!(path.to_string(), expected_path);
    }

    #[test]
    fn special_effect_repeating_effect_despawns_after_lifetime() {
        let mut app = test_app();
        app.add_systems(
            Update,
            (on_special_effect, despawn_finished_effects).chain(),
        );

        let source = spawn_unit(&mut app, 100);
        app.world_mut()
            .entity_mut(source)
            .insert(Transform::default());

        app.world_mut().write_message(SpecialEffectShown {
            source_id: 100,
            effect_id: 89, // EF_STORMGUST, repeating: true
        });

        // Warm-up: zero-delta update establishes the Time baseline and spawns
        // the effect (mirrors `systems.rs`'s `warm_up`).
        app.insert_resource(TimeUpdateStrategy::ManualDuration(Duration::ZERO));
        app.update();

        assert_eq!(
            active_effects(&mut app),
            1,
            "effect spawned before its lifetime expires"
        );

        // Advance past SPECIAL_EFFECT_LIFETIME_SECS in sub-max_delta steps
        // (mirrors `systems.rs`'s `advance`, staying under Time<Virtual>'s
        // default 0.25s max_delta clamp per step).
        let mut remaining = SPECIAL_EFFECT_LIFETIME_SECS + 0.5;
        while remaining > 0.0 {
            let dt = remaining.min(0.2);
            app.insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_secs_f32(
                dt,
            )));
            app.update();
            remaining -= dt;
        }

        assert_eq!(
            active_effects(&mut app),
            0,
            "repeating effect despawns once its lifetime expires"
        );
    }

    #[test]
    fn special_effect_unknown_effect_id_is_noop() {
        let mut app = test_app();
        app.add_systems(Update, on_special_effect);

        let source = spawn_unit(&mut app, 100);
        app.world_mut()
            .entity_mut(source)
            .insert(Transform::default());

        app.world_mut().write_message(SpecialEffectShown {
            source_id: 100,
            effect_id: 999_999, // not in the map catalog
        });

        app.update();

        assert_eq!(
            active_effects(&mut app),
            0,
            "no effect for unknown effect id"
        );
    }

    #[test]
    fn special_effect_unresolved_source_is_noop() {
        let mut app = test_app();
        app.add_systems(Update, on_special_effect);

        // No units spawned: source_id resolves to nothing.
        app.world_mut().write_message(SpecialEffectShown {
            source_id: 100,
            effect_id: 89,
        });

        app.update();

        assert_eq!(
            active_effects(&mut app),
            0,
            "no effect for unresolved source"
        );
    }
}
