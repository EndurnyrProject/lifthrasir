use bevy::prelude::*;
use bevy_auto_plugin::prelude::auto_add_system;
use bevy_quinnet::client::client_connected;

use super::super::mapping::monster_sense::monster_sensed;
use crate::dispatch::IncomingMessage;
use crate::envelope::Body;
use net_contract::events::MonsterSensed;

#[auto_add_system(
    plugin = crate::AesirNetPlugin,
    schedule = Update,
    config(run_if = client_connected)
)]
pub fn zone_drain_monster_sense(
    mut incoming: MessageReader<IncomingMessage>,
    mut sensed: MessageWriter<MonsterSensed>,
) {
    for msg in incoming.read() {
        if let Body::EstimationResult(result) = &msg.body {
            sensed.write(monster_sensed(*result));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::channels::WORLD;
    use crate::proto::aesir::net;

    #[test]
    fn estimation_result_keeps_every_stat_and_the_element_order() {
        let mut app = App::new();
        app.add_message::<IncomingMessage>()
            .add_message::<MonsterSensed>()
            .add_systems(Update, zone_drain_monster_sense);
        app.world_mut().write_message(IncomingMessage {
            sequence: 0,
            channel: WORLD,
            body: Body::EstimationResult(net::EstimationResult {
                target_id: 2_000_042,
                class_id: 1031,
                level: 14,
                size: 1,
                hp: 524,
                def: 3,
                race: 5,
                mdef: 10,
                element: 7,
                water_modifier: 1,
                earth_modifier: 2,
                fire_modifier: 3,
                wind_modifier: 4,
                poison_modifier: 5,
                holy_modifier: 6,
                shadow_modifier: 7,
                ghost_modifier: 0,
                undead_modifier: -25,
                server_tick: 99,
            }),
        });
        app.update();

        let sensed: Vec<_> = app
            .world()
            .resource::<Messages<MonsterSensed>>()
            .iter_current_update_messages()
            .copied()
            .collect();
        assert_eq!(
            sensed,
            [MonsterSensed {
                gid: 2_000_042,
                class_id: 1031,
                level: 14,
                hp: 524,
                def: 3,
                mdef: 10,
                size: 1,
                race: 5,
                element: 7,
                damage_taken: [1, 2, 3, 4, 5, 6, 7, 0, -25],
            }]
        );
    }
}
