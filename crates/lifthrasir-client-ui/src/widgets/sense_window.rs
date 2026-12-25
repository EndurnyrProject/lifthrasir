//! The Sense window: what `WZ_ESTIMATION` revealed about a monster.
//!
//! Each [`MonsterSensed`] opens a fresh window in place of the last one. It is a
//! snapshot, so nothing in it changes afterwards except the name, which the server may
//! still have to send. It does not block play; Escape closes it through `escape_menu`.

use bevy::prelude::*;
use bevy::ui_widgets::Activate;
use lifthrasir_assets::catalogs::JobSpriteRegistry;
use lifthrasir_client::core::state::GameState;
use lifthrasir_client::domain::entities::EntityRegistry;
use lifthrasir_client::domain::entities::components::EntityName;
use lifthrasir_ui::theme::ro_dark;
use lifthrasir_ui::widgets::chrome::{chrome_text, drag_window, ignore_picking};
use lifthrasir_ui::widgets::primitives::{
    WINDOW_SHADOW, close_button, display_text, inset, window_title_bar, window_titled,
};
use net_contract::commands::NameRequested;
use net_contract::events::{EntityNamed, MonsterSensed};

use crate::screens::shared::{overline, thousands};

const WINDOW_WIDTH: f32 = 320.0;
/// Where the first window opens; a later one takes the place of the one it replaces.
const WINDOW_AT: (Val, Val) = (Val::Px(260.0), Val::Px(120.0));

const SIZES: [&str; 3] = ["Small", "Medium", "Large"];
const RACES: [&str; 11] = [
    "Formless",
    "Undead",
    "Brute",
    "Plant",
    "Insect",
    "Fish",
    "Demi-Human",
    "Angel",
    "Demon",
    "Dragon",
    "Player",
];
const ELEMENTS: [&str; 10] = [
    "Neutral", "Water", "Earth", "Fire", "Wind", "Poison", "Holy", "Shadow", "Ghost", "Undead",
];

pub struct SenseWindowPlugin;

impl Plugin for SenseWindowPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(
            Update,
            (show_sensed, fill_name)
                .chain()
                .run_if(in_state(GameState::InGame)),
        );
    }
}

/// The window root; at most one exists.
#[derive(Component, Default, Clone)]
pub(crate) struct SenseWindow;

#[derive(Component, Default, Clone)]
struct SenseTitlebar;

/// The name line, waiting for the name of this unit.
#[derive(Component, Default, Clone)]
struct SenseName(u32);

/// Opens the window for the latest result. A monster nobody has named yet shows its
/// sprite name while the real one is requested.
fn show_sensed(
    mut results: MessageReader<MonsterSensed>,
    windows: Query<(Entity, &Node), With<SenseWindow>>,
    registry: Res<EntityRegistry>,
    names: Query<&EntityName>,
    jobs: Option<Res<JobSpriteRegistry>>,
    mut requests: MessageWriter<NameRequested>,
    mut commands: Commands,
) {
    let Some(sensed) = results.read().last() else {
        return;
    };
    let mut at = WINDOW_AT;
    for (window, node) in &windows {
        at = (node.left, node.top);
        commands.entity(window).despawn();
    }

    let known = registry
        .get_entity(sensed.gid)
        .and_then(|entity| names.get(entity).ok());
    let name = known.map_or_else(
        || {
            requests.write(NameRequested { gid: sensed.gid });
            jobs.as_deref()
                .and_then(|jobs| jobs.get_sprite_name(sensed.class_id))
                .map_or_else(|| format!("Monster #{}", sensed.class_id), str::to_string)
        },
        |known| known.name.clone(),
    );

    commands
        .spawn_scene(window(sensed, name, at))
        .insert(DespawnOnExit(GameState::InGame));
}

fn fill_name(mut named: MessageReader<EntityNamed>, mut lines: Query<(&mut Text, &SenseName)>) {
    for event in named.read() {
        for (mut text, line) in &mut lines {
            if line.0 == event.gid && !event.name.is_empty() {
                text.0.clone_from(&event.name);
            }
        }
    }
}

