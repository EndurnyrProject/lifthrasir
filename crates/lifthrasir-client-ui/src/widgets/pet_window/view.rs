//! Plain views of the Pet window: what each region shows, read from the pet's snapshot,
//! the catalogs and the bag. Nothing here touches the ECS.

use bevy::prelude::*;
use lifthrasir_assets::catalogs::pet::registry::PetHunger;
use lifthrasir_assets::catalogs::{ItemDb, PetDb};
use lifthrasir_assets::paths::item_icon_path;
use lifthrasir_client::domain::inventory::Inventory;
use lifthrasir_client::domain::pet::{LOYAL, MAX_INTIMACY, PET_INCUBATOR, PetState};
use lifthrasir_ui::rich_text::parse_color_codes;
use lifthrasir_ui::theme::ro_dark;
use net_contract::dto::{PetEvolution, PetSnapshot};

use crate::screens::shared::thousands;

/// Feeding above this hunger lowers intimacy.
const OVERFED: u32 = 90;
/// Feeding above this hunger earns less intimacy.
const FED: u32 = 75;
const STUFFED: Color = Color::srgb_u8(0x9f, 0xdc, 0xff);

/// The intimacy grades from the lowest, each with the intimacy it starts at.
pub const GRADES: [(&str, u32); 5] = [
    ("Awkward", 0),
    ("Shy", 100),
    ("Neutral", 250),
    ("Cordial", 750),
    ("Loyal", LOYAL),
];

fn grade(intimacy: u32) -> &'static str {
    GRADES
        .iter()
        .rev()
        .find(|(_, from)| intimacy >= *from)
        .map_or("", |(name, _)| name)
}

/// What the views read besides the snapshot.
#[derive(Clone, Copy, Default)]
pub struct Ctx<'a> {
    pub items: Option<&'a ItemDb>,
    pub pets: Option<&'a PetDb>,
    pub bag: Option<&'a Inventory>,
    pub renaming: bool,
}

impl Ctx<'_> {
    pub fn item_name(&self, id: u32) -> String {
        self.items
            .and_then(|items| items.name(id, true))
            .map_or_else(|| format!("Item #{id}"), str::to_owned)
    }

    pub fn species(&self, class_id: u32) -> String {
        self.pets
            .and_then(|pets| pets.species_name(class_id))
            .map_or_else(|| format!("Pet #{class_id}"), str::to_owned)
    }

    pub fn count(&self, item_id: u32) -> u32 {
        self.bag.map_or(0, |bag| {
            bag.iter()
                .filter(|item| item.item_id == item_id)
                .map(|item| u32::from(item.amount))
                .sum()
        })
    }
}

/// The bag index of an item, for the requests that name one.
pub fn index_of(bag: &Inventory, item_id: u32) -> Option<u32> {
    bag.iter()
        .find(|item| item.item_id == item_id)
        .map(|item| u32::from(item.index))
}

/// What the window says while no pet is out.
#[derive(Clone, Debug, PartialEq)]
pub struct RestView {
    pub title: String,
    pub text: String,
    pub hatch: String,
    pub can_hatch: bool,
}

