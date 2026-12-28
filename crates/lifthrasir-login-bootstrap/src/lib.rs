//! Cold desktop login dependencies shared by the publisher and the desktop host.

/// Normalized paths required from the source pak, excluding publisher-generated assets.
pub const LOGIN_PATHS: &[&str] = include!(concat!(env!("OUT_DIR"), "/login_paths.rs"));
