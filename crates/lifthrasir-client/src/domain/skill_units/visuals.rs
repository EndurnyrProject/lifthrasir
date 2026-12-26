//! Persistent visuals for ground-skill units.
//!
//! Visuals are attached as effect children of the group root (for a
//! `GroundAnchor::Group` skill like Storm Gust) or of each visible cell (for a
//! `GroundAnchor::Cell` skill like Ice Wall). Performance fields use
//! `GroundAnchor::Footprint` to cover even invisible gameplay cells. Visuals
//! are children rather than entity-anchored effects because `EffectAnchor::Entity`
//! only follows the anchor's transform and does not tear down when it dies; parenting
//! makes the recursive group despawn remove every visual, which is the invariant.

use bevy::light::NotShadowCaster;
use bevy::math::Affine2;
use bevy::mesh::ConeAnchor;
use bevy::prelude::*;
use lifthrasir_data::EffectDescriptor;
use lifthrasir_data::lif::LifProp;
use net_contract::dto::SkillUnitPhase;

use lifthrasir_runtime::effects::EffectAnchor;
use lifthrasir_runtime::effects::playback::{EffectStartDelay, spawn_effect};
use lifthrasir_runtime::effects::sprites::EffectSprite;
use lifthrasir_runtime::effects::{descriptor_tint, load_effect};
use lifthrasir_runtime::rendering::coordinates::RO_UNITS_PER_CELL;
use lifthrasir_runtime::world::LifPropRef;

/// The classic client's translucent frosted-ice texture (`ice.tga`) — the same
/// one it wraps around its hardcoded Ice Wall pillars. Its own alpha channel
/// (~0.8 average) provides the translucency under `AlphaMode::Blend`.
const CRYSTAL_TEXTURE: &str = "ro://data/texture/effect/ice.tga";
/// Main spike of the per-cell crystal cluster: base radius and height in world
/// units (a grid cell is 5.0 across, a character ~5.0 tall).
const CRYSTAL_RADIUS: f32 = 12.0;
const CRYSTAL_HEIGHT: f32 = 40.0;
/// How far the cluster is sunk into the ground (world down is `+Y`) so the cone
/// bases sit buried instead of hovering at the cell origin.
const CRYSTAL_SINK: f32 = 10.0;
/// Facet count per spike, low so the cones read as cut crystal, not smooth horns.
const CRYSTAL_FACETS: u32 = 6;
/// Side shards: scale relative to the main spike, horizontal offset from the
/// cell center, and outward lean in radians.
const CRYSTAL_SHARD_SCALE: f32 = 0.55;
const CRYSTAL_SHARD_OFFSET: f32 = 9.0;
const CRYSTAL_SHARD_TILT: f32 = 0.28;

/// Ground Drift's placement variant selects the native sphere ACT, including its tint.
pub(super) fn ground_drift_sprite(variant: u32) -> Option<&'static str> {
    match variant {
        0 => Some("이팩트/라이트닝스피어"), // Wind
        1 => Some("이팩트/블라인드스피어"), // Dark
        2 => Some("이팩트/포이즌스피어"),   // Poison
        3 => Some("이팩트/프리징스피어"),   // Water
        4 => Some("이팩트/플레어스피어"),   // Fire
        _ => None,
    }
}

pub(super) fn spawn_sprite_child(commands: &mut Commands, path: &str, tint: Color, parent: Entity) {
    let transform = if path == "이팩트/firewall" {
        // The ACT centers its frame; the visible flame extends 25 px below the pivot.
        Transform::from_xyz(0.0, 6.8, 0.0).with_scale(Vec3::splat(1.35))
    } else {
        Transform::default()
    };
    commands.spawn((
        EffectSprite {
            path: path.into(),
            tint,
        },
        transform,
        Visibility::default(),
        ChildOf(parent),
    ));
}

/// Spawn the descriptor's persistent visual as a child of `parent` (root or
/// cell), at the parent's origin. Preference order:
///   1. a converted glTF prop for a `Model` layer, only while its skill unit is
///      `Active` or `Captured` — `Used` and `Sprung` traps are no longer
///      physically on the ground;
///   2. a looping SPR/ACT sprite for a `Sprite` layer — Fire Wall and Fire
///      Pillar are sprite effects in the classic client, not STR ones;
///   3. an STR effect for a `Str` layer; Quagmire also draws a mud tile under it;
///   4. Sage's `Bespoke` fields use reference per-cell geometry;
///   5. for the `Bespoke("ice_wall")` descriptor (which the
///      classic client hardcodes and no STR exists for), a persistent
///      ice-crystal cluster tinted by the descriptor — `PlayProceduralVfx` is
///      fire-and-forget and cannot back a persistent wall cell, so the wall
///      lives here as a child that despawns with the group/cell.
///
/// A descriptor with none of those layers spawns nothing; the group is still
/// gameplay-relevant, so that is not an error.
pub(super) fn spawn_effect_child(
    commands: &mut Commands,
    asset_server: &AssetServer,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
    descriptor: &EffectDescriptor,
    phase: SkillUnitPhase,
    parent: Entity,
) {
    if let Some(model) = descriptor.model_path() {
        // The armed prop IS the physical trap, so it exists only while the trap is
        // physically on the ground: ACTIVE (armed) and CAPTURED (an Ankle Snare
        // still holding its victim). USED and SPRUNG draw nothing -- retail's
        // UNT_USED_TRAPS (140) has no entry in the client's skill-unit table.
        if !matches!(phase, SkillUnitPhase::Active | SkillUnitPhase::Captured) {
            return;
        }
        commands.spawn((
            LifPropRef(LifProp {
                model: format!("ro://models/{model}.glb"),
                anim_type: 0,
                anim_speed: 1.0,
            }),
            Transform::default(),
            Visibility::default(),
            ChildOf(parent),
        ));
        return;
    }

    if let Some(stem) = descriptor.sprite_stem() {
        spawn_sprite_child(commands, stem, descriptor_tint(descriptor), parent);
        return;
    }

    let quagmire = descriptor.bespoke_key() == Some("quagmire");
    if quagmire {
        spawn_quagmire_tile(commands, asset_server, meshes, materials, parent);
    }

    if let Some(handle) = load_effect(asset_server, descriptor) {
        let effect = spawn_effect(
            commands,
            handle,
            EffectAnchor::Position(Vec3::ZERO),
            descriptor.repeating,
            descriptor_tint(descriptor),
            None,
        );
        let mut effect = commands.entity(effect);
        effect.insert(ChildOf(parent));
        if quagmire {
            // Stagger the bubbles so the field doesn't pulse as one repeating grid.
            let delay = (parent.to_bits() % 11) as f32 * 0.08;
            effect.insert((
                Transform::from_xyz(0.0, 0.6, 0.0).with_scale(Vec3::splat(0.35)),
                EffectStartDelay(Timer::from_seconds(delay, TimerMode::Once)),
            ));
        }
        return;
    }

    if super::sage_fields::spawn(commands, descriptor, parent) {
        return;
    }

    if descriptor.bespoke_key() == Some("ice_wall") {
        spawn_vfx_crystal(
            commands,
            asset_server,
            meshes,
            materials,
            descriptor,
            parent,
        );
    }
}

