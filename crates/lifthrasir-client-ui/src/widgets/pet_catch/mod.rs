//! Taming a monster and hatching its egg, after the `Taming & Hatching` artboard of the
//! Lifthrasir Widgets design: the banner while a taming item is aimed, the reel that
//! shows how the catch went, and the list of eggs a Pet Incubator can hatch.

use bevy::ecs::system::SystemParam;
use bevy::prelude::*;
use bevy::ui_widgets::Activate;
use lifthrasir_assets::catalogs::{ItemDb, PetDb};
use lifthrasir_client::core::state::GameState;
use lifthrasir_client::domain::input::TargetingMode;
use lifthrasir_client::domain::input::targeting::cancel_targeting;
use lifthrasir_client::domain::inventory::{Inventory, Item, UseItemRequested};
use lifthrasir_client::domain::pet::{Catch, EggOffer, PET_INCUBATOR, PetIntent, PetState};
use net_contract::dto::PetAction;

use crate::widgets::inventory_window::item_name;
use crate::widgets::pet_window::{Ctx, GRADES, index_of};

mod scene;

/// How long the reel spins.
const SPIN_SECS: f32 = 1.8;
/// How far the reel gets while the server has not answered.
const WAIT_AT: f32 = 0.7;
/// The first card slot of an egg with a pet in it.
const PET_EGG_MARK: u32 = 0x100;

pub struct PetCatchPlugin;

impl Plugin for PetCatchPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Prompts>()
            .add_systems(
                Update,
                (
                    close_on_escape.before(cancel_targeting),
                    follow_state,
                    rebuild,
                    roll_reel,
                )
                    .chain()
                    .run_if(in_state(GameState::InGame)),
            )
            .add_systems(OnExit(GameState::InGame), reset);
    }
}

/// The local side of the dialogs.
#[derive(Resource, Default)]
struct Prompts {
    /// How far the reel has spun, 0 to 1.
    spin: f32,
    /// The egg picked from the list.
    picked: Option<u32>,
}

/// The root of whatever is shown.
#[derive(Component, Default, Clone)]
struct PromptRoot;
/// The strip of cells behind the reel's window.
#[derive(Component, Default, Clone)]
struct Reel;

/// What a control of the dialogs does.
#[derive(Component, Debug, Clone, Copy, Default, PartialEq, Eq)]
enum Act {
    #[default]
    CloseCatch,
    /// Puts the outcome away and uses a Pet Incubator.
    HatchNow,
    CloseEggs,
    Pick(u32),
    Hatch,
}

/// An egg of the list.
#[derive(Clone, Debug, PartialEq)]
struct EggRow {
    index: u32,
    name: String,
    about: String,
    grade: &'static str,
    picked: bool,
}

/// What is on screen.
#[derive(Clone, Debug, PartialEq)]
enum Shown {
    /// A taming item waits for its monster.
    Banner,
    Taming {
        target: String,
        /// `None` while the reel spins.
        won: Option<bool>,
        can_hatch: bool,
    },
    Eggs {
        rows: Vec<EggRow>,
        /// The picked egg's name, or `None` while nothing can be hatched.
        hatch: Option<String>,
    },
}

fn reset(mut prompts: ResMut<Prompts>) {
    *prompts = Prompts::default();
}

/// Escape puts an open dialog away. The key is used up, so the menu stays closed. A
/// spinning reel stays.
fn close_on_escape(
    mut keys: ResMut<ButtonInput<KeyCode>>,
    state: Res<PetState>,
    prompts: Res<Prompts>,
    mut out: MessageWriter<PetIntent>,
) {
    let close = if state.offer().is_some() {
        PetIntent::CloseEggs
    } else if state.catch().is_some_and(|catch| catch.won.is_some()) && prompts.spin >= 1.0 {
        PetIntent::CloseCatch
    } else {
        return;
    };
    if keys.clear_just_pressed(KeyCode::Escape) {
        out.write(close);
    }
}

/// The spin after another `secs`, held back until the server has answered.
fn spun(spin: f32, secs: f32, answered: bool) -> f32 {
    let limit = if answered { 1.0 } else { WAIT_AT };
    (spin + secs / SPIN_SECS).min(limit.max(spin))
}

/// Spins the reel while there is a catch and keeps the picked egg one of the list's.
fn follow_state(time: Res<Time>, state: Res<PetState>, mut prompts: ResMut<Prompts>) {
    let spin = state.catch().map_or(0.0, |catch| {
        spun(prompts.spin, time.delta_secs(), catch.won.is_some())
    });
    let offered = state.offer().map_or(&[][..], |offer| &offer.indexes);
    let picked = prompts
        .picked
        .filter(|index| offered.contains(index))
        .or_else(|| offered.first().copied());
    if prompts.spin != spin || prompts.picked != picked {
        *prompts = Prompts { spin, picked };
    }
}

/// The intimacy grade written on an egg item, empty when it holds no pet yet.
fn egg_grade(egg: &Item) -> &'static str {
    let marked = egg.cards.first() == Some(&PET_EGG_MARK);
    let grade = egg.cards.get(3).map_or(0, |mark| (mark >> 1) as usize);
    grade
        .checked_sub(1)
        .filter(|_| marked)
        .and_then(|at| GRADES.get(at))
        .map_or("", |(name, _)| name)
}

/// The world as the dialogs read it.
#[derive(SystemParam)]
struct Seen<'w> {
    prompts: Res<'w, Prompts>,
    state: Res<'w, PetState>,
    targeting: Option<Res<'w, TargetingMode>>,
    items: Option<Res<'w, ItemDb>>,
    pets: Option<Res<'w, PetDb>>,
    bag: Option<Res<'w, Inventory>>,
}

