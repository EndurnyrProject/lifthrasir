//! Shared content inputs, paths, and asset preparation.

#[cfg(not(target_arch = "wasm32"))]
pub mod animation;
#[cfg(not(target_arch = "wasm32"))]
pub mod catalogs;
#[cfg(not(target_arch = "wasm32"))]
pub use catalogs::ContentCatalogPlugin;
#[cfg(not(target_arch = "wasm32"))]
pub mod effects;
#[cfg(not(target_arch = "wasm32"))]
pub mod loaders;
#[cfg(not(target_arch = "wasm32"))]
pub mod paths;
#[cfg(not(target_arch = "wasm32"))]
mod plugin;
#[cfg(not(target_arch = "wasm32"))]
pub use plugin::ContentAssetsPlugin;
#[cfg(not(target_arch = "wasm32"))]
pub mod settings;
#[cfg_attr(target_arch = "wasm32", path = "source/distribution_reader.rs")]
pub mod source;
#[cfg(not(target_arch = "wasm32"))]
pub mod sprite;

#[cfg(not(target_arch = "wasm32"))]
pub use settings::{SpriteProcessingSettings, Upscaling};
#[cfg(not(target_arch = "wasm32"))]
pub use sprite::Gender;
