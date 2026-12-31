use bevy::prelude::*;
use bevy_auto_plugin::prelude::auto_add_system;
use bevy_quinnet::client::client_connected;

use super::super::mapping::warp::map_move;
use crate::channels::CONTROL;
use crate::dispatch::IncomingMessage;
use crate::envelope::Body;
use crate::zone::QuicZoneState;
use net_contract::events::MapChangeRequested;

/// Drains the control channel for server-commanded map changes (warps).
///
/// A zone moves only a player it let in. An earlier move would re-arm the map-load
/// handshake, and with it pass the session off as accepted.
#[auto_add_system(
    plugin = crate::AesirNetPlugin,
    schedule = Update,
    config(run_if = client_connected, after = super::handshake::zone_drain_control)
)]
pub fn zone_drain_warp(
    state: Res<QuicZoneState>,
    mut incoming: MessageReader<IncomingMessage>,
    mut writer: MessageWriter<MapChangeRequested>,
) {
    for msg in incoming.read() {
        if msg.channel != CONTROL || !state.phase.authenticated() {
            continue;
        }
        if let Body::MapMove(m) = msg.body.clone() {
            writer.write(map_move(m));
        }
    }
}
