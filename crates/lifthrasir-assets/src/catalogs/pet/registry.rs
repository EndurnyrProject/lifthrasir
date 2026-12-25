use bevy::prelude::*;
pub use lifthrasir_data::PetHunger;
use lifthrasir_data::{PetAct, PetData};

/// Pet presentation: species names, what hatches from an egg, accessory looks and lines.
#[derive(Resource)]
pub struct PetDb {
    data: PetData,
}

impl PetDb {
    pub fn from_data(data: PetData) -> Self {
        Self { data }
    }

    /// The display name of a pet class.
    pub fn species_name(&self, class_id: u32) -> Option<&str> {
        let species = self.data.species.get(&class_id)?;
        (!species.name.is_empty()).then_some(species.name.as_str())
    }

    /// The class that hatches from an egg item.
    pub fn hatches(&self, egg_item_id: u32) -> Option<u32> {
        self.data.eggs.get(&egg_item_id).copied()
    }

    /// The egg item a pet class hatches from.
    pub fn egg(&self, class_id: u32) -> Option<u32> {
        let mut eggs = self.data.eggs.iter();
        eggs.find(|(_, class)| **class == class_id)
            .map(|(egg, _)| *egg)
    }

    /// The stem of the monster ACT that draws a pet wearing the accessory with this view.
    pub fn accessory_act(&self, view_id: u32) -> Option<&str> {
        self.data.accessories.get(&view_id).map(String::as_str)
    }

    /// What a pet of this class can say, empty when it has no lines for the occasion.
    pub fn lines(&self, class_id: u32, hunger: PetHunger, act: PetAct) -> &[String] {
        self.data
            .species
            .get(&class_id)
            .and_then(|species| self.data.talk.get(&species.talk))
            .and_then(|lines| lines.get(&hunger)?.get(&act))
            .map_or(&[], Vec::as_slice)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use lifthrasir_data::PetSpecies;
    use std::collections::BTreeMap;

    #[test]
    fn lines_resolve_through_the_species_talk_key() {
        let mut data = PetData::default();
        data.species.insert(
            1002,
            PetSpecies {
                name: "Poring".into(),
                talk: "poring".into(),
            },
        );
        data.talk.insert(
            "poring".into(),
            BTreeMap::from([(
                PetHunger::Hungry,
                BTreeMap::from([(PetAct::Stand, vec!["Food?".to_string()])]),
            )]),
        );
        let db = PetDb::from_data(data);

        assert_eq!(db.lines(1002, PetHunger::Hungry, PetAct::Stand), ["Food?"]);
        assert!(db.lines(1002, PetHunger::Hungry, PetAct::Dead).is_empty());
        assert!(db.lines(1, PetHunger::Hungry, PetAct::Stand).is_empty());
        assert_eq!(db.species_name(1002), Some("Poring"));
    }
}
