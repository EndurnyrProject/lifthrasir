use bevy::prelude::*;
use bevy_auto_plugin::prelude::auto_add_system;
use bevy_quinnet::client::client_connected;
use net_contract::{events::PetIngress, state::ZoneSessionGeneration};

use crate::{
    dispatch::IncomingMessage,
    zone::{QuicZoneState, ZonePhase, mapping::pet::ingress},
};

#[auto_add_system(plugin = crate::AesirNetPlugin, schedule = Update, config(run_if = client_connected, after = crate::zone::session::publish_zone_session, before = crate::send::lifecycle::advance_zone_handshake))]
pub fn zone_drain_pet(
    zone: Res<QuicZoneState>,
    mut incoming: MessageReader<IncomingMessage>,
    mut out: MessageWriter<PetIngress>,
) {
    if !matches!(
        zone.phase,
        ZonePhase::Entering | ZonePhase::MapReady | ZonePhase::Playing
    ) {
        incoming.clear();
        return;
    }
    for message in incoming.read() {
        if let Some(payload) = ingress(message) {
            out.write(PetIngress {
                generation: ZoneSessionGeneration(zone.connection_epoch),
                sequence: message.sequence,
                payload,
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        channels::{BULK, GAMEPLAY, WORLD},
        envelope::Body,
        proto::aesir::net,
    };
    use net_contract::{
        dto::{PetChange, PetEgg, PetError, PetEvolution, PetMaterial, PetSnapshot},
        events::PetIngressPayload as Ingress,
    };

    fn change(r#type: i32, value: i32) -> Body {
        Body::PetStateChange(net::PetStateChange {
            gid: 5,
            r#type,
            value,
        })
    }

    #[test]
    fn pet_ingress_maps_every_body_on_its_channel() {
        let mut app = App::new();
        app.add_message::<IncomingMessage>()
            .add_message::<PetIngress>()
            .insert_resource(QuicZoneState {
                phase: ZonePhase::Playing,
                connection_epoch: 4,
                ..default()
            })
            .add_systems(Update, zone_drain_pet);
        let state = Body::PetPrivateState(net::PetPrivateState {
            gid: 5,
            name: "Pip".into(),
            food_item_id: 531,
            evolutions: vec![net::PetEvolution {
                egg_item_id: 9069,
                materials: vec![net::PetMaterial {
                    item_id: 969,
                    amount: 3,
                }],
            }],
            ..default()
        });
        let result = |error| {
            Body::PetResult(net::PetResult {
                request_id: 42,
                success: false,
                error,
                ..default()
            })
        };
        for (sequence, (channel, body)) in [
            (BULK, state.clone()),
            (WORLD, change(1, 910)),
            (WORLD, change(3, 10013)),
            (WORLD, change(6, 1)),
            // A change type this client does not know, and a body on a wrong channel.
            (WORLD, change(99, 1)),
            (GAMEPLAY, state),
            (
                GAMEPLAY,
                Body::PetEggList(net::PetEggList {
                    indexes: vec![4, 6],
                    eggs: vec![net::PetEgg {
                        index: 4,
                        name: "Pip".into(),
                        level: 9,
                        class_id: 1002,
                    }],
                }),
            ),
            (
                GAMEPLAY,
                result(net::PetError::EvolutionFailMaterial as i32),
            ),
            (GAMEPLAY, result(777)),
        ]
        .into_iter()
        .enumerate()
        {
            app.world_mut().write_message(IncomingMessage {
                channel,
                sequence: sequence as u32,
                body,
            });
        }
        app.update();
        let seen: Vec<_> = app
            .world()
            .resource::<Messages<PetIngress>>()
            .iter_current_update_messages()
            .map(|event| {
                assert_eq!(event.generation, ZoneSessionGeneration(4));
                (event.sequence, event.payload.clone())
            })
            .collect();
        let changed = |change| Ingress::Changed { gid: 5, change };
        let failed = |error| Ingress::Result {
            request_id: 42,
            success: false,
            error,
        };
        assert_eq!(
            seen,
            [
                (
                    0,
                    Ingress::State(PetSnapshot {
                        gid: 5,
                        name: "Pip".into(),
                        food_item_id: 531,
                        evolutions: vec![PetEvolution {
                            egg_item_id: 9069,
                            materials: vec![PetMaterial {
                                item_id: 969,
                                amount: 3,
                            }],
                        }],
                        ..default()
                    })
                ),
                (1, changed(PetChange::Intimacy(910))),
                (2, changed(PetChange::Accessory(10013))),
                (3, changed(PetChange::Egg)),
                (
                    6,
                    Ingress::EggsOffered {
                        indexes: vec![4, 6],
                        eggs: vec![PetEgg {
                            index: 4,
                            name: "Pip".into(),
                            level: 9,
                            class_id: 1002,
                        }],
                    }
                ),
                (7, failed(PetError::EvolutionMissingMaterials)),
                (8, failed(PetError::Unknown(777))),
            ]
        );
    }
}
