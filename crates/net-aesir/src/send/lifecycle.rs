use bevy::prelude::*;
use bevy_auto_plugin::prelude::auto_add_system;
use bevy_quinnet::client::{QuinnetClient, client_connected};
use net_contract::commands::{
    ConnectCharServer, ConnectLogin, ConnectZone, LeaveZone, LocalMapLoaded, LocalPlayerReady,
    Logout, RespawnRequested,
};
use net_contract::events::{HomunculusReady, LoginRefused, MapChangeRequested, ZoneDisconnected};
use net_contract::state::ZoneSessionGeneration;

use crate::channels::{CONTROL, GAMEPLAY};
use crate::character::{CharPhase, PendingAuth, QuicCharState};
use crate::envelope::Body;
use crate::login::{LoginPhase, Pending, QuicLoginState};
use crate::proto::aesir::net::{MapLoaded, Respawn};
use crate::security::SessionSecurity;
use crate::zone::flow::handshake::fail_zone_session;
use crate::zone::{QuicZoneState, ZoneAuth, ZonePhase};

/// Pure outcome of the map asset becoming ready: the next phase, or `None` when out of phase.
fn map_loaded_next(phase: ZonePhase) -> Option<ZonePhase> {
    (phase == ZonePhase::Entering).then_some(ZonePhase::MapReady)
}

/// Pure outcome of the local player entity becoming ready: the next phase, or
/// `None` when out of phase.
fn player_ready_next(phase: ZonePhase) -> Option<ZonePhase> {
    (phase == ZonePhase::MapReady).then_some(ZonePhase::Playing)
}

/// Open the login-server connection and arm the login handshake.
///
/// On an immediate connect error, surface the existing `LoginRefused` contract
/// event (mirroring `login::flow::quic_handle_connection_lost`) so the domain's
/// failure path stays identical whether the failure is at connect or in-flight.
#[auto_add_system(plugin = crate::AesirNetPlugin, schedule = Update)]
pub fn handle_connect_login(
    mut events: MessageReader<ConnectLogin>,
    mut security: ResMut<SessionSecurity>,
    mut client: ResMut<QuinnetClient>,
    mut login_state: ResMut<QuicLoginState>,
    mut refused: MessageWriter<LoginRefused>,
) {
    for cmd in events.read() {
        if let Err(e) = security.login(&mut client, &cmd.address, &cmd.trust) {
            error!("failed to connect to login server {}: {e}", cmd.address);
            refused.write(LoginRefused {
                username: cmd.username.clone(),
                error_code: 3,
                error_message: format!("connection failed: {e}"),
                block_date: None,
            });
            continue;
        }
        login_state.start_connecting(Pending {
            username: cmd.username.clone(),
            password: cmd.password.clone(),
            client_version: cmd.client_version,
            build: cmd.build.clone(),
        });
    }
}

/// Open the char-server connection and arm the char-session handshake.
#[auto_add_system(plugin = crate::AesirNetPlugin, schedule = Update)]
pub fn handle_connect_char_server(
    mut events: MessageReader<ConnectCharServer>,
    security: Res<SessionSecurity>,
    mut disconnected: MessageWriter<ZoneDisconnected>,
    mut client: ResMut<QuinnetClient>,
    mut char_state: ResMut<QuicCharState>,
) {
    for cmd in events.read() {
        if let Err(e) = security.connect(&mut client, &cmd.address) {
            disconnected.write(ZoneDisconnected {
                reason: format!("Character server connection failed: {e}"),
            });
            continue;
        }
        char_state.start_connecting(PendingAuth {
            account_id: cmd.account_id,
            login_id1: cmd.login_id1,
            login_id2: cmd.login_id2,
            sex: cmd.sex,
        });
    }
}

