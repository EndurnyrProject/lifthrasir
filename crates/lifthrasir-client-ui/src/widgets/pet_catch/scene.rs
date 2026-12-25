//! The taming banner, the reel dialog and the egg list. Sizes follow the
//! `Taming & Hatching` artboard of the Lifthrasir Widgets design.

use bevy::picking::hover::Hovered;
use bevy::prelude::*;
use bevy::scene::EntityScene;
use bevy::ui_widgets::{Button, ScrollArea};
use lifthrasir_ui::theme::ro_dark;
use lifthrasir_ui::widgets::chrome::{chrome_text, glyph_icon, ignore_picking};
use lifthrasir_ui::widgets::primitives::{
    ButtonArt, HoverColors, WINDOW_SHADOW, close_button, window_title_bar, window_titled,
};

use super::{Act, EggRow, Reel, on_button};
use crate::screens::shared::{INTIMACY, fit_button, key_cap, modal_layer, usable, wide_button};
use crate::widgets::pet_window::egg;

/// Over the HUD's windows, under the toasts and the system dialog.
const PROMPT_Z: i32 = 1350;
const TAMING_WIDTH: f32 = 360.0;
const EGGS_WIDTH: f32 = 400.0;
/// The most of the egg list shown before it scrolls.
const LIST_HEIGHT: f32 = 330.0;

const REEL_WIDTH: f32 = 312.0;
const REEL_HEIGHT: f32 = 64.0;
const CELL: f32 = 48.0;
const CELLS: usize = 32;
/// The cells the reel can stop on: an egg, and a cross.
const EGG_CELL: usize = 24;
const CROSS_CELL: usize = 26;

/// The strip's left edge at `spin` (0 to 1): it eases out onto the outcome's cell.
pub(super) fn reel_offset(spin: f32, won: bool) -> f32 {
    let cell = if won { EGG_CELL } else { CROSS_CELL };
    let end = REEL_WIDTH / 2.0 - (cell as f32 + 0.5) * CELL;
    end * (1.0 - (1.0 - spin).powi(3))
}

fn reel_cell(at: usize) -> impl Scene {
    let glyph: Box<dyn Scene> = match at % 4 {
        0 => Box::new(egg(34.0)),
        1 => Box::new(glyph_icon("leaf", 24.0, ro_dark::ACCENT)),
        2 => Box::new(glyph_icon("close", 20.0, ro_dark::STATUS_FULL)),
        _ => Box::new(glyph_icon("heart", 24.0, INTIMACY)),
    };
    bsn! {
        Node {
            width: px(CELL),
            height: percent(100),
            flex_shrink: 0.0,
            align_items: AlignItems::Center,
            justify_content: JustifyContent::Center,
        }
        @ignore_picking()
        Children [ @glyph ]
    }
}

fn reel(won: Option<bool>) -> impl Scene {
    let ring = match won {
        None => ro_dark::BUTTON_STROKE,
        Some(true) => ro_dark::TONE_OK,
        Some(false) => ro_dark::STATUS_FULL,
    };
    // A finished dialog is a fresh one, so its strip is spawned where it stopped.
    let left = px(won.map_or(0.0, |won| reel_offset(1.0, won)));
    let cells: Vec<_> = (0..CELLS).map(reel_cell).collect();
    bsn! {
        Node {
            width: px(REEL_WIDTH),
            height: px(REEL_HEIGHT),
            border_radius: BorderRadius::all(px(6)),
            position_type: PositionType::Relative,
            overflow: {Overflow::clip()},
        }
        BackgroundColor(ro_dark::BAR_TROUGH)
        Outline { width: px(1), offset: px(0), color: {ring} }
        @ignore_picking()
        Children [
            Reel
            Node {
                position_type: PositionType::Absolute,
                left: {left},
                top: px(0),
                height: percent(100),
            }
            @ignore_picking()
            Children [ {cells} ]
            --
            Node {
                position_type: PositionType::Absolute,
                left: px(REEL_WIDTH / 2.0 - 1.0),
                top: px(0),
                bottom: px(0),
                width: px(2),
            }
            BackgroundColor(ro_dark::RARE_RING)
            @ignore_picking()
        ]
    }
}

/// What to do with the taming item in hand.
pub(super) fn banner() -> impl Scene {
    bsn! {
        Node {
            position_type: PositionType::Absolute,
            top: px(96),
            width: percent(100),
            justify_content: JustifyContent::Center,
        }
        GlobalZIndex(PROMPT_Z)
        @ignore_picking()
        Children [
            Node {
                height: px(34),
                align_items: AlignItems::Center,
                column_gap: px(10),
                padding: {UiRect::horizontal(px(14))},
                border: px(1),
                border_radius: BorderRadius::all(px(17)),
            }
            BackgroundColor(ro_dark::TOOLTIP_BODY)
            BorderColor::all(ro_dark::BUTTON_STROKE)
            @ignore_picking()
            Children [
                @egg(16.0)
                --
                @chrome_text("Click a monster to tame it".into(), 13.0, ro_dark::BODY)
                --
                @key_cap("Esc")
            ]
        ]
    }
}

