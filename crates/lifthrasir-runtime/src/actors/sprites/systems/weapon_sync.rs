use std::collections::HashMap;

use bevy::prelude::*;
use bevy_auto_plugin::prelude::*;

use crate::actors::sprites::components::{BodyAttachPoint, HeadLayer, PlayerSprite, RenderLayer};
use crate::actors::sprites::layout::{ActionLayout, PlayerLayout};
use crate::actors::sprites::systems::head_sync::{head_billboard_delta, head_screen_offset};
use crate::actors::sprites::systems::set_layer_texture;
use crate::actors::{Direction, EquipmentSlot};
use crate::rendering::SpriteRenderingSystems;
use crate::rendering::billboard::EquipmentPreviewCamera;
use crate::rendering::constants::SPRITE_WORLD_SCALE;
use crate::rendering::layers::{
    LAYER_BODY, LAYER_CART, LAYER_SHIELD, Z_OFFSET_PER_LAYER, layer_depth_bias, layer_order,
};
use lifthrasir_assets::animation::asset::RoAnimationAsset;

type WeaponLayerQuery<'w, 's> = Query<
    'w,
    's,
    (
        &'static RenderLayer,
        &'static ChildOf,
        &'static MeshMaterial3d<StandardMaterial>,
        &'static mut Transform,
        &'static mut Visibility,
    ),
    // `Without<BodyAttachPoint>` keeps this mutable-`Transform` query disjoint
    // from `body_query`'s immutable `&Transform` (the body layer carries
    // `BodyAttachPoint`), avoiding a B0001 query-conflict panic at plugin init.
    (Without<HeadLayer>, Without<BodyAttachPoint>),
>;

/// Query filter for the camera whose rotation orients the weapon billboard,
/// excluding render layers and the equipment-window preview camera.
type CameraFilter = (
    With<Camera3d>,
    Without<RenderLayer>,
    Without<EquipmentPreviewCamera>,
);

/// Per-frame snapshot the body publishes for weapon/shield layers to align to.
struct BodyAnchor {
    attach_point: Vec2,
    frame_index: usize,
    layer_pos: Vec2,
    translation: Vec3,
}

fn is_weapon_slot(slot: EquipmentSlot) -> bool {
    matches!(slot, EquipmentSlot::Weapon | EquipmentSlot::Shield)
}

