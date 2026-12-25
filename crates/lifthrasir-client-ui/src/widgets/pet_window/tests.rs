use bevy::scene::ScenePlugin;
use lifthrasir_client::domain::inventory::Item;
use lifthrasir_data::{ItemData, ItemInfo, PetData, PetSpecies};
use net_contract::dto::{PetEvolution, PetMaterial, PetSnapshot};

use super::view::Wear;
use super::*;

const PORING: u32 = 1002;
const MASTERING: u32 = 1090;
const PORING_EGG: u32 = 9001;
const MASTERING_EGG: u32 = 9069;
const APPLE_JUICE: u32 = 531;
const BACK_PACK: u32 = 10013;

fn pet() -> PetSnapshot {
    PetSnapshot {
        gid: 7,
        name: "Pip".into(),
        level: 9,
        hunger: 50,
        intimacy: 800,
        class_id: PORING,
        autofeed_available: true,
        food_item_id: APPLE_JUICE,
        wearable_item_id: BACK_PACK,
        evolutions: vec![PetEvolution {
            egg_item_id: MASTERING_EGG,
            materials: vec![PetMaterial {
                item_id: 610,
                amount: 10,
            }],
        }],
        ..default()
    }
}

fn items() -> ItemDb {
    let mut data = ItemData::default();
    for (id, name) in [
        (APPLE_JUICE, "Apple Juice"),
        (BACK_PACK, "Backpack"),
        (610, "Yggdrasil Leaf"),
    ] {
        data.items.insert(
            id,
            ItemInfo {
                identified_name: name.into(),
                ..default()
            },
        );
    }
    let description = [
        "An egg in which a Poring cute pet rests.",
        "_______________________",
        "When intimacy is ^9900FFCordial^000000:",
        "LUK +2",
        "Critical +1",
        "_______________________",
        "When intimacy is ^9900FFLoyal^000000:",
        "LUK +3",
        "_______________________",
        "Weight: ^7777770^000000",
    ];
    data.items.insert(
        PORING_EGG,
        ItemInfo {
            identified_description: description.map(str::to_owned).to_vec(),
            ..default()
        },
    );
    ItemDb::from_item_data(data)
}

fn pets() -> PetDb {
    let mut data = PetData::default();
    for (class, egg, name) in [
        (PORING, PORING_EGG, "Poring"),
        (MASTERING, MASTERING_EGG, "Mastering"),
    ] {
        data.species.insert(
            class,
            PetSpecies {
                name: name.into(),
                ..default()
            },
        );
        data.eggs.insert(egg, class);
    }
    PetDb::from_data(data)
}

fn bag(contents: &[(u32, u16)]) -> Inventory {
    let mut bag = Inventory::default();
    for (at, (item_id, amount)) in contents.iter().enumerate() {
        bag.upsert(Item {
            index: at as u16 + 2,
            item_id: *item_id,
            amount: *amount,
            ..default()
        });
    }
    bag
}

#[test]
fn the_bonus_follows_the_intimacy() {
    let (items, pets) = (items(), pets());
    let ctx = Ctx {
        items: Some(&items),
        pets: Some(&pets),
        ..default()
    };
    let bonus = |intimacy| {
        let pet = PetSnapshot { intimacy, ..pet() };
        view::cards(&pet, &ctx).bonus.unwrap()
    };

    let ahead = bonus(300);
    assert!(!ahead.active);
    assert_eq!(ahead.lines, ["LUK +2", "Critical +1"]);
    assert_eq!(ahead.note, "Starts working at Cordial intimacy");
    let cordial = bonus(750);
    assert!(cordial.active);
    assert_eq!(cordial.note, "Grows at Loyal intimacy");
    let loyal = bonus(910);
    assert_eq!(loyal.lines, ["LUK +3"]);
    assert_eq!(loyal.note, "Active while Pip is Loyal");
}