pub fn rest(state: &PetState, ctx: &Ctx) -> RestView {
    let incubators = ctx.count(PET_INCUBATOR);
    let can_hatch = incubators > 0;
    let hatch = |what: &str| format!("Hatch {what} \u{b7} Pet Incubator \u{d7}{incubators}");
    match state.resting() {
        Some(pet) => RestView {
            title: format!("{} is in its egg", pet.name),
            text: format!(
                "Hunger and intimacy stay where they were. Hatch the egg with a Pet \
                 Incubator to bring {} back.",
                pet.name
            ),
            hatch: hatch(&pet.name),
            can_hatch,
        },
        None => RestView {
            title: "No pet with you".into(),
            text: "Tame a monster with a taming item, then hatch its egg with a Pet Incubator."
                .into(),
            hatch: hatch("an Egg"),
            can_hatch,
        },
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct PortraitView {
    pub level: u32,
    pub mood: &'static str,
    pub tone: Color,
}

pub fn portrait(pet: &PetSnapshot) -> PortraitView {
    let (mood, tone) = match PetHunger::of(pet.hunger) {
        PetHunger::VeryHungry => ("Starving", ro_dark::TONE_ERROR),
        PetHunger::Hungry => ("Hungry", ro_dark::TONE_ERROR),
        PetHunger::Neutral => ("Content", ro_dark::TONE_OK),
        PetHunger::Satisfied | PetHunger::Stuffed => ("Happy", ro_dark::TONE_OK),
    };
    PortraitView {
        level: pet.level,
        mood,
        tone,
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct NameView {
    pub name: String,
    pub species: String,
    pub can_rename: bool,
    pub renaming: bool,
}

pub fn name(pet: &PetSnapshot, ctx: &Ctx) -> NameView {
    NameView {
        name: pet.name.clone(),
        species: ctx.species(pet.class_id),
        can_rename: !pet.renamed,
        renaming: ctx.renaming && !pet.renamed,
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct CareView {
    pub grade: &'static str,
    pub intimacy: String,
    /// Percent of the intimacy bar.
    pub intimacy_fill: f32,
    pub hunger: u32,
    pub hunger_word: &'static str,
    pub hunger_tone: Color,
    /// What a starving pet risks.
    pub warning: Option<String>,
    pub feed: String,
    pub can_feed: bool,
    pub autofeed: bool,
    pub autofeed_available: bool,
    pub note: &'static str,
    pub note_tone: Color,
}

pub fn care(pet: &PetSnapshot, ctx: &Ctx) -> CareView {
    let hunger = PetHunger::of(pet.hunger);
    let (hunger_word, hunger_tone) = match hunger {
        PetHunger::VeryHungry => ("Very hungry", ro_dark::STATUS_FULL),
        PetHunger::Hungry => ("Hungry", ro_dark::STATUS_BUSY),
        PetHunger::Neutral => ("Fine", ro_dark::STATUS_ONLINE),
        PetHunger::Satisfied => ("Satisfied", ro_dark::STATUS_ONLINE),
        PetHunger::Stuffed => ("Stuffed", STUFFED),
    };
    let warning = (hunger == PetHunger::VeryHungry).then(|| {
        format!(
            "{} is starving and losing intimacy. At 0 it runs away for good.",
            pet.name
        )
    });
    let (note, note_tone) = if pet.hunger > OVERFED {
        (
            "Not hungry \u{b7} feeding now lowers intimacy",
            ro_dark::BRONZE_LIGHT,
        )
    } else if pet.hunger > FED {
        (
            "Nearly full \u{b7} feeding now earns less intimacy",
            ro_dark::BRONZE_LIGHT,
        )
    } else if pet.autofeed_enabled {
        ("Eats by itself when it gets hungry", ro_dark::FAINT)
    } else {
        ("Feed when it says it\u{2019}s hungry", ro_dark::FAINT)
    };
    let food = ctx.count(pet.food_item_id);
    CareView {
        grade: grade(pet.intimacy),
        intimacy: thousands(pet.intimacy.into()),
        intimacy_fill: pet.intimacy.min(MAX_INTIMACY) as f32 * 100.0 / MAX_INTIMACY as f32,
        hunger: pet.hunger,
        hunger_word,
        hunger_tone,
        warning,
        feed: format!(
            "Feed \u{b7} {} \u{d7}{food}",
            ctx.item_name(pet.food_item_id)
        ),
        can_feed: food > 0,
        autofeed: pet.autofeed_enabled,
        autofeed_available: pet.autofeed_available,
        note,
        note_tone,
    }
}

/// What the owner gains while the pet is out.
#[derive(Clone, Debug, PartialEq)]
pub struct BonusView {
    pub lines: Vec<String>,
    pub active: bool,
    pub note: String,
}

/// The bonus part of an egg's description: the lines under each "When intimacy is".
fn bonus_tiers(description: &[String]) -> Vec<(usize, Vec<String>)> {
    let mut tiers: Vec<(usize, Vec<String>)> = Vec::new();
    let mut open = false;
    for line in description {
        let plain: String = parse_color_codes(line, Color::WHITE)
            .into_iter()
            .map(|(_, text)| text)
            .collect();
        let plain = plain.trim();
        let named = plain
            .strip_prefix("When intimacy is ")
            .map(|rest| rest.trim_end_matches(':').trim());
        if let Some(named) = named {
            let tier = GRADES
                .iter()
                .position(|(grade, _)| grade.eq_ignore_ascii_case(named));
            open = tier.is_some();
            tiers.extend(tier.map(|tier| (tier, Vec::new())));
        } else if plain.starts_with("___") {
            open = false;
        } else if open
            && !plain.is_empty()
            && let Some((_, lines)) = tiers.last_mut()
        {
            lines.push(plain.to_owned());
        }
    }
    tiers
}

/// The bonus of the best grade the pet has reached, else the first one ahead.
fn bonus(pet: &PetSnapshot, ctx: &Ctx) -> Option<BonusView> {
    let egg = ctx.pets?.egg(pet.class_id)?;
    let tiers = bonus_tiers(ctx.items?.description(egg, true)?);
    let reached = tiers
        .iter()
        .filter(|(tier, _)| pet.intimacy >= GRADES[*tier].1)
        .max_by_key(|(tier, _)| *tier);
    if let Some((tier, lines)) = reached {
        let next = tiers.iter().map(|(tier, _)| *tier).filter(|at| at > tier);
        let note = match next.min() {
            Some(next) => format!("Grows at {} intimacy", GRADES[next].0),
            None => format!("Active while {} is {}", pet.name, GRADES[*tier].0),
        };
        return Some(BonusView {
            lines: lines.clone(),
            active: true,
            note,
        });
    }
    let (tier, lines) = tiers.into_iter().min_by_key(|(tier, _)| *tier)?;
    Some(BonusView {
        lines,
        active: false,
        note: format!("Starts working at {} intimacy", GRADES[tier].0),
    })
}

/// What the accessory card offers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Wear {
    TakeOff,
    PutOn,
}

#[derive(Clone, Debug, PartialEq)]
pub struct AccessoryView {
    pub name: String,
    pub icon: Option<String>,
    pub note: String,
    pub offer: Option<Wear>,
}

fn accessory(pet: &PetSnapshot, ctx: &Ctx) -> AccessoryView {
    if pet.accessory_item_id != 0 {
        let id = pet.accessory_item_id;
        return AccessoryView {
            name: ctx.item_name(id),
            icon: ctx
                .items
                .and_then(|items| items.icon_resource(id, true))
                .map(item_icon_path),
            note: "Just for looks".into(),
            offer: Some(Wear::TakeOff),
        };
    }
    let wearable = pet.wearable_item_id;
    let (note, offer) = if wearable == 0 {
        ("This pet wears no accessories".into(), None)
    } else if ctx.count(wearable) > 0 {
        (
            format!("You have a {} in your bag", ctx.item_name(wearable)),
            Some(Wear::PutOn),
        )
    } else {
        (format!("It can wear a {}", ctx.item_name(wearable)), None)
    };
    AccessoryView {
        name: "Nothing worn".into(),
        icon: None,
        note,
        offer,
    }
}

/// One evolution and what it still needs.
#[derive(Clone, Debug, PartialEq)]
pub struct EvolutionView {
    pub egg_item_id: u32,
    pub into: String,
    /// Each condition and whether it is met.
    pub needs: Vec<(String, bool)>,
    pub ready: bool,
}

fn evolution(pet: &PetSnapshot, evolution: &PetEvolution, ctx: &Ctx) -> EvolutionView {
    let into = ctx
        .pets
        .and_then(|pets| pets.species_name(pets.hatches(evolution.egg_item_id)?))
        .map_or_else(|| ctx.item_name(evolution.egg_item_id), str::to_owned);
    let mut needs = vec![("Loyal intimacy".to_owned(), pet.intimacy >= LOYAL)];
    if pet.accessory_item_id != 0 {
        needs.push(("Accessory taken off".into(), false));
    }
    needs.extend(evolution.materials.iter().map(|material| {
        (
            format!(
                "{} \u{d7}{}",
                ctx.item_name(material.item_id),
                material.amount
            ),
            ctx.count(material.item_id) >= material.amount,
        )
    }));
    EvolutionView {
        egg_item_id: evolution.egg_item_id,
        into,
        ready: needs.iter().all(|(_, met)| *met),
        needs,
    }
}

/// The cards under the pet.
#[derive(Clone, Debug, PartialEq)]
pub struct CardsView {
    pub bonus: Option<BonusView>,
    pub accessory: AccessoryView,
    pub evolutions: Vec<EvolutionView>,
}

pub fn cards(pet: &PetSnapshot, ctx: &Ctx) -> CardsView {
    CardsView {
        bonus: bonus(pet, ctx),
        accessory: accessory(pet, ctx),
        evolutions: pet
            .evolutions
            .iter()
            .map(|next| evolution(pet, next, ctx))
            .collect(),
    }
}
