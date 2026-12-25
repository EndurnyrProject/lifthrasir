//! Draws a companion's sprite on portrait nodes, for the Homunculus and Pet windows.

use bevy::{
    asset::RenderAssetUsages,
    ecs::system::SystemParam,
    image::ImageSampler,
    prelude::*,
    render::render_resource::{Extent3d, TextureDimension, TextureFormat},
};
use lifthrasir_assets::{
    animation::converters::convert_sprite_frame_to_rgba,
    loaders::{RoActAsset, RoSpriteAsset},
};

/// What a portrait is drawn from.
#[derive(SystemParam)]
pub struct PortraitAssets<'w> {
    server: Res<'w, AssetServer>,
    sprites: Res<'w, Assets<RoSpriteAsset>>,
    acts: Res<'w, Assets<RoActAsset>>,
    images: ResMut<'w, Assets<Image>>,
}

/// The portrait of the companion `id`, loading until its image is there.
#[derive(Default)]
pub struct CompanionPortrait {
    id: u32,
    sources: Option<(Handle<RoSpriteAsset>, Handle<RoActAsset>)>,
    image: Option<Handle<Image>>,
}

impl CompanionPortrait {
    /// Shows companion `id` on every node, which stays hidden until the sprite is loaded.
    /// `paths` gives its SPR and ACT, or `None` while they are unknown.
    pub fn show<'a>(
        &mut self,
        id: u32,
        paths: impl FnOnce(u32) -> Option<(String, String)>,
        assets: &mut PortraitAssets,
        nodes: impl Iterator<Item = (Mut<'a, ImageNode>, Mut<'a, Node>)>,
    ) {
        if self.id != id {
            *self = Self { id, ..default() };
        }
        if self.sources.is_none()
            && let Some((spr, act)) = paths(id)
        {
            self.sources = Some((assets.server.load(spr), assets.server.load(act)));
        }
        if self.image.is_none()
            && let Some((spr, act)) = &self.sources
            && let (Some(spr), Some(act)) = (assets.sprites.get(spr), assets.acts.get(act))
        {
            self.image = idle_frame(spr, act).map(|pixels| assets.images.add(pixels));
        }
        let (handle, display) = match &self.image {
            Some(handle) => (handle.clone(), Display::Flex),
            None => (Handle::default(), Display::None),
        };
        for (mut image, mut node) in nodes {
            if image.image != handle {
                image.image = handle.clone();
            }
            if node.display != display {
                node.display = display;
            }
        }
    }
}

/// The largest layer of the first idle frame.
fn idle_frame(sprite: &RoSpriteAsset, act: &RoActAsset) -> Option<Image> {
    let frame = act
        .action
        .actions
        .first()
        .and_then(|action| action.animations.first())
        .into_iter()
        .flat_map(|frame| &frame.layers)
        .filter_map(|layer| {
            let index = usize::try_from(layer.sprite_index).ok()?;
            let index = index
                + if layer.sprite_type == 0 {
                    0
                } else {
                    usize::from(sprite.sprite.indexed_count)
                };
            sprite.sprite.frames.get(index)
        })
        .max_by_key(|frame| u32::from(frame.width) * u32::from(frame.height))?;
    let mut pixels = Image::new(
        Extent3d {
            width: u32::from(frame.width),
            height: u32::from(frame.height),
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        convert_sprite_frame_to_rgba(frame, sprite.sprite.palette.as_ref(), None),
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::default(),
    );
    pixels.sampler = ImageSampler::nearest();
    Some(pixels)
}
