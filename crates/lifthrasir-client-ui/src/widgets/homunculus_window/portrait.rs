//! Draws the companion's sprite on every [`Portrait`] node: the window's parchment
//! and the plate's avatar.

use bevy::prelude::*;
use lifthrasir_assets::{
    catalogs::JobSpriteRegistry,
    paths::{homunculus_action_path, homunculus_sprite_path},
};
use lifthrasir_client::domain::homunculus::HomunculusState;

use super::Portrait;
use crate::widgets::companion_portrait::{CompanionPortrait, PortraitAssets};

pub(super) fn update(
    state: Res<HomunculusState>,
    jobs: Option<Res<JobSpriteRegistry>>,
    mut assets: PortraitAssets,
    mut portrait: Local<CompanionPortrait>,
    mut nodes: Query<(&mut ImageNode, &mut Node), With<Portrait>>,
) {
    if nodes.is_empty() {
        return;
    }
    let id = state.snapshot().map_or(0, |s| s.appearance_id);
    let paths = |id| {
        let name = jobs
            .as_deref()
            .filter(|_| (6001..=6016).contains(&id))?
            .get_sprite_name(id)?;
        Some((homunculus_sprite_path(name), homunculus_action_path(name)))
    };
    portrait.show(id, paths, &mut assets, nodes.iter_mut());
}
