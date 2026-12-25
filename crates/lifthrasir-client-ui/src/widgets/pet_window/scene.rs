//! The Pet window scenes: the frame spawned once, and what [`rebuild`](super::rebuild)
//! projects into its hosts. Sizes follow the `Pet` artboard of the Lifthrasir Widgets
//! design.

use bevy::prelude::*;
use bevy::scene::EntityScene;
use lifthrasir_ui::theme::ro_dark;
use lifthrasir_ui::widgets::chrome::{chrome_text, drag_window, ignore_picking};
use lifthrasir_ui::widgets::primitives::{
    BUTTON_SHADOW, ButtonArt, WINDOW_SHADOW, close_button, display_text, inset, parchment,
    window_title_bar, window_titled,
};

use super::view::{
    AccessoryView, BonusView, CardsView, CareView, EvolutionView, NameView, PortraitView, RestView,
    Wear,
};
use super::{
    Act, Host, NAME_MAX_CHARS, PetLayout, PetNameField, PetPortrait, PetTitlebar, PetWindow,
    on_button, on_click,
};
use crate::screens::shared::{
    INTIMACY, Ring, fit_button, gauge_head, link, marked_bar, overline, portrait_tag, row_button,
    slot_frame, switch, text_field, usable, wide_button,
};

const WINDOW_LEFT: f32 = 180.0;
const WINDOW_TOP: f32 = 60.0;
const WINDOW_WIDTH: f32 = 640.0;
const PORTRAIT_SIZE: f32 = 210.0;
/// The gold of an evolution that is ready.
const GOLD_FILL: Color = Color::srgb_u8(0x5c, 0x4a, 0x24);

pub(super) fn window() -> impl Scene {
    bsn! {
        PetWindow
        @window_titled()
        Node {
            position_type: PositionType::Absolute,
            left: px(WINDOW_LEFT),
            top: px(WINDOW_TOP),
            width: px(WINDOW_WIDTH + 2.0 * WINDOW_SHADOW),
            flex_direction: FlexDirection::Column,
            align_items: AlignItems::Stretch,
            display: Display::None,
        }
        GlobalZIndex(40)
        Pickable
        Children [
            PetTitlebar
            @window_title_bar("Pet", bsn! { @close_button() Act::Close on(on_button) })
            Pickable
            on(drag_window::<PetTitlebar, PetWindow>)
            --
            Host::Rest
            Node { flex_direction: FlexDirection::Column }
            @ignore_picking()
            --
            @pet()
        ]
    }
}

/// The pet over its cards. Every region is a host, so a name being typed outlives the
/// other regions' changes.
fn pet() -> impl Scene {
    bsn! {
        PetLayout
        Node {
            flex_direction: FlexDirection::Column,
            row_gap: px(12),
            margin: {UiRect::top(px(10))},
            display: Display::None,
        }
        @ignore_picking()
        Children [
            Node { column_gap: px(16) }
            @ignore_picking()
            Children [
                Host::Portrait
                Node { width: px(PORTRAIT_SIZE), height: px(PORTRAIT_SIZE), flex_shrink: 0.0 }
                @ignore_picking()
                --
                Node {
                    flex_grow: 1.0,
                    flex_basis: px(0),
                    min_width: px(0),
                    flex_direction: FlexDirection::Column,
                    row_gap: px(12),
                }
                @ignore_picking()
                Children [
                    Host::Name
                    Node { flex_direction: FlexDirection::Column }
                    @ignore_picking()
                    --
                    Host::Care
                    Node { flex_direction: FlexDirection::Column }
                    @ignore_picking()
                ]
            ]
            --
            Host::Cards
            Node { flex_direction: FlexDirection::Column }
            @ignore_picking()
            --
            Node { align_items: AlignItems::Center, column_gap: px(8) }
            @ignore_picking()
            Children [
                @wide_button(ButtonArt::NORMAL, "Do a Trick", 110.0)
                Act::Trick
                on(on_button)
                --
                @wide_button(ButtonArt::NORMAL, "Back to Egg", 110.0)
                Act::ReturnToEgg
                on(on_button)
                --
                Node { flex_grow: 1.0 }
                @ignore_picking()
                --
                @chrome_text("Pets say how they feel now and then".into(), 11.0, ro_dark::FAINT)
            ]
        ]
    }
}

