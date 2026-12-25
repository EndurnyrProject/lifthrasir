//! Opt-in content catalog resources, loaders, and lookups.

pub mod accessory;
pub mod effect;
pub mod item;
pub mod job;
pub mod map_alias;
pub mod pet;
mod plugin;
pub mod quest;
pub mod random_option;
pub mod shader_fx;
pub mod skill;
pub mod status;
pub mod weapon;

pub use accessory::{AccessoryDataAsset, AccessoryDb};
pub use effect::{EffectCatalog, EffectDataAsset};
pub use item::{ItemDataAsset, ItemDb};
pub use job::{JobDataAsset, JobSpriteRegistry};
pub use map_alias::{MapAliasAsset, MapAliases};
pub use pet::{PetDataAsset, PetDb};
pub use plugin::ContentCatalogPlugin;
pub use quest::{QuestAsset, QuestDb};
pub use random_option::{RandomOptionDataAsset, RandomOptionDb};
pub use shader_fx::ShaderFxCatalog;
pub use skill::{SkillCatalog, SkillDataAsset};
pub use status::{StatusIconCatalog, StatusIconDataAsset};
pub use weapon::{WeaponDataAsset, WeaponDb};