/// Open the zone-server connection and arm the zone handshake.
#[auto_add_system(plugin = crate::AesirNetPlugin, schedule = Update)]
pub fn handle_connect_zone(
    mut events: MessageReader<ConnectZone>,
    security: Res<SessionSecurity>,
    mut client: ResMut<QuinnetClient>,
    mut zone_state: ResMut<QuicZoneState>,
    mut disconnected: MessageWriter<ZoneDisconnected>,
) {
    for cmd in events.read() {
        if let Err(e) = security.connect(&mut client, &cmd.address) {
            error!("failed to connect to zone server {}: {e}", cmd.address);
            disconnected.write(ZoneDisconnected {
                reason: format!("connection failed: {e}"),
            });
            continue;
        }
        zone_state.start_connecting(
            ZoneAuth {
                account_id: cmd.account_id,
                login_id1: cmd.login_id1,
                login_id2: cmd.login_id2,
                sex: cmd.sex,
                char_id: cmd.char_id,
                zone_auth_token: cmd.zone_auth_token.clone(),
            },
            cmd.map_name.clone(),
        );
    }
}

/// Drive the zone map-load handshake from the domain readiness signals.
///
/// Latches `LocalPlayerReady` onto `QuicZoneState` ([`reset_handshake_on_warp`]
/// latches `LocalMapLoaded`) so signal order versus phase never matters, then
/// advances the phase machine: once **both** the map and the local player are ready
/// while `Entering`, send `MapLoaded` (legacy CZ_NOTIFY_ACTORINIT) and move to
/// `MapReady`, then immediately to `Playing` (the gate the gameplay senders wait
/// on). A redirected session has nothing left to load on its old zone.
///
/// `MapLoaded` must wait for the player, not just the map: the server answers
/// it with the login self-sync (own `UnitStateChange`, status params, cart
/// dump), and its consumers resolve `unit_id` through the entity registry. If
/// the ack went out before the local player is spawned and registered, that
/// sync would arrive early and be dropped on the registry miss (e.g. a
/// relogged merchant's cart never rendering). The player spawn is purely
/// client-driven (spawn cell comes from `EnterAck`), so nothing here waits on
/// the server.
#[auto_add_system(plugin = crate::AesirNetPlugin, schedule = Update, config(after = reset_handshake_on_warp))]
pub fn advance_zone_handshake(
    mut player_ready: MessageReader<LocalPlayerReady>,
    mut client: ResMut<QuinnetClient>,
    mut state: ResMut<QuicZoneState>,
    mut homunculus_ready: MessageWriter<HomunculusReady>,
    mut disconnected: MessageWriter<ZoneDisconnected>,
) {
    if !player_ready.is_empty() {
        player_ready.clear();
        state.player_ready_signal = true;
    }
    if state.redirected {
        return;
    }

    if state.map_loaded_signal
        && state.player_ready_signal
        && let Some(next) = map_loaded_next(state.phase)
    {
        if let Err(e) = state.send(&mut client, CONTROL, Body::MapLoaded(MapLoaded {})) {
            let reason = format!("failed to send MapLoaded: {e}");
            if let Some(event) = fail_zone_session(&mut state, reason) {
                error!("{}", event.reason);
                disconnected.write(event);
            }
            return;
        }
        debug!("zone handshake: MapLoaded sent (map + player ready)");
        state.phase = next;
    }

    if state.player_ready_signal
        && let Some(next) = player_ready_next(state.phase)
    {
        state.phase = next;
        homunculus_ready.write(HomunculusReady {
            generation: ZoneSessionGeneration(state.connection_epoch),
        });
    }
}

/// Tear down the zone session when the domain leaves the zone (return to login).
///
/// Resets the phase to `Disconnected` and clears the handshake latches so a later
/// re-entry starts from a clean state machine rather than a stale `Playing`/latched one.
#[auto_add_system(plugin = crate::AesirNetPlugin, schedule = Update)]
pub fn handle_leave_zone(mut events: MessageReader<LeaveZone>, mut state: ResMut<QuicZoneState>) {
    for _ in events.read() {
        state.phase = ZonePhase::Disconnected;
        state.map_loaded_signal = false;
        state.player_ready_signal = false;
    }
}

