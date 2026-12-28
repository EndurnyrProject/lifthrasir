pub mod flow;
pub mod mapping;

use crate::connection::QuicConnection;
use bevy::prelude::*;
use bevy_auto_plugin::prelude::auto_init_resource;

/// Phase of the QUIC login handshake.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum LoginPhase {
    #[default]
    Disconnected,
    Connecting,
    HelloSent,
    Ready,
    LoginSent,
    Done,
    Failed,
}

/// In-flight credentials needed to build the `Hello` + `LoginRequest`.
#[derive(Debug, Clone, Default)]
pub struct Pending {
    pub username: String,
    pub password: String,
    pub client_version: u32,
    pub build: String,
}

/// Drives the QUIC login flow: tracks the handshake phase, owns the seq-counting
/// `QuicConnection`, and holds the credentials in flight.
#[derive(Resource, Default)]
#[auto_init_resource(plugin = crate::AesirNetPlugin)]
pub struct QuicLoginState {
    pub phase: LoginPhase,
    pub conn: QuicConnection,
    pub pending: Pending,
}

impl QuicLoginState {
    /// Begin a fresh login attempt: reset the seq counter, stash credentials, and
    /// arm the `Connecting` phase so `quic_send_hello` fires once the connection opens.
    pub fn start_connecting(&mut self, pending: Pending) {
        self.conn = QuicConnection::default();
        self.pending = pending;
        self.phase = LoginPhase::Connecting;
    }
}
