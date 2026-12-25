use bevy::prelude::*;
use bevy_auto_plugin::prelude::auto_add_system;
use bevy_quinnet::client::client_connected;

use super::super::mapping::stats::{
    param_change, respawn_result, resurrect, sprite_change, stat_up_result, unit_hp,
};
use crate::dispatch::IncomingMessage;
use crate::envelope::Body;
use net_contract::events::{
    ParamChanged, RespawnResultReceived, StatRaised, UnitHpChanged, UnitResurrected,
    UnitSpriteChanged,
};

/// Drains stat bodies. These span the gameplay and world channels, so the match
/// is on the `Body` variant directly, not the channel. `Respawn` is client→server
/// (CZ_RESTART) and never inbound; only its refusal, `RespawnResult`, is drained here.
#[auto_add_system(
    plugin = crate::AesirNetPlugin,
    schedule = Update,
    config(run_if = client_connected)
)]
pub fn zone_drain_stats(
    mut incoming: MessageReader<IncomingMessage>,
    mut param: MessageWriter<ParamChanged>,
    mut hp: MessageWriter<UnitHpChanged>,
    mut raised: MessageWriter<StatRaised>,
    mut sprite: MessageWriter<UnitSpriteChanged>,
    mut resurrected: MessageWriter<UnitResurrected>,
    mut respawn: MessageWriter<RespawnResultReceived>,
) {
    for msg in incoming.read() {
        match msg.body.clone() {
            Body::ParamChange(p) => {
                param.write(param_change(p));
            }
            Body::UnitHp(u) => {
                hp.write(unit_hp(u));
            }
            Body::StatUpResult(s) => {
                raised.write(stat_up_result(s));
            }
            Body::SpriteChange(s) => {
                sprite.write(sprite_change(s));
            }
            Body::Resurrect(r) => {
                resurrected.write(resurrect(r));
            }
            Body::RespawnResult(r) => {
                respawn.write(respawn_result(r));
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

    fn drain(bodies: Vec<(u8, Body)>) -> App {
        let mut app = App::new();
        app.add_message::<IncomingMessage>()
            .add_message::<ParamChanged>()
            .add_message::<UnitHpChanged>()
            .add_message::<StatRaised>()
            .add_message::<UnitSpriteChanged>()
            .add_message::<UnitResurrected>()
            .add_message::<RespawnResultReceived>()
            .add_systems(Update, zone_drain_stats);

        let mut incoming = app.world_mut().resource_mut::<Messages<IncomingMessage>>();
        for (channel, body) in bodies {
            incoming.write(IncomingMessage {
                channel,
                sequence: 0,
                body,
            });
        }
        app.update();
        app
    }

    #[test]
    fn param_change_on_gameplay_produces_one_param_changed() {
        let app = drain(vec![(
            GAMEPLAY,
            Body::ParamChange(net::ParamChange {
                var_id: 5,
                value: 4_294_967_296,
            }),
        )]);

        let param = app.world().resource::<Messages<ParamChanged>>();
        let events: Vec<_> = param.iter_current_update_messages().collect();
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].var, 5);
        assert_eq!(events[0].value, 4_294_967_296);
    }

    #[test]
    fn stat_allocation_results_preserve_success_and_rejection() {
        let app = drain(vec![
            (
                GAMEPLAY,
                Body::StatUpResult(net::StatUpResult {
                    stat_id: 13,
                    ok: true,
                    value: 91,
                }),
            ),
            (
                GAMEPLAY,
                Body::StatUpResult(net::StatUpResult {
                    stat_id: 14,
                    ok: false,
                    value: 10,
                }),
            ),
        ]);
        let messages = app.world().resource::<Messages<StatRaised>>();
        let results: Vec<_> = messages
            .iter_current_update_messages()
            .map(|result| (result.stat_id, result.ok, result.value))
            .collect();
        assert_eq!(results, vec![(13, true, 91), (14, false, 10)]);
    }

    #[test]
    fn refused_character_select_keeps_type_and_ok() {
        let app = drain(vec![(
            GAMEPLAY,
            Body::RespawnResult(net::RespawnResult {
                r#type: 1,
                ok: false,
            }),
        )]);
        let messages = app.world().resource::<Messages<RespawnResultReceived>>();
        let results: Vec<_> = messages
            .iter_current_update_messages()
            .map(|result| (result.type_, result.ok))
            .collect();
        assert_eq!(results, vec![(1, false)]);
    }

    #[test]
    fn unit_hp_on_world_produces_one_unit_hp_changed() {
        let app = drain(vec![(
            WORLD,
            Body::UnitHp(net::UnitHp {
                id: 150001,
                hp: 3000,
                max_hp: 4200,
            }),
        )]);

        let hp = app.world().resource::<Messages<UnitHpChanged>>();
        let events: Vec<_> = hp.iter_current_update_messages().collect();
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].gid, 150001);
    }
}