/// End the account session: close every connection and disarm the login and char
/// handshakes, so the close is not reported as a lost connection.
#[auto_add_system(plugin = crate::AesirNetPlugin, schedule = Update)]
pub fn handle_logout(
    mut events: MessageReader<Logout>,
    mut client: ResMut<QuinnetClient>,
    mut login_state: ResMut<QuicLoginState>,
    mut char_state: ResMut<QuicCharState>,
) {
    if events.read().count() == 0 {
        return;
    }
    client.close_all_connections();
    login_state.phase = LoginPhase::Disconnected;
    char_state.phase = CharPhase::Disconnected;
}

/// Latch the finished map, then re-arm the map-load handshake on a server warp.
///
/// `MapChangeRequested` means the client is unloading and reloading a map, so the
/// handshake must replay: reset to `Entering` and clear the latched map signal so
/// the next `LocalMapLoaded` re-sends `MapLoaded`. A `LocalMapLoaded` read together
/// with the warp is for the map the warp replaces, so it is latched first. The player
/// entity survives a warp, so `player_ready_signal` is intentionally kept.
#[auto_add_system(plugin = crate::AesirNetPlugin, schedule = Update, config(after = crate::zone::flow::warp::zone_drain_warp))]
pub fn reset_handshake_on_warp(
    mut map_loaded: MessageReader<LocalMapLoaded>,
    mut events: MessageReader<MapChangeRequested>,
    mut state: ResMut<QuicZoneState>,
) {
    if map_loaded.read().count() > 0 {
        state.map_loaded_signal = true;
    }
    for _ in events.read() {
        state.phase = ZonePhase::Entering;
        state.map_loaded_signal = false;
    }
}

fn respawn_body(r: &RespawnRequested) -> Body {
    Body::Respawn(Respawn { r#type: r.type_ })
}

/// Send the death-screen respawn request (save point or char select).
#[auto_add_system(
    plugin = crate::AesirNetPlugin,
    schedule = Update,
    config(run_if = client_connected)
)]
pub fn send_respawn_requests(
    mut events: MessageReader<RespawnRequested>,
    mut client: ResMut<QuinnetClient>,
    mut zone: ResMut<QuicZoneState>,
) {
    if zone.phase != ZonePhase::Playing {
        events.clear();
        return;
    }
    for ev in events.read() {
        if let Err(e) = zone.send(&mut client, GAMEPLAY, respawn_body(ev)) {
            error!("failed to send Respawn: {e}");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn map_loaded_in_entering_advances_to_map_ready() {
        assert_eq!(
            map_loaded_next(ZonePhase::Entering),
            Some(ZonePhase::MapReady)
        );
    }

    #[test]
    fn map_loaded_out_of_phase_is_ignored() {
        assert_eq!(map_loaded_next(ZonePhase::AuthSent), None);
        assert_eq!(map_loaded_next(ZonePhase::MapReady), None);
    }

    #[test]
    fn player_ready_in_map_ready_advances_to_playing() {
        assert_eq!(
            player_ready_next(ZonePhase::MapReady),
            Some(ZonePhase::Playing)
        );
    }

    #[test]
    fn player_ready_out_of_phase_is_ignored() {
        assert_eq!(player_ready_next(ZonePhase::Entering), None);
        assert_eq!(player_ready_next(ZonePhase::Playing), None);
    }

    #[test]
    fn respawn_body_carries_type_save_point() {
        match respawn_body(&RespawnRequested { type_: 0 }) {
            Body::Respawn(Respawn { r#type }) => assert_eq!(r#type, 0u32),
            other => panic!("expected Body::Respawn, got {other:?}"),
        }
    }

    #[test]
    fn respawn_body_carries_type_char_select() {
        match respawn_body(&RespawnRequested { type_: 1 }) {
            Body::Respawn(Respawn { r#type }) => assert_eq!(r#type, 1u32),
            other => panic!("expected Body::Respawn, got {other:?}"),
        }
    }
}
