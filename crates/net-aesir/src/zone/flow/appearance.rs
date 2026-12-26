use bevy::prelude::*;
use bevy_auto_plugin::prelude::auto_add_system;
use bevy_quinnet::client::client_connected;
use net_contract::events::{CostumesHiddenChanged, UnitHatEffectsChanged};

use super::super::mapping::appearance::{player_setting, unit_hat_effects};
use crate::{dispatch::IncomingMessage, envelope::Body};

#[auto_add_system(
    plugin = crate::AesirNetPlugin,
    schedule = Update,
    config(run_if = client_connected)
)]
pub fn zone_drain_appearance(
    mut incoming: MessageReader<IncomingMessage>,
    mut hat_effects: MessageWriter<UnitHatEffectsChanged>,
    mut costumes: MessageWriter<CostumesHiddenChanged>,
) {
    for message in incoming.read() {
        match &message.body {
            Body::UnitHatEffects(effects) => {
                hat_effects.write(unit_hat_effects(effects.clone()));
            }
            Body::PlayerSettingState(state) => {
                if let Some(changed) = player_setting(*state) {
                    costumes.write(changed);
                }
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::channels::{GAMEPLAY, WORLD};
    use crate::proto::aesir::net;

    fn drain<M: Message + Clone>(channel: u8, bodies: Vec<Body>) -> Vec<M> {
        let mut app = App::new();
        app.add_message::<IncomingMessage>()
            .add_message::<UnitHatEffectsChanged>()
            .add_message::<CostumesHiddenChanged>()
            .add_systems(Update, zone_drain_appearance);
        for body in bodies {
            app.world_mut().write_message(IncomingMessage {
                sequence: 0,
                channel,
                body,
            });
        }
        app.update();
        app.world()
            .resource::<Messages<M>>()
            .iter_current_update_messages()
            .cloned()
            .collect()
    }

    #[test]
    fn hat_effects_keep_the_unit_state_and_every_id() {
        let changes: Vec<UnitHatEffectsChanged> = drain(
            WORLD,
            vec![Body::UnitHatEffects(net::UnitHatEffects {
                gid: 150001,
                enabled: true,
                effect_ids: vec![12, 40],
            })],
        );
        assert_eq!(
            changes,
            [UnitHatEffectsChanged {
                gid: 150001,
                enabled: true,
                effect_ids: vec![12, 40],
            }]
        );
    }

    #[test]
    fn only_the_hide_costumes_setting_changes_costumes() {
        let state = |setting, enabled| {
            Body::PlayerSettingState(net::PlayerSettingState { setting, enabled })
        };
        let hide_costumes = net::PlayerSetting::HideCostumes as i32;
        let changes: Vec<CostumesHiddenChanged> = drain(
            GAMEPLAY,
            vec![
                state(hide_costumes, true),
                state(0, true),
                state(99, true),
                state(hide_costumes, false),
            ],
        );
        assert_eq!(
            changes,
            [
                CostumesHiddenChanged { hidden: true },
                CostumesHiddenChanged { hidden: false },
            ]
        );
    }
}
