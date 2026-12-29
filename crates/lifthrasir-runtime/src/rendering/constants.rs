/// Scale factor for converting RO sprite pixel coordinates to Bevy 3D world units
/// This factor is applied to both sprite dimensions and position offsets to maintain
/// correct spatial relationships in the 3D world
pub const SPRITE_WORLD_SCALE: f32 = 0.2;

/// Map and terrain constants
pub use ro_formats::CELL_SIZE;