/// A pet egg, `height` px tall.
pub(crate) fn egg(height: f32) -> impl Scene {
    let end = |down| CornerRadius::new(percent(50), percent(down));
    let shell = BorderRadius {
        top_left: end(60),
        top_right: end(60),
        bottom_left: end(40),
        bottom_right: end(40),
    };
    let shade = BackgroundGradient::from(LinearGradient::to_bottom(vec![
        ColorStop::new(ro_dark::HERO, percent(0)),
        ColorStop::new(ro_dark::PARCHMENT_SHADE, percent(100)),
    ]));
    bsn! {
        Node {
            width: px((height * 0.77).round()),
            height: px(height),
            flex_shrink: 0.0,
            border: px(1),
            border_radius: {shell},
        }
        shade
        BorderColor::all(ro_dark::BRONZE)
        @ignore_picking()
    }
}

pub(super) fn rest(view: RestView) -> impl Scene {
    let layout = TextLayout::justify(Justify::Center);
    bsn! {
        Node {
            flex_direction: FlexDirection::Column,
            align_items: AlignItems::Center,
            row_gap: px(10),
            padding: {UiRect::vertical(px(44))},
        }
        @ignore_picking()
        Children [
            @egg(84.0)
            --
            @display_text(view.title, 19.0, ro_dark::HERO)
            --
            @chrome_text(view.text, 13.0, ro_dark::MUTED)
            Node { max_width: px(360) }
            layout
            --
            @fit_button(
                ButtonArt::PRIMARY,
                chrome_text(view.hatch, 12.0, ro_dark::BUTTON_LABEL),
            )
            Node { margin: {UiRect::top(px(6))} }
            @usable(view.can_hatch, Color::WHITE)
            Act::Incubate
            on(on_button)
        ]
    }
}

pub(super) fn portrait(view: PortraitView) -> impl Scene {
    bsn! {
        @parchment()
        Node {
            flex_grow: 1.0,
            align_items: AlignItems::Center,
            justify_content: JustifyContent::Center,
            position_type: PositionType::Relative,
            border_radius: BorderRadius::all(px(6)),
        }
        @ignore_picking()
        Children [
            PetPortrait
            ImageNode
            Node { height: px(110), display: Display::None }
            @ignore_picking()
            --
            @portrait_tag(format!("Lv {}", view.level), ro_dark::BRONZE_LIGHT, false)
            Node { left: px(8), bottom: px(8) }
            --
            @portrait_tag(view.mood.into(), view.tone, true)
            Node { right: px(8), bottom: px(8) }
        ]
    }
}

pub(super) fn name(view: NameView) -> Box<dyn Scene> {
    if view.renaming {
        return Box::new(rename_form(view.name));
    }
    let rename = view.can_rename.then(|| {
        EntityScene(bsn! {
            @link("Rename")
            Act::StartRename
            on(on_click)
        })
    });
    Box::new(bsn! {
        Node { align_items: AlignItems::Baseline, column_gap: px(8) }
        @ignore_picking()
        Children [
            @display_text(view.name, 22.0, ro_dark::HERO)
            --
            @chrome_text(view.species, 12.0, ro_dark::MUTED)
            Node { flex_grow: 1.0 }
            --
            {rename}
        ]
    })
}

