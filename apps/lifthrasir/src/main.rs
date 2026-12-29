#[cfg(not(target_arch = "wasm32"))]
mod assets;
mod distribution;

use bevy::gltf::GltfPlugin;
use bevy::image::ImageSamplerDescriptor;
use bevy::prelude::*;
use bevy::window::{Window, WindowPlugin, WindowResolution};

/// Client version, baked in at build time by `build.rs` (release tag in CI,
/// `git describe` for local builds).
pub const VERSION: &str = env!("LIFTHRASIR_VERSION");

#[cfg(not(target_arch = "wasm32"))]
fn main() {
    let mut app = App::new();
    distribution::configure_assets(&mut app, std::path::Path::new("assets/loader.toml"))
        .unwrap_or_else(|e| panic!("Invalid assets/loader.toml: {e}"));

    run(app);
}

// The page supplies the installation settings after wasm-bindgen has initialized.
#[cfg(target_arch = "wasm32")]
fn main() {}

/// Start the browser client with the trusted installation files supplied by the page.
#[cfg(target_arch = "wasm32")]
#[wasm_bindgen::prelude::wasm_bindgen]
pub fn start(settings: &str, public_key: &[u8], routes: &str) -> Result<(), String> {
    let mut app = App::new();
    distribution::configure_assets(&mut app, settings, public_key)?;
    #[cfg(feature = "net-aesir")]
    app.insert_resource(
        toml::from_str::<net_aesir::WebTransportRoutes>(routes)
            .map_err(|e| format!("webtransport.toml: {e}"))?,
    );
    #[cfg(not(feature = "net-aesir"))]
    let _ = routes;
    run(app);
    Ok(())
}

/// Compose the same game and content plugins after the platform selects its asset source.
fn run(mut app: App) {
    // Required by Bevy's DlssInitPlugin (inside DefaultPlugins) to identify this application.
    #[cfg(feature = "dlss")]
    app.insert_resource(bevy::anti_alias::dlss::DlssProjectId(
        bevy::asset::uuid::uuid!("45e9d9b0-1a0d-4da9-83d1-cf5f8af1ff17"),
    ));

    let mut gltf_sampler = ImageSamplerDescriptor::linear();
    gltf_sampler.set_anisotropic_filter(16);

    app.add_plugins(
        DefaultPlugins
            .set(WindowPlugin {
                primary_window: Some(Window {
                    title: format!("Lifthrasir {VERSION}"),
                    resolution: WindowResolution::new(1280, 720),
                    #[cfg(target_arch = "wasm32")]
                    canvas: Some("#game".into()),
                    #[cfg(target_arch = "wasm32")]
                    fit_canvas_to_parent: true,
                    ..default()
                }),
                ..default()
            })
            .set(GltfPlugin {
                default_sampler: gltf_sampler,
                ..default()
            })
            // Silence bevy_hanabi's benign per-load "Failed to find material bind
            // group layout" error: textured particle effects (map smoke/emitter)
            // hit a one-frame layout-caching race at spawn; the frame is skipped
            // harmlessly and the effect renders fine.
            .set(bevy::log::LogPlugin {
                filter: format!("{},bevy_hanabi::render=off", bevy::log::DEFAULT_FILTER),
                ..default()
            }),
    );
    app.add_plugins(bevy::settings::SettingsPlugin::new(
        "com.github.endurnyrproject.lifthrasir",
    ));

    info!("Lifthrasir {VERSION}");

    // World-entity picking (attack/pickup/talk) is routed by bevy_picking mesh hits
    // instead of a shared-click race. `require_markers` keeps it opt-in: only the
    // camera (MeshPickingCamera) and the sprite bodies (Pickable) participate, so the
    // terrain and effect meshes are never picked.
    app.add_plugins(bevy::picking::mesh_picking::MeshPickingPlugin);
    app.insert_resource(bevy::picking::mesh_picking::MeshPickingSettings {
        require_markers: true,
        ..default()
    });

    app.add_plugins(bevy_framepace::FramepacePlugin);

    #[cfg(feature = "dev")]
    {
        use bevy::dev_tools::diagnostics_overlay::{DiagnosticsOverlay, DiagnosticsOverlayPlugin};
        app.add_plugins((
            bevy::diagnostic::FrameTimeDiagnosticsPlugin::default(),
            DiagnosticsOverlayPlugin,
            bevy_brp_extras::BrpExtrasPlugin::default(),
            lifthrasir_client_ui::worldspace::debug_gizmos::MapDebugGizmosPlugin,
        ));
        app.add_systems(Startup, |mut commands: Commands| {
            commands.spawn(DiagnosticsOverlay::fps());
        });
    }

    app.add_plugins(net_contract::NetContractPlugin);
    app.add_plugins((
        lifthrasir_assets::ContentAssetsPlugin,
        lifthrasir_assets::catalogs::ContentCatalogPlugin,
    ));
    app.add_plugins(lifthrasir_runtime::ContentRuntimePlugins);
    app.add_plugins(lifthrasir_client::ClientPlugins);

    #[cfg(feature = "net-aesir")]
    app.add_plugins(net_aesir::AesirNetPlugin);

    app.insert_resource(lifthrasir_ui::theme::feathers_theme::norse_theme());
    app.add_plugins(lifthrasir_ui::UiPrimitivesPlugin);
    app.add_plugins(lifthrasir_client_ui::ClientUiPlugin);

    app.run();
}
