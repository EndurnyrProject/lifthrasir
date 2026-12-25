use super::*;
use crate::domain::entities::markers::Pet;
use bevy::ecs::message::MessageCursor;
use lifthrasir_assets::catalogs::PetDb;
use lifthrasir_data::{PetAct, PetData, PetHunger, PetSpecies};
use std::collections::BTreeMap;

const GEN: ZoneSessionGeneration = ZoneSessionGeneration(7);
const GID: u32 = 71;

fn app() -> App {
    let mut app = App::new();
    app.add_plugins((net_contract::NetContractPlugin, PetPlugin))
        .insert_resource(GEN)
        .init_resource::<EntityRegistry>()
        .init_resource::<TargetingMode>()
        .insert_resource(Time::<Real>::default())
        .init_resource::<Time>();
    app
}

fn ingest(app: &mut App, sequence: u32, payload: Ingress) {
    app.world_mut().write_message(PetIngress {
        generation: GEN,
        sequence,
        payload,
    });
}

fn changed(app: &mut App, sequence: u32, change: PetChange) {
    ingest(app, sequence, Ingress::Changed { gid: GID, change });
}

fn snapshot() -> PetSnapshot {
    PetSnapshot {
        gid: GID,
        name: "Pip".into(),
        hunger: 40,
        intimacy: 300,
        class_id: 1002,
        ..default()
    }
}

fn act(app: &mut App, action: PetAction) {
    app.world_mut().write_message(PetIntent::Act(action));
    app.update();
}

fn state(app: &App) -> &PetState {
    app.world().resource::<PetState>()
}

/// The messages the last update wrote.
fn written<M: Message + Clone>(app: &App) -> Vec<M> {
    app.world()
        .resource::<Messages<M>>()
        .iter_current_update_messages()
        .cloned()
        .collect()
}

fn sent(app: &App) -> Vec<PetAction> {
    written::<PetCommand>(app)
        .into_iter()
        .map(|command| command.action)
        .collect()
}

fn answer(app: &mut App, sequence: u32, success: bool, error: PetError) {
    let request_id = state(app).serial;
    ingest(
        app,
        sequence,
        Ingress::Result {
            request_id,
            success,
            error,
        },
    );
}

fn with_pet() -> App {
    let mut app = app();
    ingest(&mut app, 10, Ingress::State(snapshot()));
    app.update();
    app
}

#[test]
fn a_hatch_shows_the_pet_and_the_way_back_leaves_its_name() {
    let mut app = app();
    // The egg change of a hatch comes before the snapshot, whatever arrives first.
    ingest(&mut app, 3, Ingress::State(snapshot()));
    changed(&mut app, 2, PetChange::Egg);
    app.update();
    assert_eq!(state(&app).pet(), Some(&snapshot()));
    assert_eq!(written::<PetNews>(&app), [PetNews::CameOut]);

    changed(&mut app, 8, PetChange::Egg);
    ingest(&mut app, 5, Ingress::State(snapshot()));
    app.update();
    assert!(state(&app).pet().is_none());
    assert_eq!(state(&app).resting().unwrap().name, "Pip");
}

#[test]
fn a_meal_reports_the_intimacy_it_gave() {
    let mut app = with_pet();
    act(&mut app, PetAction::Feed);
    assert_eq!(sent(&app), [PetAction::Feed]);
    ingest(
        &mut app,
        13,
        Ingress::Fed {
            success: true,
            food_item_id: 531,
        },
    );
    answer(&mut app, 14, true, PetError::None);
    changed(&mut app, 11, PetChange::Hunger(60));
    changed(&mut app, 12, PetChange::Intimacy(310));
    app.update();

    let pet = state(&app).pet().unwrap();
    assert_eq!((pet.hunger, pet.intimacy), (60, 310));
    assert_eq!(
        written::<PetNews>(&app)[0],
        PetNews::Fed {
            name: "Pip".into(),
            food_item_id: 531,
            intimacy: Some(10),
            by_itself: false,
        }
    );
    assert!(!state(&app).is_busy());
}

#[test]
fn a_pet_without_intimacy_left_runs_away() {
    let mut app = with_pet();
    changed(&mut app, 11, PetChange::Intimacy(0));
    app.update();
    assert!(state(&app).pet().is_none());
    assert!(state(&app).resting().is_none());
    assert_eq!(
        written::<PetNews>(&app),
        [PetNews::RanAway { name: "Pip".into() }]
    );
}

#[test]
fn a_change_that_overtook_the_snapshot_asks_for_a_new_one() {
    let mut app = app();
    changed(&mut app, 12, PetChange::Hunger(9));
    app.update();
    ingest(&mut app, 11, Ingress::State(snapshot()));
    app.update();
    assert_eq!(sent(&app), [PetAction::Status]);
}

