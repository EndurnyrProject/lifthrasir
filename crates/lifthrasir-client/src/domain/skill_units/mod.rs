//! Server-authoritative ground-skill unit entities (Storm Gust, Ice Wall, ...).
//!
//! A `SkillUnitGroup` root owns `SkillUnitCell` children; both are driven purely
//! by the five skill-unit lifecycle messages and carry no client-side timers.
//! `spawn` builds the group/cell hierarchy and click colliders, `visuals`
//! attaches the persistent per-group or per-cell visual, `lifecycle` applies
//! server HP updates, caster-following moves and despawns, and `detonation` plays a trap's one-shot
//! burst when its group arrives in any phase other than `Active`.

pub mod components;
mod detonation;
mod lifecycle;
mod sage_fields;
mod spawn;
mod visuals;

#[cfg(test)]
mod tests;

pub use crate::domain::skill_units::components::{SkillUnitCell, SkillUnitGroup};

use bevy::prelude::*;

pub(crate) const TATAMI_GAESHI: u32 = 527;

/// Registers the skill-unit lifecycle systems. The lifecycle messages themselves
/// are registered by `NetContractPlugin`.
pub struct SkillUnitsPlugin;

impl Plugin for SkillUnitsPlugin {
    fn build(&self, app: &mut App) {
        // Despawn must run first: the chain's sync points make later systems see
        // deferred commands, so spawn-first would create the replacement root and
        // then despawn it by group id, permanently deleting the trap.
        app.add_plugins(MaterialPlugin::<sage_fields::SageFieldMaterial>::default())
            .add_systems(
                Update,
                (
                    lifecycle::despawn_skill_units,
                    spawn::spawn_skill_units,
                    lifecycle::update_skill_units,
                    lifecycle::move_skill_units,
                    detonation::spawn_trap_detonation,
                    sage_fields::initialize,
                    sage_fields::animate,
                )
                    .chain(),
            );
    }
}
