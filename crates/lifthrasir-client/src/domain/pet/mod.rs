//! The player's pet: its state, the open egg list, a running catch and the requests the
//! player makes. [`actor`] draws every pet in view and [`talk`] gives them lines.

use std::time::Duration;

use bevy::ecs::system::SystemParam;
use bevy::prelude::*;
use net_contract::{
    commands::{LeaveZone, PetCommand},
    dto::{PetAction, PetChange, PetEgg, PetError, PetSnapshot},
    events::{PetIngress, PetIngressPayload as Ingress, PetSendFailed, ZoneDisconnected},
    state::ZoneSessionGeneration,
};

use crate::domain::{
    entities::{components::EntityName, registry::EntityRegistry},
    input::TargetingMode,
    system_sets::EntityLifecycleSystems,
};

mod actor;
mod talk;
pub use actor::PetTrick;
pub use talk::PetSaid;

/// The item that opens the egg list.
pub const PET_INCUBATOR: u32 = 643;
/// The most a pet's intimacy reaches.
pub const MAX_INTIMACY: u32 = 1000;
/// The intimacy from which a pet is Loyal. Evolving needs it.
pub const LOYAL: u32 = 910;

const TIMEOUT: Duration = Duration::from_secs(5);
const NO_ANSWER: &str = "The server did not answer";

pub struct PetPlugin;

impl Plugin for PetPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<PetState>()
            .add_message::<PetIntent>()
            .add_message::<PetNews>()
            .add_message::<PetWindowRequested>()
            .add_systems(
                Update,
                (receive, dispatch)
                    .chain()
                    .after(EntityLifecycleSystems::Despawning),
            );
        actor::build(app);
        talk::build(app);
    }
}

/// What the player asks for.
#[derive(Message, Debug, Clone, PartialEq, Eq)]
pub enum PetIntent {
    Act(PetAction),
    /// Puts the egg list away.
    CloseEggs,
    /// Puts the outcome of a catch away.
    CloseCatch,
}

/// The player clicked their own pet.
#[derive(Message, Debug, Clone, Copy, PartialEq, Eq)]
pub struct PetWindowRequested;

/// Something the player should hear about.
#[derive(Message, Debug, Clone, PartialEq, Eq)]
pub enum PetNews {
    /// The pet is out where there was none.
    CameOut,
    /// The server did what was asked. `name` is the pet's name at that moment.
    Completed {
        name: String,
        action: PetAction,
    },
    Rejected {
        action: PetAction,
        error: PetError,
    },
    /// The request never made it, or was never answered.
    Failed(String),
    Fed {
        name: String,
        food_item_id: u32,
        /// How much intimacy the meal gave or cost, when known.
        intimacy: Option<i32>,
        /// Autofeed did it.
        by_itself: bool,
    },
    OutOfFood {
        food_item_id: u32,
    },
    RanAway {
        name: String,
    },
}

/// The pet that went back into its egg.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RestingPet {
    pub name: String,
}

/// The open egg list. `eggs` holds only the `indexes` whose pet is known.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct EggOffer {
    pub indexes: Vec<u32>,
    pub eggs: Vec<PetEgg>,
}

/// A thrown taming item.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Catch {
    /// The monster's name, empty when unknown.
    pub target: String,
    /// `None` while the server has not answered.
    pub won: Option<bool>,
}

struct Pending {
    id: u64,
    action: PetAction,
    deadline: Duration,
}

#[derive(Resource, Default)]
pub struct PetState {
    generation: ZoneSessionGeneration,
    pet: Option<PetSnapshot>,
    resting: Option<RestingPet>,
    offer: Option<EggOffer>,
    catch: Option<Catch>,
    /// The request behind `catch` while it is unanswered.
    throw: Option<Pending>,
    mutation: Option<Pending>,
    /// Sequence of the newest snapshot, or of the removal that outdated it.
    last_state: Option<u32>,
    /// Sequence of the newest hunger or intimacy change.
    last_change: Option<u32>,
    wants_status: bool,
    serial: u64,
}

impl PetState {
    /// The pet while it is out.
    pub fn pet(&self) -> Option<&PetSnapshot> {
        self.pet.as_ref()
    }

    /// The pet last put away, while none is out.
    pub fn resting(&self) -> Option<&RestingPet> {
        self.resting.as_ref()
    }

    pub fn offer(&self) -> Option<&EggOffer> {
        self.offer.as_ref()
    }

    pub fn catch(&self) -> Option<&Catch> {
        self.catch.as_ref()
    }

    /// Whether a request still waits for its answer.
    pub fn is_busy(&self) -> bool {
        self.mutation.is_some()
    }

    fn name(&self) -> String {
        self.pet
            .as_ref()
            .map(|pet| pet.name.clone())
            .unwrap_or_default()
    }

