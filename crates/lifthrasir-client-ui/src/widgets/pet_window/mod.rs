//! The Pet window, after the `Pet` artboard of the Lifthrasir Widgets design.
//!
//! The server owns the pet: this module projects [`PetState`] and turns its controls
//! into intents. Each [`Host`] is a region [`rebuild`] refills when its view changes.

use bevy::ecs::system::SystemParam;
use bevy::input_focus::InputFocus;
use bevy::prelude::*;
use bevy::text::EditableText;
use bevy::ui_widgets::Activate;
use leafwing_input_manager::prelude::ActionState;
use lifthrasir_assets::catalogs::{ItemDb, JobSpriteRegistry, PetDb};
use lifthrasir_assets::paths::{mob_action_path, mob_sprite_path};
use lifthrasir_client::core::state::GameState;
use lifthrasir_client::domain::entities::markers::LocalPlayer;
use lifthrasir_client::domain::input::targeting::cancel_targeting;
use lifthrasir_client::domain::input::{PlayerAction, ui_unfocused};
use lifthrasir_client::domain::inventory::{Inventory, UseItemRequested};
use lifthrasir_client::domain::pet::{PET_INCUBATOR, PetIntent, PetState, PetWindowRequested};
use net_contract::dto::PetAction;

use crate::screens::shared::{light_field_focus, new_name};
use crate::widgets::chat_box::chat_input_control;
use crate::widgets::companion_portrait::{CompanionPortrait, PortraitAssets};

mod scene;
mod view;

pub(crate) use scene::egg;
pub(crate) use view::{Ctx, GRADES, index_of};

/// Longest name the server takes for a pet.
const NAME_MAX_CHARS: usize = 23;

pub struct PetWindowPlugin;

impl Plugin for PetWindowPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<PetUi>()
            .add_systems(
                Update,
                (
                    rename_keys
                        .before(cancel_targeting)
                        .before(chat_input_control)
                        .run_if(resource_exists::<InputFocus>),
                    (
                        toggle_key.run_if(ui_unfocused),
                        open_on_click,
                        update_window,
                        rebuild,
                        draw_portrait,
                        light_field_focus::<PetNameField>.run_if(resource_exists::<InputFocus>),
                    )
                        .chain(),
                )
                    .run_if(in_state(GameState::InGame)),
            )
            .add_systems(OnExit(GameState::InGame), reset);
    }
}

#[derive(Component, Default, Clone)]
struct PetWindow;
/// The draggable title bar.
#[derive(Component, Default, Clone)]
struct PetTitlebar;
/// Everything about the pet, laid out only while one is out.
#[derive(Component, Default, Clone)]
struct PetLayout;
/// The node the pet's sprite is drawn on.
#[derive(Component, Default, Clone)]
struct PetPortrait;
/// The new name, read on Save.
#[derive(Component, Default, Clone)]
struct PetNameField;

/// A region [`rebuild`] refills when its view changes.
#[derive(Component, Default, Debug, Clone, Copy, PartialEq, Eq)]
enum Host {
    /// What the window says while no pet is out.
    #[default]
    Rest,
    Portrait,
    Name,
    Care,
    Cards,
}

const HOSTS: usize = 5;

/// What a control of the window does.
#[derive(Component, Debug, Clone, Copy, Default, PartialEq, Eq)]
enum Act {
    #[default]
    Close,
    StartRename,
    SaveName,
    CancelName,
    Feed,
    /// Flips whether the pet eats by itself.
    Autofeed,
    TakeOff,
    PutOn,
    /// Evolves into what hatches from this egg item.
    Evolve(u32),
    Trick,
    ReturnToEgg,
    /// Uses a Pet Incubator, which opens the egg list.
    Incubate,
}

#[derive(Resource, Default)]
struct PetUi {
    open: bool,
    was_open: bool,
    renaming: bool,
}

/// Spawns the closed window under the HUD root.
pub fn spawn_window(commands: &mut Commands, parent: Entity) {
    commands
        .spawn_scene(scene::window())
        .insert(ChildOf(parent));
}

fn reset(mut ui: ResMut<PetUi>) {
    *ui = PetUi::default();
}