fn rename_form(name: String) -> impl Scene {
    bsn! {
        Node { flex_direction: FlexDirection::Column, row_gap: px(4) }
        @ignore_picking()
        Children [
            Node { align_items: AlignItems::Center, column_gap: px(6) }
            @ignore_picking()
            Children [
                PetNameField
                @text_field(name, NAME_MAX_CHARS)
                Node {
                    flex_grow: 1.0,
                    flex_basis: px(0),
                    min_width: px(0),
                    height: px(28),
                    padding: {UiRect::axes(px(8), px(4))},
                }
                --
                @row_button(ButtonArt::PRIMARY, "Save", 48.0)
                Act::SaveName
                on(on_button)
                --
                @row_button(ButtonArt::NORMAL, "Cancel", 56.0)
                Act::CancelName
                on(on_button)
            ]
            --
            @chrome_text("A pet can be renamed once".into(), 11.0, ro_dark::BRONZE_LIGHT)
        ]
    }
}

/// The switch that lets the pet eat by itself.
fn autofeed(enabled: bool, available: bool) -> impl Scene {
    let ink = if available {
        ro_dark::LABEL
    } else {
        ro_dark::DISABLED_LABEL
    };
    bsn! {
        Act::Autofeed
        Node { align_items: AlignItems::Center, column_gap: px(8), flex_shrink: 0.0 }
        Pickable { should_block_lower: {available}, is_hoverable: {available} }
        on(on_click)
        Children [
            @switch(enabled && available)
            --
            @chrome_text("Feed itself".into(), 12.0, ink)
        ]
    }
}

pub(super) fn care(view: CareView) -> impl Scene {
    let grade_ticks = [10.0, 25.0, 75.0, 91.0]
        .map(|at| (at, Color::BLACK.with_alpha(0.6)))
        .to_vec();
    let warning = view
        .warning
        .map(|text| EntityScene(chrome_text(text, 11.0, ro_dark::TONE_ERROR)));
    bsn! {
        Node { flex_direction: FlexDirection::Column, row_gap: px(4) }
        @ignore_picking()
        Children [
            @gauge_head(
                "INTIMACY",
                view.grade.into(),
                INTIMACY,
                format!("\u{b7} {} / 1,000", view.intimacy),
            )
            --
            @marked_bar(view.intimacy_fill, INTIMACY, grade_ticks)
            --
            @gauge_head(
                "HUNGER",
                view.hunger_word.into(),
                view.hunger_tone,
                format!("\u{b7} {} / 100", view.hunger),
            )
            Node { margin: {UiRect::top(px(8))} }
            --
            @marked_bar(view.hunger as f32, view.hunger_tone, Vec::new())
            --
            {warning}
            --
            Node { align_items: AlignItems::Center, column_gap: px(12), margin: {UiRect::top(px(8))} }
            @ignore_picking()
            Children [
                @fit_button(
                    ButtonArt::PRIMARY,
                    chrome_text(view.feed, 12.0, ro_dark::BUTTON_LABEL),
                )
                @usable(view.can_feed, Color::WHITE)
                Act::Feed
                on(on_button)
                --
                @autofeed(view.autofeed, view.autofeed_available)
            ]
            --
            @chrome_text(view.note.into(), 11.0, view.note_tone)
        ]
    }
}

/// The inset box of a card, sharing its row evenly.
fn card() -> impl Scene {
    bsn! {
        @inset()
        Node {
            flex_grow: 1.0,
            flex_basis: px(0),
            min_width: px(0),
            flex_direction: FlexDirection::Column,
            row_gap: px(6),
            padding: {UiRect::all(px(12))},
        }
        @ignore_picking()
    }
}

fn bonus_card(view: BonusView) -> impl Scene {
    let tone = if view.active {
        ro_dark::TONE_OK
    } else {
        ro_dark::FAINT
    };
    let lines: Vec<_> = view
        .lines
        .into_iter()
        .map(|line| chrome_text(line, 13.0, tone))
        .collect();
    bsn! {
        @card()
        Children [
            @overline("PET BONUS".into(), ro_dark::ACCENT)
            --
            {lines}
            --
            @chrome_text(view.note, 11.0, ro_dark::FAINT)
        ]
    }
}

