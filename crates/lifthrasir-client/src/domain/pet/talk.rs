//! What pets say. The owner's client picks a line and the server relays its code, so
//! everyone in view reads the same line over the pet.

use std::time::Duration;

use bevy::prelude::*;
use lifthrasir_assets::catalogs::PetDb;
use lifthrasir_data::{PetAct, PetHunger};
use net_contract::dto::{PetAction, PetChange};
use net_contract::events::{PetIngress, PetIngressPayload};

use super::{PetIntent, PetNews, PetState, dispatch, receive};
use crate::domain::combat::components::AttackTimer;
use crate::domain::entities::character::components::status::CharacterStatus;
use crate::domain::entities::markers::{LocalPlayer, Pet};
use crate::domain::entities::registry::EntityRegistry;

/// A quiet pet speaks up after this long.
const IDLE_GAP: Duration = Duration::from_secs(60);
/// The least time between a line and one about hunting.
const HUNT_GAP: Duration = Duration::from_secs(20);
/// The owner is in danger under one part in this many of their HP.
const DANGER_PARTS: u32 = 4;

/// A pet in view said `text`.
#[derive(Message, Debug, Clone, PartialEq, Eq)]
pub struct PetSaid {
    pub pet: Entity,
    pub text: String,
}

pub(super) fn build(app: &mut App) {
    app.add_message::<PetSaid>().add_systems(
        Update,
        (speak.after(receive).before(dispatch), hear.after(receive))
            .run_if(resource_exists::<PetDb>),
    );
}

/// The code a line travels as: its number, then the hunger, then the act.
fn encode(line: usize, hunger: PetHunger, act: PetAct) -> u32 {
    line as u32 * 1000 + hunger as u32 * 100 + act as u32
}

fn decode(code: u32) -> Option<(usize, PetHunger, PetAct)> {
    Some((
        (code / 1000) as usize,
        *PetHunger::ALL.get((code / 100 % 10) as usize)?,
        *PetAct::ALL.get((code % 100) as usize)?,
    ))
}

/// What the pet noticed last.
#[derive(Default)]
struct Watch {
    level: u32,
    hp: u32,
    in_danger: bool,
    last_line: Duration,
}

impl Watch {
    /// What the owner's change of status gives the pet to talk about.
    fn owner(&mut self, status: &CharacterStatus) -> Option<PetAct> {
        let in_danger = status.hp > 0 && status.hp < status.max_hp / DANGER_PARTS;
        let act = if self.hp > 0 && status.hp == 0 {
            Some(PetAct::Dead)
        } else if self.level > 0 && status.base_level > self.level {
            Some(PetAct::LevelUp)
        } else if in_danger && !self.in_danger {
            Some(PetAct::Danger)
        } else {
            None
        };
        self.level = status.base_level;
        self.hp = status.hp;
        self.in_danger = in_danger;
        act
    }
}

fn trick_act(number: u32) -> PetAct {
    match number {
        0 | 1 => PetAct::Trick1,
        2 => PetAct::Trick2,
        3 => PetAct::Trick3,
        _ => PetAct::SpecialTrick,
    }
}

#[derive(bevy::ecs::system::SystemParam)]
struct Happenings<'w, 's> {
    news: MessageReader<'w, 's, PetNews>,
    ingress: MessageReader<'w, 's, PetIngress>,
    owner: Query<'w, 's, &'static CharacterStatus, With<LocalPlayer>>,
    attacks: Query<'w, 's, (), (With<LocalPlayer>, Changed<AttackTimer>)>,
}

fn speak(
    time: Res<Time<Real>>,
    state: Res<PetState>,
    pet_db: Res<PetDb>,
    mut happenings: Happenings,
    mut watch: Local<Watch>,
    mut intents: MessageWriter<PetIntent>,
) {
    let own_gid = state.pet().map(|pet| pet.gid);
    let told = happenings
        .news
        .read()
        .filter_map(|news| match news {
            PetNews::CameOut => Some(PetAct::Connect),
            PetNews::Fed { .. } => Some(PetAct::Feeding),
            _ => None,
        })
        .last();
    let did = happenings
        .ingress
        .read()
        .filter_map(|event| match event.payload {
            PetIngressPayload::Changed {
                gid,
                change: PetChange::Performed(number),
            } if Some(gid) == own_gid => Some(trick_act(number)),
            _ => None,
        })
        .last();
    let owner = happenings
        .owner
        .single()
        .ok()
        .and_then(|status| watch.owner(status));

    let now = time.elapsed();
    let Some(pet) = state.pet() else {
        watch.last_line = now;
        return;
    };
    let quiet = now.saturating_sub(watch.last_line);
    let hunting = quiet >= HUNT_GAP && !happenings.attacks.is_empty();
    let act = owner
        .or(did)
        .or(told)
        .or(hunting.then_some(PetAct::Hunting))
        .or((quiet >= IDLE_GAP).then_some(PetAct::Stand));
    let Some(act) = act else {
        return;
    };
    watch.last_line = now;
    let hunger = PetHunger::of(pet.hunger);
    let lines = pet_db.lines(pet.class_id, hunger, act);
    if lines.is_empty() {
        return;
    }
    // The clock's nanoseconds are random enough to pick a line.
    let line = now.subsec_nanos() as usize % lines.len();
    intents.write(PetIntent::Act(PetAction::Talk {
        data: encode(line, hunger, act),
    }));
}

fn hear(
    mut incoming: MessageReader<PetIngress>,
    registry: Res<EntityRegistry>,
    pets: Query<&Pet>,
    pet_db: Res<PetDb>,
    mut said: MessageWriter<PetSaid>,
) {
    for event in incoming.read() {
        let PetIngressPayload::Talked { gid, data } = event.payload else {
            continue;
        };
        let line = registry.get_entity(gid).and_then(|entity| {
            let pet = pets.get(entity).ok()?;
            let (line, hunger, act) = decode(data)?;
            let text = pet_db.lines(pet.class_id, hunger, act).get(line)?;
            Some(PetSaid {
                pet: entity,
                text: text.clone(),
            })
        });
        if let Some(line) = line {
            said.write(line);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_line_code_decodes_to_itself() {
        for hunger in PetHunger::ALL {
            for act in PetAct::ALL {
                assert_eq!(decode(encode(12, hunger, act)), Some((12, hunger, act)));
            }
        }
        // Codes of clients that mean something else by them.
        assert_eq!(decode(11), None);
        assert_eq!(decode(500), None);
    }

    #[test]
    fn the_owner_is_mourned_warned_and_cheered_once() {
        let status = |hp, base_level| CharacterStatus {
            hp,
            max_hp: 100,
            base_level,
            ..default()
        };
        let mut watch = Watch::default();
        // The first status after login is no level up.
        assert_eq!(watch.owner(&status(90, 10)), None);
        assert_eq!(watch.owner(&status(20, 10)), Some(PetAct::Danger));
        assert_eq!(watch.owner(&status(15, 10)), None);
        assert_eq!(watch.owner(&status(90, 11)), Some(PetAct::LevelUp));
        assert_eq!(watch.owner(&status(0, 11)), Some(PetAct::Dead));
        assert_eq!(watch.owner(&status(0, 11)), None);
    }
}