/// Draw the mud beneath the native bubbles without covering neighboring cells.
fn spawn_quagmire_tile(
    commands: &mut Commands,
    asset_server: &AssetServer,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
    parent: Entity,
) {
    let mesh = meshes.add(
        Plane3d::default()
            .mesh()
            .size(RO_UNITS_PER_CELL, RO_UNITS_PER_CELL),
    );
    let material = materials.add(StandardMaterial {
        base_color_texture: Some(asset_server.load("ro://data/texture/effect/quagmire_a.bmp")),
        base_color: Color::srgba(1.0, 1.0, 1.0, 0.75),
        alpha_mode: AlphaMode::Blend,
        unlit: true,
        // Crop the circular texture to its filled center so adjoining tiles meet.
        uv_transform: Affine2::from_scale_angle_translation(
            Vec2::splat(0.5),
            0.0,
            Vec2::splat(0.25),
        ),
        ..default()
    });
    commands.spawn((
        Mesh3d(mesh),
        MeshMaterial3d(material),
        Transform::from_xyz(0.0, 0.1, 0.0),
        Pickable::IGNORE,
        NotShadowCaster,
        ChildOf(parent),
    ));
}

/// Spawn the persistent visual for a `Bespoke`-only ground descriptor: a faceted
/// ice-crystal cluster — one tall spike plus three shorter shards merged into a
/// single mesh — wrapped in the classic client's `ice.tga` and tinted by the
/// descriptor. The parent entity index seeds a per-cell yaw so adjacent wall
/// cells don't read as identical stamps; child hierarchy handles teardown when
/// the group/cell despawns.
fn spawn_vfx_crystal(
    commands: &mut Commands,
    asset_server: &AssetServer,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
    descriptor: &EffectDescriptor,
    parent: Entity,
) {
    let spike = |radius: f32, height: f32| {
        Mesh::from(
            Cone::new(radius, height)
                .mesh()
                .resolution(CRYSTAL_FACETS)
                .anchor(ConeAnchor::Base),
        )
    };

    let yaw = parent.index_u32() as f32 * 2.399;
    let mut mesh = spike(CRYSTAL_RADIUS, CRYSTAL_HEIGHT).rotated_by(Quat::from_rotation_y(yaw));
    for (i, angle) in [0.9f32, 3.1, 5.2].into_iter().enumerate() {
        let dir = Vec3::new((yaw + angle).cos(), 0.0, (yaw + angle).sin());
        let height = CRYSTAL_HEIGHT * CRYSTAL_SHARD_SCALE * (1.0 + 0.15 * i as f32);
        let shard = spike(CRYSTAL_RADIUS * CRYSTAL_SHARD_SCALE, height).transformed_by(
            Transform::from_translation(dir * CRYSTAL_SHARD_OFFSET).with_rotation(
                Quat::from_axis_angle(Vec3::Y.cross(dir), CRYSTAL_SHARD_TILT),
            ),
        );
        mesh.merge(&shard)
            .expect("cone meshes share one attribute layout");
    }
    // The cones are built along +Y with their bases at the cell origin. The
    // sink is baked into the vertices, not the entity transform, so the
    // spawned child stays at the cell origin.
    let mesh = mesh.translated_by(Vec3::NEG_Y * CRYSTAL_SINK);

    let material = materials.add(StandardMaterial {
        base_color: descriptor_tint(descriptor),
        base_color_texture: Some(asset_server.load(CRYSTAL_TEXTURE)),
        unlit: true,
        alpha_mode: AlphaMode::Blend,
        cull_mode: None,
        ..default()
    });

    commands.spawn((
        Mesh3d(meshes.add(mesh)),
        MeshMaterial3d(material),
        Transform::default(),
        Visibility::default(),
        // The visual must never swallow or block picking rays: the cell's flat
        // click collider (spawn::spawn_cell_collider) is the only click target.
        Pickable::IGNORE,
        ChildOf(parent),
    ));
}