impl Seen<'_> {
    fn shown(&self) -> Option<Shown> {
        if let Some(offer) = self.state.offer() {
            return Some(self.eggs(offer));
        }
        if let Some(catch) = self.state.catch() {
            return Some(self.taming(catch));
        }
        (self.targeting.as_deref() == Some(&TargetingMode::PetCatch)).then_some(Shown::Banner)
    }

    fn ctx(&self) -> Ctx<'_> {
        Ctx {
            items: self.items.as_deref(),
            pets: self.pets.as_deref(),
            bag: self.bag.as_deref(),
            renaming: false,
        }
    }

    fn taming(&self, catch: &Catch) -> Shown {
        let target = if catch.target.is_empty() {
            "the monster".into()
        } else {
            catch.target.clone()
        };
        Shown::Taming {
            target,
            won: catch.won.filter(|_| self.prompts.spin >= 1.0),
            can_hatch: self.state.pet().is_none() && self.ctx().count(PET_INCUBATOR) > 0,
        }
    }

    fn eggs(&self, offer: &EggOffer) -> Shown {
        let rows: Vec<_> = offer
            .indexes
            .iter()
            .map(|index| self.egg_row(offer, *index))
            .collect();
        let hatch = rows
            .iter()
            .find(|row| row.picked)
            .filter(|_| !self.state.is_busy())
            .map(|row| row.name.clone());
        Shown::Eggs { rows, hatch }
    }

    fn egg_row(&self, offer: &EggOffer, index: u32) -> EggRow {
        let item = u16::try_from(index)
            .ok()
            .and_then(|index| self.bag.as_deref()?.get(index));
        let known = offer.eggs.iter().find(|egg| egg.index == index);
        let (name, about) = match known {
            Some(egg) => (
                egg.name.clone(),
                format!(
                    "{} \u{b7} Lv {}",
                    self.ctx().species(egg.class_id),
                    egg.level
                ),
            ),
            None => (
                item.map_or_else(
                    || "Pet egg".into(),
                    |item| item_name(item, self.items.as_deref()),
                ),
                "A new pet".into(),
            ),
        };
        EggRow {
            index,
            name,
            about,
            grade: item.map_or("", egg_grade),
            picked: self.prompts.picked == Some(index),
        }
    }
}

/// Redraws the dialog when what it shows changes.
fn rebuild(
    mut commands: Commands,
    seen: Seen,
    roots: Query<Entity, With<PromptRoot>>,
    mut drawn: Local<Option<Shown>>,
) {
    let shown = seen.shown();
    if *drawn == shown && roots.is_empty() == shown.is_none() {
        return;
    }
    for root in &roots {
        commands.entity(root).despawn();
    }
    let root = match shown.clone() {
        None => None,
        Some(Shown::Banner) => Some(commands.spawn_scene(scene::banner()).id()),
        Some(Shown::Taming {
            target,
            won,
            can_hatch,
        }) => Some(
            commands
                .spawn_scene(scene::taming(target, won, can_hatch))
                .id(),
        ),
        Some(Shown::Eggs { rows, hatch }) => {
            Some(commands.spawn_scene(scene::eggs(rows, hatch)).id())
        }
    };
    if let Some(root) = root {
        commands
            .entity(root)
            .insert((PromptRoot, DespawnOnExit(GameState::InGame)));
    }
    *drawn = shown;
}

/// Slides the strip so it slows down onto the cell that tells the outcome.
fn roll_reel(
    prompts: Res<Prompts>,
    state: Res<PetState>,
    mut strips: Query<&mut Node, With<Reel>>,
) {
    let Some(catch) = state.catch() else {
        return;
    };
    let left = px(scene::reel_offset(prompts.spin, catch.won != Some(false)));
    for mut strip in &mut strips {
        if strip.left != left {
            strip.left = left;
        }
    }
}

/// Everything a control reads or changes.
#[derive(SystemParam)]
struct Desk<'w> {
    prompts: ResMut<'w, Prompts>,
    bag: Option<Res<'w, Inventory>>,
    out: MessageWriter<'w, PetIntent>,
    uses: MessageWriter<'w, UseItemRequested>,
}

impl Desk<'_> {
    fn run(&mut self, act: Act) {
        match act {
            Act::CloseCatch => {
                self.out.write(PetIntent::CloseCatch);
            }
            Act::HatchNow => {
                self.out.write(PetIntent::CloseCatch);
                let incubator = self
                    .bag
                    .as_deref()
                    .and_then(|bag| index_of(bag, PET_INCUBATOR));
                if let Some(index) = incubator {
                    self.uses.write(UseItemRequested { index });
                }
            }
            Act::CloseEggs => {
                self.out.write(PetIntent::CloseEggs);
            }
            Act::Pick(index) => self.prompts.picked = Some(index),
            Act::Hatch => {
                if let Some(index) = self.prompts.picked {
                    self.out.write(PetIntent::Act(PetAction::Hatch { index }));
                }
            }
        }
    }
}

/// Runs the [`Act`] of an activated button. The headless button also activates on a
/// right click, which is ignored.
fn on_button(
    activate: On<Activate>,
    acts: Query<&Act>,
    mouse: Option<Res<ButtonInput<MouseButton>>>,
    mut desk: Desk,
) {
    if mouse.is_some_and(|mouse| mouse.just_released(MouseButton::Right)) {
        return;
    }
    if let Ok(act) = acts.get(activate.entity) {
        desk.run(*act);
    }
}

#[cfg(test)]
mod tests;