#[test]
fn feeding_needs_food_and_says_what_it_costs() {
    let items = items();
    let bag = bag(&[(APPLE_JUICE, 3)]);
    let ctx = Ctx {
        items: Some(&items),
        bag: Some(&bag),
        ..default()
    };
    let care = |hunger| view::care(&PetSnapshot { hunger, ..pet() }, &ctx);

    let fine = care(50);
    assert!(fine.can_feed);
    assert_eq!(fine.feed, "Feed \u{b7} Apple Juice \u{d7}3");
    assert_eq!(fine.grade, "Cordial");
    assert!(care(10).warning.is_some());
    assert!(care(76).note.ends_with("earns less intimacy"));
    assert!(care(91).note.ends_with("lowers intimacy"));
    assert!(!view::care(&pet(), &Ctx::default()).can_feed);
}

#[test]
fn an_evolution_lists_what_is_missing() {
    let (items, pets) = (items(), pets());
    let full = bag(&[(610, 10)]);
    let ctx = Ctx {
        items: Some(&items),
        pets: Some(&pets),
        bag: Some(&full),
        ..default()
    };
    let mut pet = PetSnapshot {
        accessory_item_id: BACK_PACK,
        ..pet()
    };
    let shown = &view::cards(&pet, &ctx).evolutions[0];
    assert_eq!(shown.into, "Mastering");
    assert!(!shown.ready);
    assert_eq!(
        shown.needs,
        [
            ("Loyal intimacy".to_owned(), false),
            ("Accessory taken off".to_owned(), false),
            ("Yggdrasil Leaf \u{d7}10".to_owned(), true),
        ]
    );

    pet.accessory_item_id = 0;
    pet.intimacy = 910;
    assert!(view::cards(&pet, &ctx).evolutions[0].ready);
}

#[test]
fn the_accessory_card_offers_what_can_be_done() {
    let items = items();
    let full = bag(&[(BACK_PACK, 1)]);
    let ctx = |bag| Ctx {
        items: Some(&items),
        bag,
        ..default()
    };
    let offer = |pet: &PetSnapshot, bag| view::cards(pet, &ctx(bag)).accessory.offer;

    assert_eq!(offer(&pet(), Some(&full)), Some(Wear::PutOn));
    assert_eq!(offer(&pet(), None), None);
    let dressed = PetSnapshot {
        accessory_item_id: BACK_PACK,
        ..pet()
    };
    assert_eq!(offer(&dressed, None), Some(Wear::TakeOff));
}

/// Spawns every scene of the window, so a malformed one panics here instead of only at
/// runtime.
#[test]
fn every_region_spawns() {
    let mut app = App::new();
    app.add_plugins((MinimalPlugins, AssetPlugin::default(), ScenePlugin));
    app.init_asset::<Image>().init_asset::<Font>();
    let (items, pets) = (items(), pets());
    let ctx = Ctx {
        items: Some(&items),
        pets: Some(&pets),
        ..default()
    };
    let renaming = Ctx {
        renaming: true,
        ..ctx
    };
    let starving = PetSnapshot { hunger: 5, ..pet() };
    let contents = [
        Content::Rest(view::rest(&PetState::default(), &ctx)),
        Content::Portrait(view::portrait(&pet())),
        Content::Name(view::name(&pet(), &ctx)),
        Content::Name(view::name(&pet(), &renaming)),
        Content::Care(view::care(&starving, &ctx)),
        Content::Cards(view::cards(&pet(), &ctx)),
    ];
    let root = app.world_mut().spawn_empty().id();
    let mut commands = app.world_mut().commands();
    spawn_window(&mut commands, root);
    for content in contents {
        content.spawn(&mut commands);
    }
    app.world_mut().flush();
    app.update();

    let world = app.world_mut();
    let texts: Vec<String> = world
        .query::<&Text>()
        .iter(world)
        .map(|text| text.0.clone())
        .collect();
    for shown in [
        "Pet",
        "No pet with you",
        "Pip",
        "Poring",
        "Lv 9",
        "Rename",
        "Save",
        "Feed itself",
        "LUK +2",
        "Nothing worn",
        "EVOLVE INTO MASTERING",
        "Do a Trick",
        "Back to Egg",
    ] {
        assert!(texts.iter().any(|text| text == shown), "missing {shown:?}");
    }
    assert_eq!(world.query::<&Host>().iter(world).count(), HOSTS);
}
