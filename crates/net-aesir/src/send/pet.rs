//! Pet commands use the authenticated zone session and gameplay channel.

use bevy::prelude::*;
use bevy_auto_plugin::prelude::auto_add_system;
use bevy_quinnet::client::QuinnetClient;
use net_contract::{commands::PetCommand, dto::PetAction as Action, events::PetSendFailed};

use crate::{
    channels::GAMEPLAY,
    envelope::Body,
    proto::aesir::net::{self, PetMenuAction as Menu, pet_request::Command},
    zone::{QuicZoneState, ZonePhase},
};

fn menu(action: Menu) -> Command {
    Command::Menu(net::PetMenuCommand {
        action: action as i32,
    })
}

fn pet_request_body(request: &PetCommand) -> Body {
    let command = match &request.action {
        Action::Catch { target_id } => Command::CatchTarget(net::PetCatchTargetCommand {
            target_id: *target_id,
        }),
        Action::Hatch { index } => Command::SelectEgg(net::PetSelectEggCommand { index: *index }),
        Action::Status => menu(Menu::PetMenuStatus),
        Action::Feed => menu(Menu::PetMenuFeed),
        Action::Perform => menu(Menu::PetMenuPerformance),
        Action::ReturnToEgg => menu(Menu::PetMenuReturnToEgg),
        Action::TakeOffAccessory => menu(Menu::PetMenuUnequip),
        Action::PutOnAccessory { index } => {
            Command::EquipAccessory(net::PetEquipAccessoryCommand { index: *index })
        }
        Action::Rename { name } => Command::Rename(net::PetRenameCommand { name: name.clone() }),
        Action::Talk { data } => Command::Emotion(net::PetEmotionCommand { data: *data }),
        Action::SetAutofeed { enabled } => {
            Command::SetAutofeed(net::PetSetAutofeedCommand { enabled: *enabled })
        }
        Action::Evolve { egg_item_id } => Command::Evolve(net::PetEvolveCommand {
            egg_item_id: *egg_item_id,
        }),
    };
    Body::PetRequest(net::PetRequest {
        request_id: request.request_id,
        command: Some(command),
    })
}

#[auto_add_system(plugin = crate::AesirNetPlugin, schedule = Last)]
pub fn send_pet_commands(
    mut requests: MessageReader<PetCommand>,
    mut failures: MessageWriter<PetSendFailed>,
    mut zone: ResMut<QuicZoneState>,
    mut client: ResMut<QuinnetClient>,
) {
    for request in requests.read() {
        let result = if request.generation.0 != zone.connection_epoch
            || zone.phase != ZonePhase::Playing
            || !client.is_connected()
        {
            Err("The zone is not ready for this command.".into())
        } else {
            zone.send(&mut client, GAMEPLAY, pet_request_body(request))
                .map_err(|error| error.to_string())
        };
        if let Err(reason) = result {
            failures.write(PetSendFailed {
                generation: request.generation,
                request_id: request.request_id,
                reason,
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::envelope;
    use net_contract::state::ZoneSessionGeneration;

    #[test]
    fn every_pet_action_reaches_its_own_command() {
        let cases = [
            (
                Action::Catch { target_id: 7 },
                Command::CatchTarget(net::PetCatchTargetCommand { target_id: 7 }),
            ),
            (
                Action::Hatch { index: 4 },
                Command::SelectEgg(net::PetSelectEggCommand { index: 4 }),
            ),
            (Action::Status, menu(Menu::PetMenuStatus)),
            (Action::Feed, menu(Menu::PetMenuFeed)),
            (Action::Perform, menu(Menu::PetMenuPerformance)),
            (Action::ReturnToEgg, menu(Menu::PetMenuReturnToEgg)),
            (Action::TakeOffAccessory, menu(Menu::PetMenuUnequip)),
            (
                Action::PutOnAccessory { index: 9 },
                Command::EquipAccessory(net::PetEquipAccessoryCommand { index: 9 }),
            ),
            (
                Action::Rename { name: "Pip".into() },
                Command::Rename(net::PetRenameCommand { name: "Pip".into() }),
            ),
            (
                Action::Talk { data: 2301 },
                Command::Emotion(net::PetEmotionCommand { data: 2301 }),
            ),
            (
                Action::SetAutofeed { enabled: true },
                Command::SetAutofeed(net::PetSetAutofeedCommand { enabled: true }),
            ),
            (
                Action::Evolve { egg_item_id: 9001 },
                Command::Evolve(net::PetEvolveCommand { egg_item_id: 9001 }),
            ),
        ];
        for (action, expected) in cases {
            let body = pet_request_body(&PetCommand {
                generation: ZoneSessionGeneration(9),
                request_id: u64::MAX,
                action,
            });
            let Some(Body::PetRequest(decoded)) =
                envelope::decode(&envelope::encode(7, body)).unwrap().body
            else {
                panic!("not a pet request")
            };
            assert_eq!(decoded.request_id, u64::MAX);
            assert_eq!(decoded.command, Some(expected));
        }
    }
}
