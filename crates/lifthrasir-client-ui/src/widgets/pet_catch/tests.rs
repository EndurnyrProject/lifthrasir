use std::time::Duration;

use bevy::scene::ScenePlugin;
use bevy::state::app::StatesPlugin;
use bevy::time::TimeUpdateStrategy;
use lifthrasir_client::domain::entities::EntityRegistry;
use lifthrasir_client::domain::pet::PetPlugin;
use net_contract::dto::{PetEgg, PetError};
use net_contract::events::{PetIngress, PetIngressPayload as Ingress};
use net_contract::state::ZoneSessionGeneration;

use super::*;

const GEN: ZoneSessionGeneration = ZoneSessionGeneration(3);

/// A game with the real pet state behind the dialogs. Every update is 0.25 s, the most
/// Bevy's game clock moves at once.
fn app() -> App {
    let mut app = App::new();
    app.add_plugins((
        MinimalPlugins,
        AssetPlugin::default(),
        ScenePlugin,
        StatesPlugin,
        net_contract::NetContractPlugin,
        PetPlugin,
        PetCatchPlugin,
    ));
    app.init_asset::<Image>()
        .init_asset::<Font>()
        .insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_millis(
            250,
        )))
        .insert_resource(GEN)
        .init_resource::<EntityRegistry>()
        .init_resource::<TargetingMode>()
        .init_resource::<ButtonInput<KeyCode>>()
        .init_resource::<Inventory>()
        .add_message::<UseItemRequested>()
        .insert_state(GameState::InGame);
    app.update();
    app
}

fn ingest(app: &mut App, sequence: u32, payload: Ingress) {
    app.world_mut().write_message(PetIngress {
        generation: GEN,
        sequence,
        payload,
    });
    settle(app);
}

/// Lets the state and then the dialogs catch up.
fn settle(app: &mut App) {
    app.update();
    app.update();
}

fn texts(app: &mut App) -> Vec<String> {
    let world = app.world_mut();
    world
        .query::<&Text>()
        .iter(world)
        .map(|text| text.0.clone())
        .collect()
}

fn says(app: &mut App, line: &str) -> bool {
    texts(app).iter().any(|text| text == line)
}

fn activate(app: &mut App, act: Act) {
    let world = app.world_mut();
    let entity = world
        .query::<(Entity, &Act)>()
        .iter(world)
        .find_map(|(entity, found)| (*found == act).then_some(entity))
        .expect("the control exists");
    world.trigger(Activate { entity });
    settle(app);
}

#[test]
fn the_reel_waits_for_the_answer_and_lands_on_it() {
    assert_eq!(spun(0.69, 1.0, false), WAIT_AT);
    assert_eq!(spun(WAIT_AT, 5.0, true), 1.0);
    // The cell that stops under the line holds the outcome.
    for (won, kind) in [(true, 0), (false, 2)] {
        let line = 312.0 / 2.0 - scene::reel_offset(1.0, won);
        assert_eq!((line / 48.0) as usize % 4, kind);
    }
}

#[test]
fn a_catch_goes_from_the_banner_to_its_outcome() {
    let mut app = app();
    ingest(&mut app, 1, Ingress::CatchStarted);
    assert!(says(&mut app, "Click a monster to tame it"));

    *app.world_mut().resource_mut::<TargetingMode>() = TargetingMode::Idle;
    app.world_mut()
        .write_message(PetIntent::Act(PetAction::Catch { target_id: 5 }));
    settle(&mut app);
    assert!(says(&mut app, "Taming\u{2026}"));

    ingest(&mut app, 2, Ingress::CatchFinished { success: false });
    for _ in 0..4 {
        settle(&mut app);
    }
    assert!(says(&mut app, "It got away"));
    assert!(!says(&mut app, "Hatch Now"));

    app.world_mut()
        .resource_mut::<ButtonInput<KeyCode>>()
        .press(KeyCode::Escape);
    settle(&mut app);
    assert!(texts(&mut app).is_empty());
}

#[test]
fn the_picked_egg_is_hatched_and_the_list_closes() {
    let mut app = app();
    app.world_mut().resource_mut::<Inventory>().upsert(Item {
        index: 5,
        item_id: 9001,
        amount: 1,
        cards: [PET_EGG_MARK, 1, 0, 4 << 1],
        ..default()
    });
    ingest(
        &mut app,
        1,
        Ingress::EggsOffered {
            indexes: vec![4, 5],
            eggs: vec![PetEgg {
                index: 5,
                name: "Pip".into(),
                level: 9,
                class_id: 1002,
            }],
        },
    );
    assert!(says(&mut app, "Hatch Pet egg"));
    assert!(says(&mut app, "Cordial"));

    activate(&mut app, Act::Pick(5));
    assert!(says(&mut app, "Hatch Pip"));
    activate(&mut app, Act::Hatch);
    // Nothing more can be hatched until the server answers.
    assert!(!says(&mut app, "Hatch Pip"));

    ingest(
        &mut app,
        2,
        Ingress::Result {
            request_id: 1,
            success: true,
            error: PetError::None,
        },
    );
    assert!(texts(&mut app).is_empty());
}
