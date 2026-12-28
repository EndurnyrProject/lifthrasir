//! Online launch progress. Local installations do not insert this resource.
use bevy::prelude::*;

/// Only the host can mark a fully prepared session ready for login.
#[derive(Resource, Debug, Clone, PartialEq, Eq)]
pub enum StartupStatus {
    Checking,
    Downloading {
        path: String,
        done: u64,
        total: u64,
        bytes_per_sec: u64,
    },
    Blocked(String),
    Ready,
}

/// Request a fresh online validation after a blocked attempt.
#[derive(Message)]
pub struct RetryDistribution;
