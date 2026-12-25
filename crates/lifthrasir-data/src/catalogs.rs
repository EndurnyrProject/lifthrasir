//! Content catalog definitions independent of runtime loading.

use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct JobData {
    /// Lua JobNameTable: job id -> sprite name (NPC + monster job sprites).
    pub npc_sprites: BTreeMap<u32, String>,
    /// Lua PCJobNameTable: job id -> display name.
    pub display_names: BTreeMap<u32, String>,
}

/// Per-item presentation metadata decoded from `iteminfo.lub`.
/// All strings are valid UTF-8 (EUC-KR decoded by the CLI converter).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ItemInfo {
    pub identified_name: String,
    pub identified_resource: String,
    pub identified_description: Vec<String>,
    pub unidentified_name: String,
    pub unidentified_resource: String,
    pub unidentified_description: Vec<String>,
    pub slot_count: u8,
}

/// Full item database: item id -> presentation metadata.
/// Keyed by `BTreeMap` for stable, key-ordered RON diffs.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ItemData {
    pub items: BTreeMap<u32, ItemInfo>,
}

/// Display text of one quest decoded from `OngoingQuests.lub`.
/// All strings are valid UTF-8 (EUC-KR decoded by the CLI converter).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct QuestText {
    pub title: String,
    pub description: Vec<String>,
    pub summary: String,
}

/// Quest text database: quest id -> display text.
/// Keyed by `BTreeMap` for stable, key-ordered RON diffs.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct QuestData {
    pub quests: BTreeMap<u32, QuestText>,
}

/// Random option display templates decoded from the client's
/// `enumvar.lub` + `addrandomoptionnametable.lub`.
///
/// Maps option id -> printf-style template with one `%d` for the rolled value
/// (for example `"STR + %d"` or `"ATK + %d%%"`). Keyed by `BTreeMap` for
/// stable, key-ordered RON diffs.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RandomOptionData {
    pub names: BTreeMap<u32, String>,
}

/// Accessory (headgear) sprite-name table decoded from `accessoryid.lub` + `accname.lub`.
/// Maps a view id to its sprite name (EUC-KR decoded, leading separator preserved verbatim).
/// Keyed by `BTreeMap` for stable, key-ordered RON diffs.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct AccessoryData {
    pub names: BTreeMap<u16, String>,
}

/// Map aliases from the retail `resnametable.txt`, as lowercase name stems.
///
/// A server map name in `maps` shows another map's converted glb, and one in
/// `minimaps` shows another map's minimap. Names with no row show themselves.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct MapAliasData {
    pub maps: BTreeMap<String, String>,
    pub minimaps: BTreeMap<String, String>,
}

impl MapAliasData {
    /// The map whose glb `name` loads.
    pub fn map<'a>(&'a self, name: &'a str) -> &'a str {
        self.maps.get(name).map_or(name, String::as_str)
    }

    /// The map whose minimap `name` shows.
    pub fn minimap<'a>(&'a self, name: &'a str) -> &'a str {
        self.minimaps.get(name).map_or(name, String::as_str)
    }
}

/// Weapon sprite/SFX metadata decoded from `weapontable.lub`.
/// Keyed by `BTreeMap`/`BTreeSet` for stable, key-ordered RON diffs.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct WeaponData {
    /// weapon view id -> sprite suffix (leading `_` included)
    pub names: BTreeMap<u16, String>,
    /// weapon view id -> hit wav filename
    pub hit_sounds: BTreeMap<u16, String>,
    /// weapon view ids that are bow-type
    pub bow_types: BTreeSet<u16>,
}

