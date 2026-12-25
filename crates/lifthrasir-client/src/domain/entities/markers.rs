use bevy::prelude::{Component, Reflect};

/// Marker for the entity controlled by the local player
///
/// Only ONE entity in the world should have this marker.
/// Used by camera system and input systems.
#[derive(Component, Debug, Clone, Copy, Reflect)]
pub struct LocalPlayer;

/// Marker for other players' entities
#[derive(Component, Debug, Clone, Copy)]
pub struct RemotePlayer;

/// Marker for Non-Player Character entities
#[derive(Component, Debug, Clone, Copy)]
pub struct Npc;

/// A map warp NPC rendered with Ragnarok's EF_WARPZONE2 effect.
#[derive(Component, Debug, Clone, Copy)]
pub struct WarpZone;

/// Marker for Monster/mob entities
#[derive(Component, Debug, Clone, Copy)]
pub struct Mob;

/// Marker for boss-class monsters (MVPs and minibosses).
#[derive(Component, Debug, Clone, Copy)]
pub struct Boss;

/// Marker for monsters that attack players on sight.
#[derive(Component, Debug, Clone, Copy)]
pub struct Aggressive;

/// Marker for Homunculus entities (player's summoned creature)
#[derive(Component, Debug, Clone, Copy)]
pub struct Homunculus;

/// A pet and what decides its looks. Changing it redraws the pet.
#[derive(Component, Debug, Clone, Copy, PartialEq, Eq)]
pub struct Pet {
    pub class_id: u32,
    /// View id of the worn accessory, 0 for none.
    pub accessory_view: u32,
}

/// Marker for Mercenary entities (hired fighter)
#[derive(Component, Debug, Clone, Copy)]
pub struct Mercenary;

/// Marker for Elemental entities (summoned element)
#[derive(Component, Debug, Clone, Copy)]
pub struct Elemental;
