//! Trace the actual startup systems without opening a window or reading a pak.
use bevy::{
    asset::{
        AssetMetaCheck,
        io::{AssetReader, AssetReaderError, AssetSourceBuilder, PathStream, Reader, VecReader},
    },
    prelude::*,
};
use lifthrasir_client::core::GameState;
use lifthrasir_client_ui::{
    cursor::NativeCursorPlugin,
    screens::{login::LoginScreenPlugin, menu_background::MenuBackgroundPlugin},
};
use std::{
    collections::BTreeSet,
    env, fs,
    path::{Path, PathBuf},
    sync::mpsc,
    time::Duration,
};

/// Bevy checks metadata before selecting a loader, even for headless images and fonts.
struct Trace(mpsc::Sender<PathBuf>);

impl AssetReader for Trace {
    async fn read_meta<'a>(&'a self, path: &'a Path) -> Result<impl Reader + 'a, AssetReaderError> {
        self.0.send(path.into()).expect("login trace receiver");
        // Stop here: NotFound would continue to loader selection and asset decoding.
        Err::<VecReader, _>(std::io::Error::other("tracing login dependency").into())
    }

    async fn read<'a>(&'a self, path: &'a Path) -> Result<impl Reader + 'a, AssetReaderError> {
        Err::<VecReader, _>(AssetReaderError::NotFound(path.into()))
    }

    async fn read_directory<'a>(
        &'a self,
        path: &'a Path,
    ) -> Result<Box<PathStream>, AssetReaderError> {
        Err(AssetReaderError::NotFound(path.into()))
    }

    async fn is_directory<'a>(&'a self, _: &'a Path) -> Result<bool, AssetReaderError> {
        Ok(false)
    }
}

/// Each load task owns the asset server. The last one drops the reader and closes the channel.
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let (tx, rx) = mpsc::channel();
    let mut app = App::new();
    app.register_asset_source(
        "ro",
        AssetSourceBuilder::new(move || Box::new(Trace(tx.clone()))),
    )
    .add_plugins((
        MinimalPlugins,
        AssetPlugin {
            meta_check: AssetMetaCheck::Always,
            ..default()
        },
        bevy::scene::ScenePlugin,
    ))
    .init_asset::<Image>()
    .init_asset::<Font>()
    .add_plugins((
        lifthrasir_assets::catalogs::ContentCatalogPlugin,
        NativeCursorPlugin,
        MenuBackgroundPlugin,
        LoginScreenPlugin,
    ));
    app.world_mut().run_schedule(Startup);
    app.world_mut().run_schedule(OnEnter(GameState::Login));
    drop(app);

    let mut paths = BTreeSet::new();
    loop {
        match rx.recv_timeout(Duration::from_secs(30)) {
            Ok(path) => {
                paths.insert(lifthrasir_distribution::normalize(
                    path.to_str().ok_or("non-UTF-8 login path")?,
                )?);
            }
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
            Err(e) => return Err(e.into()),
        }
    }
    assert!(!paths.is_empty(), "no login assets requested");
    let out = PathBuf::from(env::var_os("OUT_DIR").ok_or("missing OUT_DIR")?);
    fs::write(
        out.join("login_paths.rs"),
        format!("&{:?}", paths.into_iter().collect::<Vec<_>>()),
    )?;
    Ok(())
}