fn accessory_card(view: AccessoryView) -> impl Scene {
    let offer = view.offer.map(|offer| {
        let (label, act) = match offer {
            Wear::TakeOff => ("Take off", Act::TakeOff),
            Wear::PutOn => ("Put on", Act::PutOn),
        };
        EntityScene(bsn! {
            @link(label)
            act
            on(on_click)
        })
    });
    let icon = view.icon.map(|path| {
        EntityScene(bsn! {
            ImageNode { image: {path} }
            Node { width: px(22), height: px(22) }
            @ignore_picking()
        })
    });
    bsn! {
        @card()
        Children [
            Node { align_items: AlignItems::Baseline }
            @ignore_picking()
            Children [
                @overline("ACCESSORY".into(), ro_dark::ACCENT)
                Node { flex_grow: 1.0 }
                --
                {offer}
            ]
            --
            Node { align_items: AlignItems::Center, column_gap: px(8) }
            @ignore_picking()
            Children [
                @slot_frame(26.0, Ring::None)
                @ignore_picking()
                Children [ {icon} ]
                --
                @chrome_text(view.name, 13.0, ro_dark::BODY)
            ]
            --
            @chrome_text(view.note, 11.0, ro_dark::FAINT)
        ]
    }
}

/// One condition of an evolution and whether it is met.
fn need((text, met): (String, bool)) -> impl Scene {
    let (mark, tone) = if met {
        ("\u{2713}", ro_dark::TONE_OK)
    } else {
        ("\u{2717}", ro_dark::TONE_ERROR)
    };
    bsn! {
        Node {
            height: px(20),
            align_items: AlignItems::Center,
            padding: {UiRect::horizontal(px(8))},
            border_radius: BorderRadius::all(px(10)),
        }
        BackgroundColor(ro_dark::SLOT)
        @ignore_picking()
        Children [ @chrome_text(format!("{mark} {text}"), 11.0, tone) ]
    }
}

fn evolution_card(view: EvolutionView) -> impl Scene {
    let (fill, stroke) = if view.ready {
        (
            GOLD_FILL.with_alpha(0.35),
            ro_dark::RARE_RING.with_alpha(0.6),
        )
    } else {
        (ro_dark::INSET, ro_dark::SLOT_STROKE)
    };
    let needs: Vec<_> = view.needs.into_iter().map(need).collect();
    let act = Act::Evolve(view.egg_item_id);
    bsn! {
        @card()
        Node {
            flex_basis: Val::Auto,
            flex_direction: FlexDirection::Row,
            align_items: AlignItems::Center,
            column_gap: px(12),
        }
        BackgroundColor(fill)
        BorderColor::all(stroke)
        Children [
            Node {
                flex_grow: 1.0,
                flex_basis: px(0),
                min_width: px(0),
                flex_direction: FlexDirection::Column,
                row_gap: px(8),
            }
            @ignore_picking()
            Children [
                @overline(
                    format!("EVOLVE INTO {}", view.into.to_uppercase()),
                    ro_dark::RARE_RING,
                )
                --
                Node { flex_wrap: FlexWrap::Wrap, column_gap: px(6), row_gap: px(6) }
                @ignore_picking()
                Children [ {needs} ]
            ]
            --
            @fit_button(
                ButtonArt::NORMAL,
                chrome_text("Evolve".into(), 12.0, ro_dark::BUTTON_LABEL),
            )
            Node { height: px(30.0 + 2.0 * BUTTON_SHADOW) }
            @usable(view.ready, ro_dark::RARE_GLOW)
            act
            on(on_button)
        ]
    }
}

pub(super) fn cards(view: CardsView) -> impl Scene {
    let bonus = view.bonus.map(|bonus| EntityScene(bonus_card(bonus)));
    let evolutions: Vec<_> = view.evolutions.into_iter().map(evolution_card).collect();
    bsn! {
        Node { flex_direction: FlexDirection::Column, row_gap: px(12) }
        @ignore_picking()
        Children [
            Node { column_gap: px(12), align_items: AlignItems::Stretch }
            @ignore_picking()
            Children [ {bonus} -- @accessory_card(view.accessory) ]
            --
            {evolutions}
        ]
    }
}
