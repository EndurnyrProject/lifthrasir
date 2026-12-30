pub mod flow;
pub mod mapping;
#[cfg(test)]
mod redirect_tests;
pub mod session;

use bevy::prelude::*;
use bevy_auto_plugin::prelude::auto_init_resource;
use bevy_quinnet::client::{ClientSendError, QuinnetClient};

use crate::connection::QuicConnection;
use crate::envelope::Body;
use crate::proto::aesir::net;

/// Phase of the long-lived QUIC zone-server session.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum ZonePhase {
    #[default]
    Disconnected,
    Connecting,
    HelloSent,
    AuthSent,
    Entering,
    MapReady,
    Playing,
    Failed,
}

impl ZonePhase {
    /// The zone has accepted SessionAuth, even if its map is still loading.
    fn authenticated(self) -> bool {
        matches!(self, Self::Entering | Self::MapReady | Self::Playing)
    }
}

/// Session credentials carried from login or a zone redirect, sent in zone `SessionAuth`.
#[derive(Debug, Clone, Default)]
pub struct ZoneAuth {
    pub account_id: u32,
    pub login_id1: u32,
    pub login_id2: u32,
    pub sex: u32,
    pub char_id: u32,
    /// Single-use handoff token from `ZoneServerInfo`, echoed in `SessionAuth.zone_auth_token`.
    pub zone_auth_token: Vec<u8>,
}

/// The spawn cell carried by `EnterAck`, stored for the local-player spawn.
#[derive(Debug, Clone, Copy, Default)]
pub struct ZoneSpawn {
    pub account_id: u32,
    pub x: u32,
    pub y: u32,
    pub dir: u32,
    pub start_time: u64,
}

/// Drives the QUIC zone-server flow: tracks the session phase, owns the
/// seq-counting `QuicConnection`, holds session credentials and the target map,
/// and stashes the spawn cell from `EnterAck`. Also holds the in-flight
/// `TimeSync` send timestamp for RTT-corrected clock sync.
#[derive(Resource, Default)]
#[auto_init_resource(plugin = crate::AesirNetPlugin)]
pub struct QuicZoneState {
    pub phase: ZonePhase,
    pub conn: QuicConnection,
    /// Monotonic epoch advanced by each successfully opened zone connection.
    pub connection_epoch: u64,
    pub auth: ZoneAuth,
    pub map_name: String,
    pub spawn: Option<ZoneSpawn>,
    /// Client `Time<Real>` millisecond timestamp of the in-flight `TimeSync`,
    /// consumed when its `TimeSyncAck` returns to measure RTT. `None` when idle.
    pub time_sync_sent_ms: Option<i64>,
    /// Latched `LocalMapLoaded` signal; gates the `Entering -> MapReady` advance.
    pub map_loaded_signal: bool,
    /// Latched `LocalPlayerReady` signal; gates the `MapReady -> Playing` advance.
    /// Survives a warp (the player entity persists), so it is not cleared on map change.
    pub player_ready_signal: bool,
    /// The server moved this session to another zone: the open connection is spent and
    /// its loss is expected until the next [`start_connecting`](Self::start_connecting).
    pub redirected: bool,
}

impl QuicZoneState {
    /// Begin a fresh zone-server session: reset the seq counter, stash credentials
    /// and the target map, clear any prior spawn, and arm the `Connecting` phase so
    /// `zone_send_hello` fires once the connection opens.
    pub fn start_connecting(&mut self, auth: ZoneAuth, map_name: String) {
        self.connection_epoch = self.connection_epoch.saturating_add(1);
        self.conn = QuicConnection::default();
        self.auth = auth;
        self.map_name = map_name;
        self.spawn = None;
        self.time_sync_sent_ms = None;
        self.phase = ZonePhase::Connecting;
        self.map_loaded_signal = false;
        self.player_ready_signal = false;
        self.redirected = false;
    }

    /// Encode and send a body on the given channel via the seq-counting connection.
    pub fn send(
        &mut self,
        client: &mut QuinnetClient,
        channel: u8,
        body: Body,
    ) -> Result<(), ClientSendError> {
        self.conn.send(client.connection_mut(), channel, body)
    }
}

impl ZoneSpawn {
    pub fn from_enter_ack(e: &net::EnterAck) -> Self {
        Self {
            account_id: e.account_id,
            x: e.x,
            y: e.y,
            dir: e.dir,
            start_time: e.start_time,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn start_connecting_resets_and_arms() {
        let mut state = QuicZoneState {
            phase: ZonePhase::Failed,
            spawn: Some(ZoneSpawn::default()),
            map_loaded_signal: true,
            player_ready_signal: true,
            ..Default::default()
        };
        state.start_connecting(
            ZoneAuth {
                account_id: 1,
                login_id1: 2,
                login_id2: 3,
                sex: 1,
                char_id: 4,
                zone_auth_token: vec![9, 9, 9],
            },
            "prontera".into(),
        );
        assert_eq!(state.phase, ZonePhase::Connecting);
        assert_eq!(state.auth.account_id, 1);
        assert_eq!(state.auth.char_id, 4);
        assert_eq!(state.map_name, "prontera");
        assert!(state.spawn.is_none());
        assert!(!state.map_loaded_signal);
        assert!(!state.player_ready_signal);
    }

    #[test]
    fn spawn_from_enter_ack_copies_cell() {
        let spawn = ZoneSpawn::from_enter_ack(&net::EnterAck {
            account_id: 2000001,
            x: 150,
            y: 99,
            dir: 4,
            start_time: 123456789,
            font: 0,
        });
        assert_eq!(spawn.account_id, 2000001);
        assert_eq!(spawn.x, 150);
        assert_eq!(spawn.y, 99);
        assert_eq!(spawn.dir, 4);
        assert_eq!(spawn.start_time, 123456789);
    }
}
