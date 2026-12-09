//! Retail `resnametable.txt` map aliases, converted by `convert-maps` into
//! `ro://maps/aliases.ron`.

use bevy::asset::LoadState;
use bevy::prelude::*;
use lifthrasir_data::MapAliasData;
use serde::Deserialize;

const PATH: &str = "ro://maps/aliases.ron";

#[derive(Asset, TypePath, Deserialize)]
#[serde(transparent)]
pub struct MapAliasAsset(pub MapAliasData);

/// Which converted map and minimap a server map name shows. Empty until the
/// catalog loads; an alias map requested before then fails as a missing glb.
#[derive(Resource, Debug, Default, Deref)]
pub struct MapAliases(pub MapAliasData);

#[derive(Resource)]
pub(super) struct MapAliasHandle(Handle<MapAliasAsset>);

pub(super) fn start_loading_map_aliases(mut commands: Commands, asset_server: Res<AssetServer>) {
    commands.insert_resource(MapAliasHandle(asset_server.load(PATH)));
}

pub(super) fn process_loaded_map_aliases(
    mut commands: Commands,
    handle: Option<Res<MapAliasHandle>>,
    assets: Res<Assets<MapAliasAsset>>,
    asset_server: Res<AssetServer>,
) {
    let Some(handle) = handle else { return };

    if let LoadState::Failed(err) = asset_server.load_state(&handle.0) {
        error!(
            "Failed to load {PATH}: {err:?}. Run `cargo run -p ro-to-lifthrasir-cli -- convert-maps` to regenerate it."
        );
        commands.remove_resource::<MapAliasHandle>();
        return;
    }

    let Some(asset) = assets.get(&handle.0) else {
        return;
    };
    commands.insert_resource(MapAliases(asset.0.clone()));
    commands.remove_resource::<MapAliasHandle>();
}