fn toggle_key(
    actions: Query<&ActionState<PlayerAction>, With<LocalPlayer>>,
    mut ui: ResMut<PetUi>,
) {
    if actions
        .single()
        .is_ok_and(|keys| keys.just_pressed(&PlayerAction::Pet))
    {
        ui.open = !ui.open;
    }
}

fn open_on_click(mut requests: MessageReader<PetWindowRequested>, mut ui: ResMut<PetUi>) {
    if requests.read().count() > 0 {
        ui.open = true;
    }
}

/// Enter saves the typed name and Escape drops it. Both keys are used up, so they
/// neither open the chat nor the menu.
fn rename_keys(
    mut keys: ResMut<ButtonInput<KeyCode>>,
    focus: Res<InputFocus>,
    fields: Query<(), With<PetNameField>>,
    mut desk: Desk,
) {
    if !desk.ui.renaming {
        return;
    }
    let typing = focus.get().is_some_and(|field| fields.contains(field));
    if keys.clear_just_pressed(KeyCode::Escape) {
        desk.run(Act::CancelName);
    } else if typing
        && (keys.clear_just_pressed(KeyCode::Enter) | keys.clear_just_pressed(KeyCode::NumpadEnter))
    {
        desk.run(Act::SaveName);
    }
}

/// Everything a control reads or changes.
#[derive(SystemParam)]
struct Desk<'w, 's> {
    ui: ResMut<'w, PetUi>,
    state: Res<'w, PetState>,
    bag: Option<Res<'w, Inventory>>,
    names: Query<'w, 's, &'static EditableText, With<PetNameField>>,
    out: MessageWriter<'w, PetIntent>,
    uses: MessageWriter<'w, UseItemRequested>,
}

impl Desk<'_, '_> {
    fn run(&mut self, act: Act) {
        match act {
            Act::Close => self.ui.open = false,
            Act::StartRename => self.ui.renaming = true,
            Act::CancelName => self.ui.renaming = false,
            Act::Incubate => {
                if let Some(index) = self.index_of(PET_INCUBATOR) {
                    self.uses.write(UseItemRequested { index });
                }
            }
            request => {
                if let Some(action) = self.request(request) {
                    self.out.write(PetIntent::Act(action));
                }
            }
        }
    }

    fn index_of(&self, item_id: u32) -> Option<u32> {
        index_of(self.bag.as_deref()?, item_id)
    }