/// The centred window of a dialog over a dim screen.
fn dialog(width: f32, title: &'static str, close: Act, content: impl Scene) -> impl Scene {
    bsn! {
        @modal_layer(PROMPT_Z)
        BackgroundColor({ro_dark::CANVAS.with_alpha(0.45)})
        Children [
            @window_titled()
            Node {
                width: px(width + 2.0 * WINDOW_SHADOW),
                flex_direction: FlexDirection::Column,
                align_items: AlignItems::Stretch,
            }
            Pickable
            Children [
                @window_title_bar(title, bsn! { @close_button() close on(on_button) })
                --
                @content
            ]
        ]
    }
}

pub(super) fn taming(target: String, won: Option<bool>, can_hatch: bool) -> impl Scene {
    let (title, text, sub) = match won {
        None => (
            "Taming\u{2026}",
            format!("Offering the bait to {target}"),
            "",
        ),
        Some(true) => (
            "Tamed!",
            format!("{target} is yours. Its egg is in your bag."),
            "Hatch it with a Pet Incubator",
        ),
        Some(false) => (
            "It got away",
            format!("{target} did not take the bait."),
            "Bring its HP lower to raise your chance",
        ),
    };
    let ink = match won {
        Some(true) => ro_dark::TONE_OK,
        Some(false) => ro_dark::TONE_ERROR,
        None => ro_dark::BODY,
    };
    let hatch = (won == Some(true)).then(|| {
        EntityScene(bsn! {
            @wide_button(ButtonArt::PRIMARY, "Hatch Now", 110.0)
            @usable(can_hatch, Color::WHITE)
            Act::HatchNow
            on(on_button)
        })
    });
    let content = bsn! {
        Node {
            flex_direction: FlexDirection::Column,
            align_items: AlignItems::Center,
            row_gap: px(10),
            padding: {UiRect::top(px(10))},
        }
        @ignore_picking()
        Children [
            @reel(won)
            --
            @chrome_text(text, 13.0, ink)
            Node { margin: {UiRect::top(px(4))} }
            --
            @chrome_text(sub.into(), 11.0, ro_dark::MUTED)
            --
            Node { column_gap: px(8), margin: {UiRect::top(px(4))} }
            @ignore_picking()
            Children [
                @wide_button(ButtonArt::NORMAL, "OK", 90.0)
                @usable(won.is_some(), Color::WHITE)
                Act::CloseCatch
                on(on_button)
                --
                {hatch}
            ]
        ]
    };
    dialog(TAMING_WIDTH, title, Act::CloseCatch, content)
}

fn egg_row(row: EggRow) -> impl Scene {
    let colors = if row.picked {
        let lit = (ro_dark::SLOT_HOVER, ro_dark::SELECT_RING);
        HoverColors {
            rest: lit,
            hover: lit,
        }
    } else {
        HoverColors {
            rest: (ro_dark::SLOT, ro_dark::SLOT_STROKE),
            hover: (ro_dark::SLOT_HOVER, ro_dark::BUTTON_STROKE),
        }
    };
    let (fill, stroke) = colors.rest;
    let act = Act::Pick(row.index);
    bsn! {
        Button
        Hovered
        colors
        act
        on(on_button)
        Node {
            min_height: px(58),
            flex_shrink: 0.0,
            align_items: AlignItems::Center,
            column_gap: px(12),
            padding: {UiRect::axes(px(12), px(8))},
            border: px(1),
            border_radius: BorderRadius::all(px(6)),
        }
        BackgroundColor(fill)
        BorderColor::all(stroke)
        Pickable
        Children [
            @egg(34.0)
            --
            Node {
                flex_grow: 1.0,
                flex_basis: px(0),
                min_width: px(0),
                flex_direction: FlexDirection::Column,
                row_gap: px(2),
            }
            @ignore_picking()
            Children [
                @chrome_text(row.name, 14.0, ro_dark::STRONG)
                --
                @chrome_text(row.about, 11.0, ro_dark::MUTED)
            ]
            --
            @chrome_text(row.grade.into(), 11.0, INTIMACY)
        ]
    }
}

pub(super) fn eggs(rows: Vec<EggRow>, hatch: Option<String>) -> impl Scene {
    let ready = hatch.is_some();
    let label = hatch.map_or_else(|| "Hatch".into(), |name| format!("Hatch {name}"));
    let rows: Vec<_> = rows.into_iter().map(egg_row).collect();
    let content = bsn! {
        Node { flex_direction: FlexDirection::Column, row_gap: px(12), padding: {UiRect::top(px(8))} }
        @ignore_picking()
        Children [
            @chrome_text(
                "Only one pet can be out at a time. Uses 1 Pet Incubator.".into(),
                12.0,
                ro_dark::MUTED,
            )
            --
            ScrollArea
            Pickable
            Node {
                max_height: px(LIST_HEIGHT),
                flex_direction: FlexDirection::Column,
                row_gap: px(8),
                overflow: {Overflow::scroll_y()},
            }
            Children [ {rows} ]
            --
            Node { justify_content: JustifyContent::FlexEnd, column_gap: px(8) }
            @ignore_picking()
            Children [
                @wide_button(ButtonArt::NORMAL, "Cancel", 90.0)
                Act::CloseEggs
                on(on_button)
                --
                @fit_button(
                    ButtonArt::PRIMARY,
                    chrome_text(label, 13.0, ro_dark::BUTTON_LABEL),
                )
                @usable(ready, Color::WHITE)
                Act::Hatch
                on(on_button)
            ]
        ]
    };
    dialog(EGGS_WIDTH, "Hatch an Egg", Act::CloseEggs, content)
}