#[test]
fn an_accessory_change_refreshes_the_state_and_a_refusal_is_told() {
    let mut app = with_pet();
    act(&mut app, PetAction::PutOnAccessory { index: 4 });
    // One request at a time.
    act(&mut app, PetAction::Feed);
    assert!(sent(&app).is_empty());
    answer(&mut app, 11, true, PetError::None);
    app.update();
    assert_eq!(sent(&app), [PetAction::Status]);

    act(&mut app, PetAction::Evolve { egg_item_id: 9 });
    answer(&mut app, 12, false, PetError::EvolutionMissingMaterials);
    app.update();
    assert_eq!(
        written::<PetNews>(&app),
        [PetNews::Rejected {
            action: PetAction::Evolve { egg_item_id: 9 },
            error: PetError::EvolutionMissingMaterials,
        }]
    );
}

#[test]
fn an_unanswered_request_is_given_up() {
    let mut app = with_pet();
    act(&mut app, PetAction::Feed);
    app.world_mut()
        .resource_mut::<Time<Real>>()
        .advance_by(TIMEOUT);
    app.update();
    assert!(!state(&app).is_busy());
    assert_eq!(
        written::<PetNews>(&app),
        [PetNews::Failed(NO_ANSWER.into())]
    );
}

#[test]
fn a_catch_aims_throws_and_ends() {
    let mut app = app();
    let monster = app.world_mut().spawn(EntityName::new("Poring".into())).id();
    app.world_mut()
        .resource_mut::<EntityRegistry>()
        .register_entity(5, monster);
    ingest(&mut app, 1, Ingress::CatchStarted);
    app.update();
    assert_eq!(
        *app.world().resource::<TargetingMode>(),
        TargetingMode::PetCatch
    );

    act(&mut app, PetAction::Catch { target_id: 5 });
    let catch = |won| Catch {
        target: "Poring".into(),
        won,
    };
    assert_eq!(state(&app).catch(), Some(&catch(None)));

    ingest(&mut app, 2, Ingress::CatchFinished { success: true });
    app.update();
    assert_eq!(state(&app).catch(), Some(&catch(Some(true))));

    app.world_mut().write_message(PetIntent::CloseCatch);
    app.update();
    assert!(state(&app).catch().is_none());
}

#[test]
fn hatching_names_the_egg_and_closes_the_list() {
    let mut app = app();
    ingest(
        &mut app,
        1,
        Ingress::EggsOffered {
            indexes: vec![4],
            eggs: vec![PetEgg {
                index: 4,
                name: "Pip".into(),
                level: 9,
                class_id: 1002,
            }],
        },
    );
    app.update();
    act(&mut app, PetAction::Hatch { index: 4 });
    answer(&mut app, 2, true, PetError::None);
    app.update();
    assert!(state(&app).offer().is_none());
    assert_eq!(
        written::<PetNews>(&app),
        [PetNews::Completed {
            name: "Pip".into(),
            action: PetAction::Hatch { index: 4 },
        }]
    );
}

#[test]
fn another_connection_starts_clean() {
    let mut app = with_pet();
    app.insert_resource(ZoneSessionGeneration(8));
    app.update();
    assert!(state(&app).pet().is_none());
}

#[test]
fn a_pet_that_comes_out_says_a_line_everyone_can_read() {
    let mut app = app();
    let mut data = PetData::default();
    data.species.insert(
        1002,
        PetSpecies {
            name: "Poring".into(),
            talk: "poring".into(),
        },
    );
    data.talk.insert(
        "poring".into(),
        BTreeMap::from([(
            PetHunger::Neutral,
            BTreeMap::from([(PetAct::Connect, vec!["Hi!".to_string()])]),
        )]),
    );
    app.insert_resource(PetDb::from_data(data));
    let pet = app
        .world_mut()
        .spawn(Pet {
            class_id: 1002,
            accessory_view: 0,
        })
        .id();
    app.world_mut()
        .resource_mut::<EntityRegistry>()
        .register_entity(GID, pet);

    ingest(&mut app, 1, Ingress::State(snapshot()));
    app.update();
    let [PetAction::Talk { data }] = sent(&app)[..] else {
        panic!("the pet stayed silent: {:?}", sent(&app));
    };

    ingest(&mut app, 2, Ingress::Talked { gid: GID, data });
    app.update();
    let said = app.world().resource::<Messages<PetSaid>>();
    assert_eq!(
        MessageCursor::default().read(said).collect::<Vec<_>>(),
        [&PetSaid {
            pet,
            text: "Hi!".into(),
        }]
    );
}
