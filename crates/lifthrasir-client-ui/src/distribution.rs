//! Online startup uses the built-in font, even while the game source is pending.
use bevy::input_focus::AutoFocus;
use bevy::prelude::*;
use bevy::ui_widgets::Activate;
use bevy_feathers::controls::FeathersButton;
use lifthrasir_client::core::{RetryDistribution, StartupStatus};

pub(super) struct UpdaterPlugin;
impl Plugin for UpdaterPlugin {
    fn build(&self, app: &mut App) {
        app.add_message::<RetryDistribution>().add_systems(
            Update,
            refresh.run_if(resource_exists_and_changed::<StartupStatus>),
        );
    }
}

#[derive(Component, Clone, Default)]
struct Updater;

/// Refresh only when the host publishes new progress, never on a Local launch.
fn refresh(
    mut commands: Commands,
    status: Res<StartupStatus>,
    roots: Query<Entity, With<Updater>>,
) {
    for root in &roots {
        commands.entity(root).despawn();
    }
    let label = match &*status {
        StartupStatus::Ready => return,
        StartupStatus::Checking => "Checking for updates...".into(),
        StartupStatus::Blocked(reason) => format!("Cannot start\n{reason}"),
        StartupStatus::Downloading {
            path,
            done,
            total,
            bytes_per_sec,
        } => {
            let mut label =
                format!("Downloading {path}\n{done} / {total} bytes    {bytes_per_sec} B/s");
            if *bytes_per_sec > 0 && done < total {
                let seconds = (total - done).div_ceil(*bytes_per_sec);
                label.push_str(&format!("    ETA {seconds}s"));
            }
            label
        }
    };
    let root = commands
        .spawn_scene(bsn! {
            Updater
            Node {
                width: percent(100),
                height: percent(100),
                flex_direction: FlexDirection::Column,
                align_items: AlignItems::Center,
                justify_content: JustifyContent::Center,
                row_gap: px(20),
            }
            BackgroundColor({lifthrasir_ui::theme::EMERALD_INK})
            Children [
                Text("LIFTHRASIR")
                TextColor({lifthrasir_ui::theme::EMERALD})
                TextFont { font_size: {bevy::text::FontSize::Px(32.)} }
                --
                Text(label)
                Node { max_width: percent(90) }
            ]
        })
        .id();
    if matches!(*status, StartupStatus::Blocked(_)) {
        commands
            .spawn_scene(bsn! {
                @FeathersButton { @caption: bsn! { Text("Retry") } }
                AutoFocus
                on(retry)
            })
            .insert(ChildOf(root));
    }
}

/// The button routes both keyboard and pointer activation through this observer.
fn retry(_: On<Activate>, mut retries: MessageWriter<RetryDistribution>) {
    retries.write(RetryDistribution);
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::camera::NormalizedRenderTarget;
    use bevy::input::{
        ButtonState,
        keyboard::{Key, KeyboardInput},
    };
    use bevy::input_focus::{InputDispatchPlugin, InputFocus, InputFocusPlugin};
    use bevy::picking::{
        backend::HitData,
        pointer::{Location, PointerId},
    };
    use bevy::window::{PrimaryWindow, WindowRef};

    #[test]
    fn updater_needs_no_content() {
        let mut app = App::new();
        app.add_plugins((
            MinimalPlugins,
            AssetPlugin::default(),
            bevy::scene::ScenePlugin,
            bevy::text::TextPlugin,
            bevy::input::InputPlugin,
            InputFocusPlugin,
            InputDispatchPlugin,
            bevy::ui_widgets::ButtonPlugin,
            UpdaterPlugin,
        ));
        let window = app
            .world_mut()
            .spawn((Window::default(), PrimaryWindow))
            .id();
        let mut roots = app.world_mut().query_filtered::<Entity, With<Updater>>();
        let mut text = app.world_mut().query::<&Text>();
        app.update();
        assert_eq!(roots.iter(app.world()).count(), 0);
        app.insert_resource(StartupStatus::Checking).update();
        assert!(text.iter(app.world()).any(|t| t.contains("Checking")));
        for (total, speed, eta) in [(0, 0, false), (10, 0, false), (10, 3, true)] {
            app.insert_resource(StartupStatus::Downloading {
                path: "ui/login".into(),
                done: 0,
                total,
                bytes_per_sec: speed,
            })
            .update();
            let progress = text
                .iter(app.world())
                .find(|t| t.contains("ui/login"))
                .unwrap();
            assert_eq!(progress.contains("ETA"), eta);
            if eta {
                assert!(progress.contains("ETA 4s"));
            }
        }
        for keyboard in [true, false] {
            app.insert_resource(StartupStatus::Blocked("ui/login: offline".into()))
                .update();
            app.update();
            assert_eq!(roots.iter(app.world()).count(), 1);
            assert!(
                text.iter(app.world())
                    .any(|t| t.contains("ui/login: offline"))
            );
            let world = app.world_mut();
            let entity = world.resource::<InputFocus>().get().unwrap();
            if keyboard {
                world.write_message(KeyboardInput {
                    key_code: KeyCode::Enter,
                    logical_key: Key::Enter,
                    state: ButtonState::Pressed,
                    text: None,
                    repeat: false,
                    window,
                });
                app.update();
            } else {
                world.entity_mut(entity).insert(bevy::ui::Pressed);
                world.trigger(PointerClick {
                    entity,
                    pointer: Pointer::new(
                        PointerId::Mouse,
                        Location {
                            target: NormalizedRenderTarget::Window(
                                WindowRef::Primary.normalize(Some(window)).unwrap(),
                            ),
                            position: Vec2::ZERO,
                        },
                    ),
                    button: PointerButton::Primary,
                    hit: HitData::new(entity, 0.0, None, None),
                    duration: std::time::Duration::ZERO,
                    count: 1,
                });
                world.flush();
            }
            assert_eq!(
                app.world_mut()
                    .resource_mut::<Messages<RetryDistribution>>()
                    .drain()
                    .count(),
                1
            );
        }
        app.insert_resource(StartupStatus::Ready).update();
        assert_eq!(roots.iter(app.world()).count(), 0);
    }
}