/// Synchronizes equipped weapons and shields to the body's displayed ACT frame.
#[auto_add_system(
    plugin = crate::actors::ActorRenderPlugin,
    schedule = Update,
    config(in_set = SpriteRenderingSystems::TransformUpdate, after = crate::actors::sprites::systems::body_sync::sync_player_body_layer)
)]
pub fn sync_weapon_layer(
    animations: Res<Assets<RoAnimationAsset>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    camera_query: Query<&Transform, CameraFilter>,
    parent_query: Query<&PlayerSprite>,
    body_query: Query<(&BodyAttachPoint, &ChildOf, &Transform), Without<HeadLayer>>,
    mut weapon_query: WeaponLayerQuery,
) {
    let Ok(camera_transform) = camera_query.single() else {
        return;
    };

    let body_anchors: HashMap<Entity, BodyAnchor> = body_query
        .iter()
        .map(|(attach, child_of, transform)| {
            (
                child_of.parent(),
                BodyAnchor {
                    attach_point: attach.attach_point,
                    frame_index: attach.frame_index,
                    layer_pos: attach.layer_pos,
                    translation: transform.translation,
                },
            )
        })
        .collect();

    for (render_layer, child_of, material_handle, mut transform, mut visibility) in
        weapon_query.iter_mut()
    {
        let Some(slot) = render_layer.equipment_slot else {
            continue;
        };

        if !is_weapon_slot(slot) {
            continue;
        }

        let Some(body_anchor) = body_anchors.get(&child_of.parent()) else {
            continue;
        };

        let Ok(ro_sprite) = parent_query.get(child_of.parent()) else {
            continue;
        };

        let Some(animation) = animations.get(&render_layer.animation) else {
            continue;
        };

        let action_index =
            PlayerLayout::validate_action_index(ro_sprite.action_index(), animation.actions.len());

        // The weapon ACT only carries frames for the stance/attack actions; for
        // every other action (idle, walk, ...) the frame has no parts. Hide the
        // layer then, so the last drawn sprite doesn't linger floating in place.
        let Some(frame) = animation.actions.get(action_index).and_then(|action| {
            let frame_index = body_anchor
                .frame_index
                .min(action.frames.len().saturating_sub(1));
            action.frames.get(frame_index)
        }) else {
            visibility.set_if_neq(Visibility::Hidden);
            continue;
        };

        let Some(part) = frame.parts.first() else {
            visibility.set_if_neq(Visibility::Hidden);
            continue;
        };

        visibility.set_if_neq(Visibility::Inherited);

        if let Some(texture) = animation.textures.get(part.texture_index) {
            set_layer_texture(&mut materials, &material_handle.0, texture);
        }

        let mut scale_x = part.scale.x * part.texture_size.x * SPRITE_WORLD_SCALE;
        let scale_y = part.scale.y * part.texture_size.y * SPRITE_WORLD_SCALE;

        if part.mirror {
            scale_x = -scale_x;
        }

        // Shield coordinates are already relative to the actor, even on frames with a neck anchor.
        let screen_offset = match (slot, frame.attach_point) {
            (EquipmentSlot::Weapon, Some(weapon_attach)) => {
                head_screen_offset(part.position, body_anchor.attach_point, weapon_attach)
            }
            _ => part.position,
        };
        let delta = head_billboard_delta(screen_offset, body_anchor.layer_pos) * SPRITE_WORLD_SCALE;
        let world_delta = camera_transform.rotation * delta.extend(0.0);

        let layer_gap = if slot == EquipmentSlot::Shield {
            // Sort in the body's billboard plane so camera rotation cannot reverse the order.
            if let Some(mut material) = materials.get_mut(&material_handle.0) {
                material.depth_bias = match ro_sprite.direction {
                    Direction::West
                    | Direction::NorthWest
                    | Direction::North
                    | Direction::NorthEast => {
                        layer_depth_bias(LAYER_CART).midpoint(layer_depth_bias(LAYER_BODY))
                    }
                    _ => layer_depth_bias(LAYER_SHIELD),
                };
            }
            0.0
        } else {
            (layer_order(render_layer.layer) as f32 - layer_order(LAYER_BODY) as f32)
                * Z_OFFSET_PER_LAYER
        };

        let current = *transform;
        transform.set_if_neq(Transform {
            scale: Vec3::new(scale_x, scale_y, 1.0),
            translation: body_anchor.translation + world_delta + Vec3::new(0.0, 0.0, layer_gap),
            ..current
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // Stored coordinates (Y negated during extraction, so Y is up). The body's
    // published attach data plays the same role for the weapon as it does for the
    // head, so the offset math is the head's math reused verbatim.
    const BODY_LAYER_POS: Vec2 = Vec2::new(0.0, 25.0);
    const BODY_ATTACH: Vec2 = Vec2::new(1.0, 56.0);
    const WEAPON_LAYER_POS: Vec2 = Vec2::new(-8.0, 40.0);
    const WEAPON_ATTACH: Vec2 = Vec2::new(1.0, 56.0);

    // Building the schedule with `sync_weapon_layer` panics with B0001 if its
    // `Transform` queries alias. The pure-helper tests never build the schedule,
    // so this guards the disjointness `WeaponLayerQuery`'s filter relies on.
    #[test]
    fn sync_weapon_layer_has_no_query_conflict() {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, bevy::asset::AssetPlugin::default()));
        app.init_asset::<RoAnimationAsset>();
        app.init_asset::<StandardMaterial>();
        app.add_systems(Update, sync_weapon_layer);
        app.update();
    }

    #[test]
    fn shield_uses_act_position_and_changes_depth_when_turning_in_combat() {
        use crate::actors::ActionType;
        use lifthrasir_assets::animation::asset::{ActionData, FrameData, FramePart};

        let mut app = App::new();
        app.init_resource::<Assets<RoAnimationAsset>>()
            .init_resource::<Assets<StandardMaterial>>()
            .add_systems(Update, sync_weapon_layer);
        let world = app.world_mut();
        world.spawn(Camera3d::default());
        let player = world.spawn(PlayerSprite::default()).id();
        // Swordsman and Guard, first west-facing combat stance frame.
        let body_pos = Vec2::new(-5.0, 26.0);
        let body = world
            .spawn((
                ChildOf(player),
                BodyAttachPoint {
                    layer_pos: body_pos,
                    attach_point: Vec2::new(12.0, 72.0),
                    frame_index: 0,
                },
                Transform::from_translation((body_pos * SPRITE_WORLD_SCALE).extend(0.0)),
            ))
            .id();
        let position = Vec2::new(-19.0, 47.0);
        let frame = FrameData {
            attach_point: Some(Vec2::new(1.0, 69.0)),
            parts: vec![FramePart {
                position,
                texture_index: 0,
                transform: Mat4::IDENTITY,
                scale: Vec2::ONE,
                texture_size: Vec2::ONE,
                color: Color::WHITE,
                mirror: true,
            }],
            ..default()
        };
        let mut actions = vec![ActionData::default(); 48];
        for action in &mut actions[32..48] {
            action.frames = vec![frame.clone(), FrameData::default()];
        }
        let animation = world
            .resource_mut::<Assets<RoAnimationAsset>>()
            .add(RoAnimationAsset {
                actions,
                layer: LAYER_SHIELD,
                textures: vec![Handle::default()],
                ..default()
            });
        let material = world
            .resource_mut::<Assets<StandardMaterial>>()
            .add(StandardMaterial {
                depth_bias: layer_depth_bias(LAYER_SHIELD),
                ..default()
            });
        let shield = world
            .spawn((
                ChildOf(player),
                RenderLayer::equipment(animation, LAYER_SHIELD, EquipmentSlot::Shield, vec![]),
                MeshMaterial3d(material.clone()),
                Transform::default(),
                Visibility::Hidden,
            ))
            .id();

        for action in [ActionType::ReadyFight, ActionType::Attack1] {
            for i in 0..8 {
                let mut sprite = app.world_mut().get_mut::<PlayerSprite>(player).unwrap();
                sprite.action_type = action;
                sprite.direction = Direction::from_u8(i);
                app.update();
                let world = app.world();
                let translation = world.get::<Transform>(shield).unwrap().translation;
                assert!(
                    translation
                        .truncate()
                        .abs_diff_eq(position * SPRITE_WORLD_SCALE, 1e-5),
                    "{translation:?}"
                );
                assert_eq!(
                    world.get::<Visibility>(shield),
                    Some(&Visibility::Inherited)
                );
                let bias = world
                    .resource::<Assets<StandardMaterial>>()
                    .get(&material)
                    .unwrap()
                    .depth_bias;
                let body_bias = layer_depth_bias(LAYER_BODY);
                if (2..=5).contains(&i) {
                    assert!(bias < body_bias, "{action:?} direction {i}");
                } else {
                    assert!(bias > body_bias, "{action:?} direction {i}");
                }
            }
        }

        app.world_mut()
            .get_mut::<BodyAttachPoint>(body)
            .unwrap()
            .frame_index = 1;
        app.update();
        assert_eq!(
            app.world().get::<Visibility>(shield),
            Some(&Visibility::Hidden)
        );
    }

    #[test]
    fn is_weapon_slot_matches_weapon_and_shield() {
        assert!(is_weapon_slot(EquipmentSlot::Weapon));
        assert!(is_weapon_slot(EquipmentSlot::Shield));
        assert!(!is_weapon_slot(EquipmentSlot::HeadTop));
        assert!(!is_weapon_slot(EquipmentSlot::Armor));
    }

    #[test]
    fn weapon_screen_offset_aligns_to_body_anchor() {
        let offset = head_screen_offset(WEAPON_LAYER_POS, BODY_ATTACH, WEAPON_ATTACH);
        let delta = head_billboard_delta(offset, BODY_LAYER_POS);

        // Attach points match, so the weapon sits at its own layer position; the
        // delta is purely the gap between that and the body's layer position.
        assert_eq!(offset, WEAPON_LAYER_POS);
        assert_eq!(delta, Vec2::new(-8.0, 15.0));
    }

    #[test]
    fn weapon_screen_offset_shifts_when_attach_points_differ() {
        let offset = head_screen_offset(WEAPON_LAYER_POS, BODY_ATTACH, Vec2::new(4.0, 60.0));

        // body_attach - weapon_attach = (-3, -4) applied to the layer position.
        assert_eq!(offset, Vec2::new(-11.0, 36.0));
    }
}
