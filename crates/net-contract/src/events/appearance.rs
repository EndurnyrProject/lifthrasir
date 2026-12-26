//! How a player is drawn beyond its equipment looks.

use bevy::prelude::*;
use bevy_auto_plugin::prelude::auto_add_message;

/// Persistent hat effects turned on or off on a unit. The effects not listed keep
/// their state. The server repeats every active one after the unit's spawn, and for
/// the local player on every map load.
#[derive(Message, Debug, Clone, PartialEq, Eq)]
#[auto_add_message(plugin = crate::NetContractPlugin)]
pub struct UnitHatEffectsChanged {
    pub gid: u32,
    pub enabled: bool,
    /// `HAT_EF_*` / `FOOTPRINT_EF_*` ids.
    pub effect_ids: Vec<u32>,
}

/// Whether the local player's costumes are hidden from everyone. Sent at login and
/// as the answer to [`HideCostumesRequested`](crate::commands::HideCostumesRequested).
#[derive(Message, Debug, Clone, Copy, PartialEq, Eq)]
#[auto_add_message(plugin = crate::NetContractPlugin)]
pub struct CostumesHiddenChanged {
    pub hidden: bool,
}