    fn is_newer(&self, sequence: u32) -> bool {
        self.last_state.is_none_or(|last| sequence > last)
    }

    fn show(&mut self, sequence: u32, pet: &PetSnapshot, news: &mut MessageWriter<PetNews>) {
        if !self.is_newer(sequence) {
            return;
        }
        // A change that overtook this snapshot is not in it.
        self.wants_status |= self.last_change.is_some_and(|last| last > sequence);
        self.last_state = Some(sequence);
        // The server keeps a pet that ran away in the world until the next map.
        if pet.intimacy == 0 {
            self.pet = None;
            return;
        }
        if self.pet.is_none() {
            news.write(PetNews::CameOut);
        }
        self.resting = None;
        self.pet = Some(pet.clone());
    }

    /// Applies a change of the player's own pet. Returns how much intimacy it moved.
    fn change(
        &mut self,
        sequence: u32,
        gid: u32,
        change: PetChange,
        news: &mut MessageWriter<PetNews>,
    ) -> Option<i32> {
        if matches!(change, PetChange::Hunger(_) | PetChange::Intimacy(_)) {
            self.last_change = self.last_change.max(Some(sequence));
        }
        if !self.is_newer(sequence) {
            return None;
        }
        let pet = self.pet.as_mut().filter(|pet| pet.gid == gid)?;
        match change {
            PetChange::Hunger(hunger) => pet.hunger = hunger,
            PetChange::Intimacy(0) => {
                let name = self.name();
                self.leave(sequence);
                news.write(PetNews::RanAway { name });
            }
            PetChange::Intimacy(intimacy) => {
                let moved = intimacy as i32 - pet.intimacy as i32;
                pet.intimacy = intimacy;
                return Some(moved);
            }
            PetChange::Egg => {
                self.resting = Some(RestingPet { name: self.name() });
                self.leave(sequence);
            }
            PetChange::Appeared | PetChange::Accessory(_) | PetChange::Performed(_) => {}
        }
        None
    }

    fn leave(&mut self, sequence: u32) {
        self.pet = None;
        self.last_state = Some(sequence);
    }

    fn answer(
        &mut self,
        id: u64,
        success: bool,
        error: PetError,
        news: &mut MessageWriter<PetNews>,
    ) {
        let Some(done) = self.mutation.take_if(|pending| pending.id == id) else {
            return;
        };
        if error == PetError::NoPet {
            self.pet = None;
        }
        if !success {
            news.write(PetNews::Rejected {
                action: done.action,
                error,
            });
            return;
        }
        // The server answers these without a fresh snapshot.
        self.wants_status |= matches!(
            done.action,
            PetAction::PutOnAccessory { .. }
                | PetAction::TakeOffAccessory
                | PetAction::SetAutofeed { .. }
        );
        let name = match &done.action {
            PetAction::Hatch { index } => self.offered_name(*index),
            PetAction::Rename { name } => name.clone(),
            PetAction::ReturnToEgg => self
                .resting
                .as_ref()
                .map_or_else(|| self.name(), |resting| resting.name.clone()),
            _ => self.name(),
        };
        if matches!(done.action, PetAction::Hatch { .. }) {
            self.offer = None;
        }
        news.write(PetNews::Completed {
            name,
            action: done.action,
        });
    }

    fn offered_name(&self, index: u32) -> String {
        self.offer
            .iter()
            .flat_map(|offer| &offer.eggs)
            .find(|egg| egg.index == index)
            .map(|egg| egg.name.clone())
            .unwrap_or_default()
    }

    /// Drops the request `gone` picks, and tells the player why.
    fn abandon(
        &mut self,
        gone: impl Fn(&Pending) -> bool,
        reason: &str,
        news: &mut MessageWriter<PetNews>,
    ) {
        let thrown = self.throw.take_if(|pending| gone(pending)).is_some();
        if thrown {
            self.catch = None;
        }
        let mutated = self.mutation.take_if(|pending| gone(pending)).is_some();
        if thrown || mutated {
            self.wants_status |= self.pet.is_some();
            news.write(PetNews::Failed(reason.into()));
        }
    }

    fn send(&mut self, action: PetAction, out: &mut MessageWriter<PetCommand>) -> u64 {
        self.serial += 1;
        out.write(PetCommand {
            generation: self.generation,
            request_id: self.serial,
            action,
        });
        self.serial
    }
}

#[derive(SystemParam)]
struct Incoming<'w, 's> {
    ingress: MessageReader<'w, 's, PetIngress>,
    failures: MessageReader<'w, 's, PetSendFailed>,
    left: MessageReader<'w, 's, LeaveZone>,
    disconnects: MessageReader<'w, 's, ZoneDisconnected>,
}

