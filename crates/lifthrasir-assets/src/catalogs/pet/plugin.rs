use super::asset::PetDataAsset;
use super::registry::PetDb;
use bevy::asset::LoadState;
use bevy::prelude::*;

#[derive(Resource)]
struct PetDataHandle(Handle<PetDataAsset>);

pub struct PetDbPlugin;

impl Plugin for PetDbPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Startup, start_loading_pet_data)
            .add_systems(Update, process_loaded_pet_data);
    }
}

fn start_loading_pet_data(mut commands: Commands, asset_server: Res<AssetServer>) {
    let handle = asset_server.load("ro://ron/pet_data.ron");
    commands.insert_resource(PetDataHandle(handle));
    debug!("Loading pet data RON");
}

fn process_loaded_pet_data(
    mut commands: Commands,
    handle: Option<Res<PetDataHandle>>,
    pet_assets: Res<Assets<PetDataAsset>>,
    asset_server: Res<AssetServer>,
) {
    let Some(handle) = handle else { return };

    if let LoadState::Failed(err) = asset_server.load_state(&handle.0) {
        error!(
            "Failed to load ro://ron/pet_data.ron: {err:?}. Run `cargo run -p ro-to-lifthrasir-cli -- convert --only pet` to regenerate it."
        );
        commands.remove_resource::<PetDataHandle>();
        return;
    }

    let Some(asset) = pet_assets.get(&handle.0) else {
        return;
    };

    commands.insert_resource(PetDb::from_data(asset.0.clone()));
    commands.remove_resource::<PetDataHandle>();
    debug!("PetDb created from RON");
}
