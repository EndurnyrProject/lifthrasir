//! The owner's pet, its egg list and what the owner can ask of it.

/// What the owner asks of the pet, the open egg list or a started catch.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PetAction {
    /// Throws the taming item in use at this monster.
    Catch {
        target_id: u32,
    },
    /// Hatches the egg at this inventory index of the open egg list.
    Hatch {
        index: u32,
    },
    /// Asks for a fresh [`PetSnapshot`].
    Status,
    Feed,
    Perform,
    ReturnToEgg,
    TakeOffAccessory,
    /// Puts on the accessory at this inventory index.
    PutOnAccessory {
        index: u32,
    },
    Rename {
        name: String,
    },
    /// Makes the pet talk. The clients agree on what `data` means.
    Talk {
        data: u32,
    },
    SetAutofeed {
        enabled: bool,
    },
    Evolve {
        egg_item_id: u32,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PetError {
    None,
    WrongChannel,
    NoPet,
    InvalidRequest,
    EvolutionFailed,
    EvolutionNoPet,
    EvolutionNoEgg,
    EvolutionNoRecipe,
    EvolutionMissingMaterials,
    EvolutionNotLoyal,
    Unknown(i32),
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct PetMaterial {
    pub item_id: u32,
    pub amount: u32,
}

/// A species the pet can grow into, named by its egg, and what that costs.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PetEvolution {
    pub egg_item_id: u32,
    pub materials: Vec<PetMaterial>,
}

/// The whole state of the owner's pet while it is out. Item ids are 0 for "none".
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PetSnapshot {
    pub gid: u32,
    pub name: String,
    /// The one rename is spent.
    pub renamed: bool,
    pub level: u32,
    /// 0 (starving) to 100 (stuffed).
    pub hunger: u32,
    /// 0 to 1000.
    pub intimacy: u32,
    pub accessory_item_id: u32,
    pub class_id: u32,
    pub autofeed_enabled: bool,
    pub autofeed_available: bool,
    pub food_item_id: u32,
    pub wearable_item_id: u32,
    pub evolutions: Vec<PetEvolution>,
}

/// A change of one pet, sent to everyone who sees it. Hunger, intimacy and `Egg` only
/// reach the owner.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PetChange {
    Appeared,
    Intimacy(u32),
    Hunger(u32),
    /// The view id of the worn accessory, 0 for none.
    Accessory(u32),
    /// The number of the trick, from 1.
    Performed(u32),
    /// The egg changed: on a hatch a [`PetSnapshot`] follows, else the pet is back in it.
    Egg,
}

/// An egg of the open egg list whose pet the server knows.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PetEgg {
    pub index: u32,
    pub name: String,
    pub level: u32,
    pub class_id: u32,
}