fn close(_: On<Activate>, windows: Query<Entity, With<SenseWindow>>, mut commands: Commands) {
    for window in &windows {
        commands.entity(window).despawn();
    }
}

/// The label of an RO id, so a value this client does not know is not shown as another.
fn label(labels: &[&'static str], id: u32) -> &'static str {
    labels.get(id as usize).copied().unwrap_or("Unknown")
}

/// The ink of a damage percentage, from the attacker's side: green hits harder than
/// normal, gold is resisted, grey does nothing and red heals the monster.
fn damage_ink(percent: i32) -> Color {
    match percent {
        ..0 => ro_dark::TONE_ERROR,
        0 => ro_dark::FAINT,
        1..100 => ro_dark::RARE_RING,
        100 => ro_dark::VALUE,
        _ => ro_dark::TONE_OK,
    }
}

fn window(sensed: &MonsterSensed, name: String, (left, top): (Val, Val)) -> impl Scene + use<> {
    let gid = sensed.gid;
    let level = format!("Lv {}", sensed.level);
    let stats: Vec<_> = [
        ("HP", thousands(sensed.hp.into())),
        ("DEF", thousands(sensed.def.into())),
        ("MDEF", thousands(sensed.mdef.into())),
        ("Size", label(&SIZES, sensed.size).into()),
        ("Race", label(&RACES, sensed.race).into()),
        ("Element", label(&ELEMENTS, sensed.element).into()),
    ]
    .into_iter()
    .map(|(name, value)| cell(name, value, ro_dark::VALUE, 50.0))
    .collect();
    // Just under a third, so rounding never wraps the third column.
    let damage: Vec<_> = ELEMENTS[1..]
        .iter()
        .zip(sensed.damage_taken)
        .map(|(name, percent)| cell(name, format!("{percent}%"), damage_ink(percent), 33.3))
        .collect();
    bsn! {
        SenseWindow
        @window_titled()
        Node {
            position_type: PositionType::Absolute,
            left: {left},
            top: {top},
            width: px(WINDOW_WIDTH + 2.0 * WINDOW_SHADOW),
            flex_direction: FlexDirection::Column,
            align_items: AlignItems::Stretch,
        }
        GlobalZIndex(40)
        Pickable
        Children [
            SenseTitlebar
            @window_title_bar("Sense", bsn! { @close_button() on(close) })
            Pickable
            on(drag_window::<SenseTitlebar, SenseWindow>)
            --
            Node {
                align_items: AlignItems::Baseline,
                column_gap: px(12),
                margin: {UiRect::vertical(px(8))},
            }
            @ignore_picking()
            Children [
                SenseName(gid)
                @display_text(name, 16.0, ro_dark::STRONG)
                Node { flex_grow: 1.0, flex_basis: px(0), min_width: px(0) }
                --
                @chrome_text(level, 12.0, ro_dark::ACCENT)
                Node { flex_shrink: 0.0 }
            ]
            --
            @panel(stats)
            --
            @overline("DAMAGE TAKEN".into(), ro_dark::ACCENT)
            Node { margin: {UiRect::new(px(2), px(0), px(12), px(6))} }
            --
            @panel(damage)
        ]
    }
}

/// A recessed panel wrapping `cells` into rows.
fn panel<S: Scene>(cells: Vec<S>) -> impl Scene {
    bsn! {
        @inset()
        Node { flex_wrap: FlexWrap::Wrap, padding: px(4) }
        @ignore_picking()
        Children [ {cells} ]
    }
}

/// A caption over its value, taking `width` percent of the row.
fn cell(name: &'static str, value: String, ink: Color, width: f32) -> impl Scene {
    bsn! {
        Node {
            width: percent(width),
            flex_direction: FlexDirection::Column,
            padding: {UiRect::axes(px(8), px(5))},
        }
        @ignore_picking()
        Children [
            @chrome_text(name.into(), 11.0, ro_dark::LABEL)
            --
            @chrome_text(value, 13.0, ink)
        ]
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::scene::ScenePlugin;

    const GID: u32 = 2_000_042;

    fn test_app() -> App {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, AssetPlugin::default(), ScenePlugin));
        app.init_asset::<Image>();
        app.init_asset::<Font>();
        app.init_resource::<EntityRegistry>();
        app.add_message::<MonsterSensed>();
        app.add_message::<EntityNamed>();
        app.add_message::<NameRequested>();
        app.add_systems(Update, (show_sensed, fill_name).chain());
        app
    }

    fn sense(app: &mut App, sensed: MonsterSensed) {
        app.world_mut().write_message(sensed);
        app.update();
    }

    fn texts(app: &mut App) -> Vec<(String, Color)> {
        app.world_mut()
            .query::<(&Text, &TextColor)>()
            .iter(app.world())
            .map(|(text, color)| (text.0.clone(), color.0))
            .collect()
    }

    fn shows(app: &mut App, wanted: &str) -> bool {
        texts(app).iter().any(|(text, _)| text == wanted)
    }

    fn requested(app: &App) -> Vec<u32> {
        app.world()
            .resource::<Messages<NameRequested>>()
            .iter_current_update_messages()
            .map(|request| request.gid)
            .collect()
    }

    #[test]
    fn a_result_shows_its_stats_and_colors_each_kind_of_damage() {
        let mut app = test_app();
        sense(
            &mut app,
            MonsterSensed {
                gid: GID,
                level: 14,
                hp: 1524,
                size: 1,
                race: 6,
                element: 9,
                damage_taken: [100, 150, 175, 100, 100, 100, 75, 0, -25],
                ..default()
            },
        );

        for wanted in ["Lv 14", "1,524", "Medium", "Demi-Human", "Undead"] {
            assert!(shows(&mut app, wanted), "{wanted} is missing");
        }
        let texts = texts(&mut app);
        for (percent, ink) in [
            ("150%", ro_dark::TONE_OK),
            ("100%", ro_dark::VALUE),
            ("75%", ro_dark::RARE_RING),
            ("0%", ro_dark::FAINT),
            ("-25%", ro_dark::TONE_ERROR),
        ] {
            assert!(
                texts.contains(&(percent.into(), ink)),
                "{percent} is missing or has the wrong ink"
            );
        }
    }

    #[test]
    fn an_unnamed_monster_takes_only_its_own_name_when_it_arrives() {
        let mut app = test_app();
        sense(
            &mut app,
            MonsterSensed {
                gid: GID,
                class_id: 1031,
                ..default()
            },
        );
        assert_eq!(requested(&app), [GID]);
        assert!(shows(&mut app, "Monster #1031"));

        for (gid, name) in [(GID, "Poporing"), (GID + 1, "Poring")] {
            app.world_mut().write_message(EntityNamed {
                gid,
                name: name.into(),
                party_name: String::new(),
                guild_name: String::new(),
                position_name: String::new(),
            });
        }
        app.update();
        assert!(shows(&mut app, "Poporing"));
    }

    #[test]
    fn a_known_name_is_used_without_asking_again() {
        let mut app = test_app();
        let monster = app
            .world_mut()
            .spawn(EntityName::new("Poporing".into()))
            .id();
        app.world_mut()
            .resource_mut::<EntityRegistry>()
            .register_entity(GID, monster);
        sense(
            &mut app,
            MonsterSensed {
                gid: GID,
                ..default()
            },
        );

        assert!(shows(&mut app, "Poporing"));
        assert!(requested(&app).is_empty());
    }

    #[test]
    fn a_new_result_takes_the_place_of_the_open_window() {
        let mut app = test_app();
        sense(
            &mut app,
            MonsterSensed {
                hp: 111,
                ..default()
            },
        );
        app.world_mut()
            .query_filtered::<&mut Node, With<SenseWindow>>()
            .single_mut(app.world_mut())
            .unwrap()
            .left = px(700);
        sense(
            &mut app,
            MonsterSensed {
                hp: 222,
                ..default()
            },
        );

        let node = app
            .world_mut()
            .query_filtered::<&Node, With<SenseWindow>>()
            .single(app.world())
            .expect("one window");
        assert_eq!(node.left, px(700));
        assert!(shows(&mut app, "222"));
        assert!(!shows(&mut app, "111"));
    }
}
