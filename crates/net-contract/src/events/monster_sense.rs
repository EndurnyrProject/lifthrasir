use bevy::prelude::*;
use bevy_auto_plugin::prelude::auto_add_message;

/// What Sense (`WZ_ESTIMATION`) revealed about a monster. The caster receives it,
/// and so does every party member on the same map.
#[derive(Message, Debug, Clone, Copy, Default, PartialEq, Eq)]
#[auto_add_message(plugin = crate::NetContractPlugin)]
pub struct MonsterSensed {
    pub gid: u32,
    /// The monster's class, which names its sprite.
    pub class_id: u32,
    pub level: u32,
    /// Current HP. The maximum is not revealed.
    pub hp: u32,
    pub def: u32,
    pub mdef: u32,
    /// 0 small, 1 medium, 2 large.
    pub size: u32,
    /// RO race id: 0 formless through 10 player.
    pub race: u32,
    /// RO element id: 0 neutral through 9 undead. Its level is not revealed.
    pub element: u32,
    /// Percent of damage taken from each attack element, for element ids 1 (water)
    /// through 9 (undead) in order. 100 is normal, 0 is immune, negative heals.
    pub damage_taken: [i32; 9],
}
