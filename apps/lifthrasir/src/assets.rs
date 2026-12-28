//! Local installations retain the loose-folder and prioritized archive overlay.
use bevy::prelude::App;
use lifthrasir_assets::source::{
    AssetConfig, AssetsSection, register_ro_asset_source, setup_composite_source_from_config,
};
use std::sync::{Arc, RwLock};

/// Register the offline source before Bevy installs AssetPlugin.
pub fn configure_local(app: &mut App, assets: Option<AssetsSection>) -> Result<(), String> {
    let config = AssetConfig {
        assets: assets.ok_or("Local mode requires [assets]")?,
    };
    let source = setup_composite_source_from_config(&config).map_err(|e| e.to_string())?;
    register_ro_asset_source(app, Arc::new(RwLock::new(source)));
    Ok(())
}
