//! Mirror Image's combat-only afterimage (roBrowserLegacy's MakeBlur5).

use bevy::prelude::*;
use lifthrasir_runtime::actors::sprites::components::RenderLayer;
use lifthrasir_runtime::rendering::{Billboard, EquipmentPreviewCamera, layers::LAYER_SHADOW};

use crate::domain::entities::character::states::AnimationState;

const SNAPSHOT_INTERVAL: f32 = 0.56;
const FADE_SECS: f32 = 0.4;
const START_ALPHA: f32 = 0.4;
const SIDE_OFFSET: f32 = 7.5;

#[derive(Component, Default)]
pub(crate) struct MirrorImage {
    next_snapshot: f32,
    left: bool,
}

#[derive(Component)]
pub(crate) struct MirrorGhost {
    owner: Entity,
    started: f32,
}

/// Snapshot visible sprite layers after their pose and world transforms update.
/// The copies are detached so they stay behind the character as it moves.
pub(crate) fn mirror_afterimages(
    mut commands: Commands,
    time: Res<Time>,
    mut actors: Query<(Entity, &AnimationState, &Children, &mut MirrorImage)>,
    cameras: Query<&Transform, (With<Camera3d>, Without<EquipmentPreviewCamera>)>,
    layers: Query<(
        &RenderLayer,
        &Mesh3d,
        &MeshMaterial3d<StandardMaterial>,
        &GlobalTransform,
        &InheritedVisibility,
    )>,
    ghosts: Query<(Entity, &MirrorGhost, &MeshMaterial3d<StandardMaterial>)>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    let now = time.elapsed_secs();
    for (entity, ghost, handle) in &ghosts {
        let progress = (now - ghost.started) / FADE_SECS;
        if progress >= 1.0 || !actors.contains(ghost.owner) {
            commands.entity(entity).despawn();
        } else if let Some(mut material) = materials.get_mut(&handle.0) {
            material.base_color = Color::srgba(1.0, 1.0, 1.0, START_ALPHA * (1.0 - progress));
        }
    }

    let right = cameras
        .single()
        .map_or(Vec3::ZERO, |camera| *camera.right());
    for (owner, state, children, mut mirror) in &mut actors {
        if !matches!(state, AnimationState::Attacking | AnimationState::Casting)
            || now < mirror.next_snapshot
        {
            continue;
        }
        // A copy at the same position is occluded by a stationary actor.
        let side = if mirror.left { -1.0 } else { 1.0 };
        let offset = right * SIDE_OFFSET * side;
        for child in children.iter() {
            let Ok((layer, mesh, handle, world, visible)) = layers.get(child) else {
                continue;
            };
            if layer.layer == LAYER_SHADOW || !visible.get() {
                continue;
            }
            let Some(material) = materials.get(&handle.0) else {
                continue;
            };
            let Some(texture) = material.base_color_texture.clone() else {
                continue;
            };
            // Sort behind the live sprite without disturbing layer order.
            let depth_bias = material.depth_bias - 1.0;
            let material = materials.add(StandardMaterial {
                base_color: Color::srgba(1.0, 1.0, 1.0, START_ALPHA),
                base_color_texture: Some(texture),
                depth_bias,
                alpha_mode: AlphaMode::Blend,
                unlit: true,
                cull_mode: None,
                ..default()
            });
            let mut pose = world.compute_transform();
            pose.translation += offset;
            commands.spawn((
                MirrorGhost {
                    owner,
                    started: now,
                },
                mesh.clone(),
                MeshMaterial3d(material),
                pose,
                GlobalTransform::from(pose),
                Visibility::Visible,
                InheritedVisibility::VISIBLE,
                Billboard,
                Pickable::IGNORE,
            ));
            mirror.next_snapshot = now + SNAPSHOT_INTERVAL;
        }
        if mirror.next_snapshot > now {
            mirror.left = !mirror.left;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use lifthrasir_runtime::rendering::layers::LAYER_BODY;
    use std::time::Duration;

    #[test]
    fn stationary_combat_pose_leaves_a_visible_copy_beside_the_actor() {
        let mut app = App::new();
        app.init_resource::<Time>()
            .init_resource::<Assets<StandardMaterial>>()
            .add_systems(Update, mirror_afterimages);
        let world = app.world_mut();
        let rotation = Quat::from_rotation_y(0.7);
        world.spawn((Camera3d::default(), Transform::from_rotation(rotation)));
        let actor = world
            .spawn((AnimationState::Attacking, MirrorImage::default()))
            .id();
        let material = world
            .resource_mut::<Assets<StandardMaterial>>()
            .add(StandardMaterial {
                base_color_texture: Some(Handle::default()),
                ..default()
            });
        world.spawn((
            ChildOf(actor),
            RenderLayer::body(Handle::default(), LAYER_BODY, vec![]),
            Mesh3d::default(),
            MeshMaterial3d(material),
            GlobalTransform::IDENTITY,
            InheritedVisibility::VISIBLE,
        ));
        app.update();

        let world = app.world_mut();
        let ghost = world
            .query_filtered::<&GlobalTransform, With<MirrorGhost>>()
            .single(world)
            .unwrap();
        assert!((ghost.translation().dot(rotation * Vec3::X)).abs() >= 5.0);
    }

    #[test]
    fn mirror_image_snapshots_combat_poses_and_fades_without_following() {
        let mut app = App::new();
        app.init_resource::<Time>()
            .init_resource::<Assets<StandardMaterial>>()
            .add_systems(Update, mirror_afterimages);
        let world = app.world_mut();
        let actor = world
            .spawn((AnimationState::Walking, MirrorImage::default()))
            .id();
        let original = world
            .resource_mut::<Assets<StandardMaterial>>()
            .add(StandardMaterial {
                base_color_texture: Some(Handle::default()),
                ..default()
            });
        let position = Vec3::new(5.0, 7.5, 0.0);
        let layer = world
            .spawn((
                ChildOf(actor),
                RenderLayer::body(Handle::default(), LAYER_BODY, vec![]),
                Mesh3d::default(),
                MeshMaterial3d(original.clone()),
                GlobalTransform::from_translation(position),
                InheritedVisibility::VISIBLE,
            ))
            .id();
        let mut ghosts = world.query_filtered::<
            (Entity, &GlobalTransform, &MeshMaterial3d<StandardMaterial>),
            With<MirrorGhost>,
        >();
        app.update();
        assert_eq!(
            ghosts.iter(app.world()).count(),
            0,
            "walking alone leaves no copy"
        );

        app.world_mut()
            .entity_mut(actor)
            .insert(AnimationState::Attacking);
        app.update();
        let (ghost, pose, material) = ghosts.single(app.world()).unwrap();
        assert_eq!(pose.translation(), position);
        let material = material.0.clone();
        assert_ne!(material, original);

        let world = app.world_mut();
        world
            .entity_mut(layer)
            .insert(GlobalTransform::from_translation(Vec3::ZERO));
        world
            .resource_mut::<Time>()
            .advance_by(Duration::from_millis(200));
        app.update();
        let (still_ghost, pose, _) = ghosts.single(app.world()).unwrap();
        assert_eq!(still_ghost, ghost);
        assert_eq!(pose.translation(), position);
        let materials = app.world().resource::<Assets<StandardMaterial>>();
        assert_eq!(
            materials.get(&material).unwrap().base_color,
            Color::srgba(1.0, 1.0, 1.0, 0.2)
        );
        assert_eq!(materials.get(&original).unwrap().base_color, Color::WHITE);

        app.world_mut()
            .resource_mut::<Time>()
            .advance_by(Duration::from_millis(200));
        app.update();
        assert_eq!(ghosts.iter(app.world()).count(), 0);
    }
}