/// Per-skill presentation metadata decoded from `skillinfolist.lub` and `skilldescript.lub`.
/// All strings are valid UTF-8 (EUC-KR decoded by the CLI converter).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SkillMeta {
    /// SKID constant, e.g. "SM_BASH". Base for the icon filename.
    pub name: String,
    /// Display name, e.g. "Bash".
    pub display_name: String,
    /// Raw tooltip lines (color codes like ^RRGGBB kept; UI strips at render).
    pub description: Vec<String>,
    /// skillinfolist MaxLv.
    pub max_level: u8,
    /// skillinfolist SpAmount, per level (index 0 = level 1). Empty for passives / absent.
    pub sp_cost: Vec<u16>,
    /// skillinfolist AttackRange, per level (index 0 = level 1). Empty when absent.
    pub attack_range: Vec<u8>,
}

/// Full skill catalog: skill id -> presentation metadata.
/// Keyed by `BTreeMap` for stable, key-ordered RON diffs.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct SkillData {
    pub skills: BTreeMap<u32, SkillMeta>,
}

/// Per-status icon presentation: image and English display name, decoded from
/// the client's EFST icon tables. `image` is a bare retail TGA name under
/// `data/texture/effect/`, or, when it contains a `/`, a path from the `ro://`
/// root to a Lifthrasir-bundled icon.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct StatusIconEntry {
    pub image: String,
    pub name: String,
}

/// Full status icon catalog: EFST id -> icon presentation.
/// Keyed by `BTreeMap` for stable, key-ordered RON diffs.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct StatusIconData {
    pub icons: BTreeMap<u32, StatusIconEntry>,
}

/// How hungry a pet is, from starving to stuffed. It sets the gauge's word and which
/// lines the pet says. The order is part of the pet talk code clients exchange.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum PetHunger {
    VeryHungry,
    Hungry,
    Neutral,
    Satisfied,
    Stuffed,
}

impl PetHunger {
    pub const ALL: [Self; 5] = [
        Self::VeryHungry,
        Self::Hungry,
        Self::Neutral,
        Self::Satisfied,
        Self::Stuffed,
    ];

    /// The band of a hunger gauge at `hunger` (0 to 100).
    pub fn of(hunger: u32) -> Self {
        match hunger {
            0..=10 => Self::VeryHungry,
            11..=25 => Self::Hungry,
            26..=75 => Self::Neutral,
            76..=90 => Self::Satisfied,
            _ => Self::Stuffed,
        }
    }
}

/// What makes a pet talk. The order is part of the pet talk code clients exchange.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum PetAct {
    Feeding,
    Hunting,
    /// The owner is close to death.
    Danger,
    /// The owner died.
    Dead,
    /// Nothing happened for a while.
    Stand,
    /// The pet just came out.
    Connect,
    /// The owner gained a base level.
    LevelUp,
    Trick1,
    Trick2,
    Trick3,
    SpecialTrick,
}

impl PetAct {
    pub const ALL: [Self; 11] = [
        Self::Feeding,
        Self::Hunting,
        Self::Danger,
        Self::Dead,
        Self::Stand,
        Self::Connect,
        Self::LevelUp,
        Self::Trick1,
        Self::Trick2,
        Self::Trick3,
        Self::SpecialTrick,
    ];
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PetSpecies {
    /// Display name, e.g. "Poring".
    pub name: String,
    /// Key of its lines in [`PetData::talk`].
    pub talk: String,
}

/// What a species says, by hunger and by what happened.
pub type PetLines = BTreeMap<PetHunger, BTreeMap<PetAct, Vec<String>>>;

/// Pet presentation decoded from `petinfo.lub` and `pettalktable.xml`.
/// Keyed by `BTreeMap` for stable, key-ordered RON diffs.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PetData {
    /// class id -> species
    pub species: BTreeMap<u32, PetSpecies>,
    /// egg item id -> class id that hatches from it
    pub eggs: BTreeMap<u32, u32>,
    /// accessory view id -> stem of the monster ACT that draws the pet wearing it
    pub accessories: BTreeMap<u32, String>,
    /// species talk key -> its lines
    pub talk: BTreeMap<String, PetLines>,
}
