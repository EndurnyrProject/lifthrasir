//! Assumptio's enlarged translucent copy of the live sprite.

use bevy::prelude::*;
use lifthrasir_runtime::actors::sprites::components::RenderLayer;
use lifthrasir_runtime::rendering::{layers::LAYER_SHADOW, set_layer_texture};

#[derive(Component)]
pub(crate) struct Assumptio;

#[derive(Component)]
pub(crate) struct Halo {
    owner: Entity,
}

/// Parent each copy to its sprite layer so it inherits pose, visibility and despawn.
/// Layers can load or change equipment after the status starts.
pub(crate) fn sync_assumptio(
    mut commands: Commands,
    actors: Query<(Entity, &Children), With<Assumptio>>,
    layers: Query<(
        &RenderLayer,
        &Mesh3d,
        &MeshMaterial3d<StandardMaterial>,
        Option<&Children>,
    )>,
    halos: Query<(Entity, &Halo, &MeshMaterial3d<StandardMaterial>)>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    for (entity, halo, _) in &halos {
        if !actors.contains(halo.owner) {
            commands.entity(entity).despawn();
        }
    }

    for (owner, children) in &actors {
        for child in children.iter() {
            let Ok((layer, mesh, handle, parts)) = layers.get(child) else {
                continue;
            };
            if layer.layer == LAYER_SHADOW {
                continue;
            }
            let Some(source) = materials.get(&handle.0) else {
                continue;
            };
            let Some(texture) = source.base_color_texture.clone() else {
                continue;
            };
            let existing =
                parts.and_then(|parts| parts.iter().find_map(|part| halos.get(part).ok()));
            if let Some((_, _, copy)) = existing {
                set_layer_texture(&mut materials, &copy.0, &texture);
                continue;
            }

            let depth_bias = source.depth_bias - 1.0;
            let material = materials.add(StandardMaterial {
                base_color: Color::srgba(1.0, 1.0, 1.0, 0.6),
                base_color_texture: Some(texture),
                depth_bias,
                alpha_mode: AlphaMode::Blend,
                unlit: true,
                cull_mode: None,
                ..default()
            });
            commands.spawn((
                Halo { owner },
                ChildOf(child),
                mesh.clone(),
                MeshMaterial3d(material),
                Transform::from_scale(Vec3::splat(1.15)),
                Pickable::IGNORE,
            ));
        }
    }
}