fn receive(
    mut state: ResMut<PetState>,
    generation: Res<ZoneSessionGeneration>,
    mut incoming: Incoming,
    mut targeting: Option<ResMut<TargetingMode>>,
    mut news: MessageWriter<PetNews>,
) {
    let ended = incoming.disconnects.read().count() + incoming.left.read().count() > 0;
    if state.generation != *generation || ended {
        *state = PetState {
            generation: *generation,
            ..default()
        };
    }
    if ended {
        incoming.ingress.clear();
        incoming.failures.clear();
        return;
    }

    // One server step spreads over several channels; the sequence puts it back in order.
    let mut batch: Vec<_> = incoming
        .ingress
        .read()
        .filter(|event| event.generation == *generation)
        .collect();
    batch.sort_by_key(|event| event.sequence);
    let mut intimacy = None;
    for PetIngress {
        sequence, payload, ..
    } in batch
    {
        match payload {
            Ingress::State(pet) => state.show(*sequence, pet, &mut news),
            Ingress::Changed { gid, change } => {
                intimacy = state
                    .change(*sequence, *gid, *change, &mut news)
                    .or(intimacy);
            }
            Ingress::Fed {
                success: false,
                food_item_id,
            } => {
                news.write(PetNews::OutOfFood {
                    food_item_id: *food_item_id,
                });
            }
            // A pet that ate its last meal has already been said to run away.
            Ingress::Fed { food_item_id, .. } if state.pet.is_some() => {
                news.write(PetNews::Fed {
                    name: state.name(),
                    food_item_id: *food_item_id,
                    intimacy: intimacy.take(),
                    by_itself: !state
                        .mutation
                        .as_ref()
                        .is_some_and(|pending| pending.action == PetAction::Feed),
                });
            }
            Ingress::Fed { .. } => {}
            Ingress::CatchStarted => {
                if let Some(targeting) = targeting.as_deref_mut() {
                    *targeting = TargetingMode::PetCatch;
                }
            }
            Ingress::CatchFinished { success } => {
                if state.throw.take().is_some()
                    && let Some(catch) = state.catch.as_mut()
                {
                    catch.won = Some(*success);
                }
            }
            Ingress::EggsOffered { indexes, eggs } => {
                state.catch = None;
                state.offer = Some(EggOffer {
                    indexes: indexes.clone(),
                    eggs: eggs.clone(),
                });
            }
            Ingress::Result {
                request_id,
                success,
                error,
            } => state.answer(*request_id, *success, *error, &mut news),
            // Every pet's, not only the player's: see `talk`.
            Ingress::Talked { .. } => {}
        }
    }
    for failure in incoming.failures.read() {
        if failure.generation == *generation {
            state.abandon(
                |pending| pending.id == failure.request_id,
                &failure.reason,
                &mut news,
            );
        }
    }
}

fn dispatch(
    mut state: ResMut<PetState>,
    time: Res<Time<Real>>,
    registry: Res<EntityRegistry>,
    names: Query<&EntityName>,
    mut intents: MessageReader<PetIntent>,
    mut commands: MessageWriter<PetCommand>,
    mut news: MessageWriter<PetNews>,
) {
    let now = time.elapsed();
    let late = |pending: &Pending| pending.deadline <= now;
    if state.throw.as_ref().is_some_and(late) || state.mutation.as_ref().is_some_and(late) {
        state.abandon(late, NO_ANSWER, &mut news);
    }
    for intent in intents.read() {
        let action = match intent {
            PetIntent::CloseEggs => {
                state.offer = None;
                continue;
            }
            PetIntent::CloseCatch => {
                state.catch = None;
                state.throw = None;
                continue;
            }
            PetIntent::Act(action) => action.clone(),
        };
        match &action {
            PetAction::Talk { .. } => {
                state.send(action, &mut commands);
            }
            PetAction::Status => state.wants_status = true,
            PetAction::Catch { target_id } => {
                let target = registry
                    .get_entity(*target_id)
                    .and_then(|entity| names.get(entity).ok())
                    .map(|name| name.name.clone())
                    .unwrap_or_default();
                state.catch = Some(Catch { target, won: None });
                let id = state.send(action.clone(), &mut commands);
                state.throw = Some(Pending {
                    id,
                    action,
                    deadline: now + TIMEOUT,
                });
            }
            _ if state.is_busy() => {}
            _ => {
                let id = state.send(action.clone(), &mut commands);
                state.mutation = Some(Pending {
                    id,
                    action,
                    deadline: now + TIMEOUT,
                });
            }
        }
    }
    if state.wants_status {
        state.wants_status = false;
        if state.pet.is_some() {
            state.send(PetAction::Status, &mut commands);
        }
    }
}

#[cfg(test)]
mod tests;
