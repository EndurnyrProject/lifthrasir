//! The toasts of what happens to the player's pet.

use bevy::prelude::*;
use lifthrasir_assets::catalogs::ItemDb;
use lifthrasir_client::domain::pet::PetNews;
use net_contract::dto::{PetAction, PetError};

use super::{ShowToast, ToastKind};

pub(super) fn news(
    mut news: MessageReader<PetNews>,
    items: Option<Res<ItemDb>>,
    mut toasts: MessageWriter<ShowToast>,
) {
    let food = |id: u32| {
        items
            .as_deref()
            .and_then(|items| items.name(id, true))
            .map_or_else(|| format!("Item #{id}"), str::to_owned)
    };
    toasts.write_batch(news.read().filter_map(|news| toast(news, food)));
}

/// The toast a piece of news calls for. What the Pet window already shows gets none.
fn toast(news: &PetNews, food: impl Fn(u32) -> String) -> Option<ShowToast> {
    let good = |title: String, sub: &str| (ToastKind::Pet, title, sub.to_owned());
    let bad = |title: String, sub: &str| (ToastKind::PetTrouble, title, sub.to_owned());
    let (kind, title, sub) = match news {
        PetNews::CameOut => return None,
        PetNews::Completed { name, action } => match action {
            PetAction::Hatch { .. } if name.is_empty() => {
                good("Your egg hatched".into(), "Click your pet to look after it")
            }
            PetAction::Hatch { .. } => {
                good(format!("{name} hatched"), "Click your pet to look after it")
            }
            PetAction::Rename { .. } => good(format!("Your pet is now called {name}"), ""),
            PetAction::ReturnToEgg => good(
                format!("{name} went back into its egg"),
                "The egg is in your bag",
            ),
            PetAction::Evolve { .. } => good(format!("{name} evolved"), ""),
            _ => return None,
        },
        PetNews::Rejected { action, error } => bad(refusal(action, *error).into(), ""),
        PetNews::Failed(reason) => bad("Your pet did not hear that".into(), reason),
        PetNews::Fed {
            name,
            food_item_id,
            intimacy,
            by_itself,
        } => {
            let title = if *by_itself {
                format!("{name} ate by itself")
            } else {
                format!("{name} ate {}", food(*food_item_id))
            };
            match intimacy {
                Some(lost) if *lost < 0 => {
                    bad(title, &format!("It was full \u{b7} Intimacy {lost}"))
                }
                Some(won) if *won > 0 => good(title, &format!("Intimacy +{won}")),
                _ => good(title, ""),
            }
        }
        PetNews::OutOfFood { food_item_id } => bad(
            format!("Out of {}", food(*food_item_id)),
            "Your pet eats nothing else",
        ),
        PetNews::RanAway { name } => bad(format!("{name} ran away"), "It had no intimacy left"),
    };
    Some(ShowToast {
        kind,
        title,
        sub,
        action: None,
    })
}

/// Why the server turned a request down.
fn refusal(action: &PetAction, error: PetError) -> &'static str {
    match error {
        PetError::NoPet | PetError::EvolutionNoPet => "You have no pet with you",
        PetError::EvolutionNoEgg => "Your pet\u{2019}s egg is missing",
        PetError::EvolutionNoRecipe => "Your pet cannot evolve into that",
        PetError::EvolutionMissingMaterials => "The evolution needs more materials",
        PetError::EvolutionNotLoyal => "Only a Loyal pet can evolve",
        PetError::EvolutionFailed => "The evolution failed",
        PetError::None
        | PetError::WrongChannel
        | PetError::InvalidRequest
        | PetError::Unknown(_) => match action {
            PetAction::Hatch { .. } => "The egg did not hatch",
            PetAction::Rename { .. } => "That name was not accepted",
            PetAction::PutOnAccessory { .. } => "Your pet cannot wear that",
            PetAction::SetAutofeed { .. } => "Your pet cannot feed itself",
            _ => "Your pet cannot do that now",
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_meal_tells_what_it_did_to_the_intimacy() {
        let meal = |intimacy, by_itself| {
            let news = PetNews::Fed {
                name: "Pip".into(),
                food_item_id: 531,
                intimacy,
                by_itself,
            };
            let toast = toast(&news, |_| "Apple Juice".into()).unwrap();
            (toast.kind, toast.title, toast.sub)
        };
        assert_eq!(
            meal(Some(10), false),
            (
                ToastKind::Pet,
                "Pip ate Apple Juice".into(),
                "Intimacy +10".into()
            )
        );
        assert_eq!(
            meal(Some(-5), true),
            (
                ToastKind::PetTrouble,
                "Pip ate by itself".into(),
                "It was full \u{b7} Intimacy -5".into()
            )
        );
    }

    #[test]
    fn what_the_window_shows_raises_no_toast() {
        let done = PetNews::Completed {
            name: "Pip".into(),
            action: PetAction::TakeOffAccessory,
        };
        assert_eq!(toast(&done, |_| String::new()), None);
        assert_eq!(toast(&PetNews::CameOut, |_| String::new()), None);
    }
}
