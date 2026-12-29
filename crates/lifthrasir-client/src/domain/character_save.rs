//! Small per-character RON saves use files on desktop and localStorage in browsers.

use std::io;
use std::path::{Path, PathBuf};

/// The browser key mirrors the path relative to the desktop config directory.
fn key(folder: &str, char_id: u32) -> PathBuf {
    Path::new("lifthrasir")
        .join(folder)
        .join(format!("{char_id}.ron"))
}

#[cfg(not(target_arch = "wasm32"))]
pub(super) fn path(folder: &str, override_var: &str, char_id: u32) -> PathBuf {
    if let Some(dir) = std::env::var_os(override_var) {
        return PathBuf::from(dir).join(format!("{char_id}.ron"));
    }
    dirs::config_dir()
        .map(|dir| dir.join(key(folder, char_id)))
        .unwrap_or_default()
}

#[cfg(not(target_arch = "wasm32"))]
pub(super) use std::fs::read_to_string as read;

#[cfg(not(target_arch = "wasm32"))]
pub(super) fn write(path: &Path, text: &str) -> io::Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::write(path, text)
}

#[cfg(target_arch = "wasm32")]
pub(super) fn path(folder: &str, _override_var: &str, char_id: u32) -> PathBuf {
    key(folder, char_id)
}

#[cfg(target_arch = "wasm32")]
fn storage() -> io::Result<web_sys::Storage> {
    web_sys::window()
        .and_then(|window| window.local_storage().ok().flatten())
        .ok_or_else(|| io::Error::other("localStorage unavailable"))
}

#[cfg(target_arch = "wasm32")]
pub(super) fn read(path: &Path) -> io::Result<String> {
    storage()?
        .get_item(&path.to_string_lossy())
        .map_err(|_| io::Error::other("localStorage read failed"))?
        .ok_or_else(|| io::ErrorKind::NotFound.into())
}

#[cfg(target_arch = "wasm32")]
pub(super) fn write(path: &Path, text: &str) -> io::Result<()> {
    storage()?
        .set_item(&path.to_string_lossy(), text)
        .map_err(|_| io::Error::other("localStorage write failed"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn browser_keys_require_no_config_directory_and_isolate_characters_and_saves() {
        assert_eq!(key("quests", 23), Path::new("lifthrasir/quests/23.ron"));
        assert_ne!(key("quests", 23), key("hotbar", 23));
        assert_ne!(key("quests", 23), key("quests", 24));
    }
}