    /// What to ask the server for, if the pet can do it now.
    fn request(&mut self, act: Act) -> Option<PetAction> {
        let pet = self.state.pet()?;
        Some(match act {
            Act::Feed => PetAction::Feed,
            Act::Trick => PetAction::Perform,
            Act::ReturnToEgg => PetAction::ReturnToEgg,
            Act::TakeOff => PetAction::TakeOffAccessory,
            Act::PutOn => PetAction::PutOnAccessory {
                index: self.index_of(pet.wearable_item_id)?,
            },
            Act::Evolve(egg_item_id) => PetAction::Evolve { egg_item_id },
            Act::Autofeed if pet.autofeed_available => PetAction::SetAutofeed {
                enabled: !pet.autofeed_enabled,
            },
            Act::SaveName if !pet.renamed => {
                let typed = self.names.single().ok()?.value().to_string();
                let name = new_name(&typed, &pet.name)?;
                self.ui.renaming = false;
                PetAction::Rename { name }
            }
            _ => return None,
        })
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

/// Runs the [`Act`] of a clicked link or switch.
fn on_click(click: On<PointerClick>, acts: Query<&Act>, mut desk: Desk) {
    if click.button != PointerButton::Primary {
        return;
    }
    if let Ok(act) = acts.get(click.entity) {
        desk.run(*act);
    }
}

/// Shows or hides the window, and the pet's side of it.
fn update_window(
    mut ui: ResMut<PetUi>,
    state: Res<PetState>,
    mut windows: Query<&mut Node, (With<PetWindow>, Without<PetLayout>)>,
    mut layouts: Query<&mut Node, With<PetLayout>>,
    mut out: MessageWriter<PetIntent>,
) {
    let shown = |shown| if shown { Display::Flex } else { Display::None };
    let laid_out = shown(state.pet().is_some());
    if let Ok(mut layout) = layouts.single_mut()
        && layout.display != laid_out
    {
        layout.display = laid_out;
    }
    if ui.renaming && (!ui.open || state.pet().is_none()) {
        ui.renaming = false;
    }
    if ui.open == ui.was_open {
        return;
    }
    ui.was_open = ui.open;
    if let Ok(mut window) = windows.single_mut() {
        window.display = shown(ui.open);
    }
    if ui.open {
        out.write(PetIntent::Act(PetAction::Status));
    }
}

/// What a [`Host`] shows.
#[derive(Clone, PartialEq)]
enum Content {
    Rest(view::RestView),
    Portrait(view::PortraitView),
    Name(view::NameView),
    Care(view::CareView),
    Cards(view::CardsView),
}

impl Content {
    fn spawn(self, commands: &mut Commands) -> Entity {
        match self {
            Content::Rest(view) => commands.spawn_scene(scene::rest(view)).id(),
            Content::Portrait(view) => commands.spawn_scene(scene::portrait(view)).id(),
            Content::Name(view) => commands.spawn_scene(scene::name(view)).id(),
            Content::Care(view) => commands.spawn_scene(scene::care(view)).id(),
            Content::Cards(view) => commands.spawn_scene(scene::cards(view)).id(),
        }
    }
}

/// The world as the window reads it.
#[derive(SystemParam)]
struct Seen<'w> {
    ui: Res<'w, PetUi>,
    state: Res<'w, PetState>,
    items: Option<Res<'w, ItemDb>>,
    pets: Option<Res<'w, PetDb>>,
    bag: Option<Res<'w, Inventory>>,
}

impl Seen<'_> {
    /// What `host` shows now, nothing while the window is closed.
    fn content(&self, host: Host) -> Option<Content> {
        if !self.ui.open {
            return None;
        }
        let ctx = Ctx {
            items: self.items.as_deref(),
            pets: self.pets.as_deref(),
            bag: self.bag.as_deref(),
            renaming: self.ui.renaming,
        };
        let pet = self.state.pet();
        Some(match host {
            Host::Rest if pet.is_some() => return None,
            Host::Rest => Content::Rest(view::rest(&self.state, &ctx)),
            Host::Portrait => Content::Portrait(view::portrait(pet?)),
            Host::Name => Content::Name(view::name(pet?, &ctx)),
            Host::Care => Content::Care(view::care(pet?, &ctx)),
            Host::Cards => Content::Cards(view::cards(pet?, &ctx)),
        })
    }
}

/// Refills every [`Host`] whose view changed.
fn rebuild(
    mut commands: Commands,
    seen: Seen,
    hosts: Query<(Entity, Ref<Host>, Option<&Children>)>,
    mut shown: Local<[Option<Content>; HOSTS]>,
) {
    for (host, kind, children) in &hosts {
        let content = seen.content(*kind);
        let slot = &mut shown[*kind as usize];
        if *slot == content && !kind.is_added() {
            continue;
        }
        for child in children.into_iter().flatten() {
            commands.entity(*child).despawn();
        }
        if let Some(content) = content.clone() {
            let spawned = content.spawn(&mut commands);
            commands.entity(spawned).insert(ChildOf(host));
        }
        *slot = content;
    }
}

fn draw_portrait(
    state: Res<PetState>,
    jobs: Option<Res<JobSpriteRegistry>>,
    mut assets: PortraitAssets,
    mut portrait: Local<CompanionPortrait>,
    mut nodes: Query<(&mut ImageNode, &mut Node), With<PetPortrait>>,
) {
    if nodes.is_empty() {
        return;
    }
    let class_id = state.pet().map_or(0, |pet| pet.class_id);
    let paths = |id| {
        let name = jobs.as_deref()?.get_sprite_name(id)?;
        Some((mob_sprite_path(name), mob_action_path(name)))
    };
    portrait.show(class_id, paths, &mut assets, nodes.iter_mut());
}

#[cfg(test)]
mod tests;
