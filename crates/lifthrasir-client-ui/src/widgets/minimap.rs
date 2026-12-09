//! Minimap widget: top-right HUD showing the current map's minimap BMP, the local
//! player as a rotating direction arrow, and a live `<mapname> <x>, <y>` readout.

use bevy::asset::LoadState;
use bevy::prelude::*;
use lifthrasir_assets::catalogs::MapAliases;
use lifthrasir_assets::paths::{minimap_path, quest_mark_icon_path};
use lifthrasir_client::core::state::GameState;
use lifthrasir_client::domain::entities::markers::LocalPlayer;
use lifthrasir_client::domain::quest::QuestMarks;
use lifthrasir_client::domain::world::map::MapData;
use lifthrasir_client::domain::world::viewpoint::ViewpointMarker;
use lifthrasir_runtime::actors::sprites::legacy::CharacterDirection;
use lifthrasir_runtime::rendering::coordinates::{Direction, world_position_to_spawn_coords};

use crate::widgets::hud_layout::{HudWidget, make_movable};

/// Marks the minimap root.
#[derive(Component)]
pub struct MinimapRoot;

/// Marks the fixed-size viewport that clips the minimap image and marker.
#[derive(Component)]
pub struct MinimapFrame;

/// Marks the `ImageNode` displaying the current map's minimap BMP.
#[derive(Component)]
pub struct MinimapImage;

/// Marks the rotating arrow representing the local player's position and facing.
#[derive(Component)]
pub struct MinimapMarker;

/// Marks the `<mapname> <x>, <y>` coordinate readout text.
#[derive(Component)]
pub struct MinimapCoordText;

/// Systems that synchronize the current map into [`MinimapState`].
#[derive(SystemSet, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct MinimapStateSync;

/// Marks a dot mirroring a live `ViewpointMarker` slot by `id`.
#[derive(Component)]
struct ViewpointDot(u32);

#[derive(Component)]
struct QuestMarkIcon {
    npc_id: u32,
    icon: u32,
    color: u32,
}

fn sync_quest_mark_icons(
    marks: Res<QuestMarks>,
    mut icons: Query<(Entity, &mut QuestMarkIcon, &mut Node, &mut ImageNode)>,
    frame: Query<Entity, With<MinimapFrame>>,
    state: Res<MinimapState>,
    assets: Res<AssetServer>,
    mut commands: Commands,
) {
    let Ok(frame) = frame.single() else { return };
    if state.width == 0 || state.height == 0 {
        return;
    }

    for (entity, icon, _, _) in &icons {
        if !marks.get(icon.npc_id).is_some_and(|mark| {
            (1..=3).contains(&mark.color) && quest_mark_icon_path(mark.icon, mark.color).is_some()
        }) {
            commands.entity(entity).despawn();
        }
    }

    for (npc_id, mark) in marks.iter() {
        if !(1..=3).contains(&mark.color) {
            continue;
        }
        let Some(path) = quest_mark_icon_path(mark.icon, mark.color) else {
            continue;
        };
        let (left, top) = grid_to_frame_px(
            mark.x,
            mark.y,
            state.width,
            state.height,
            FRAME_SIZE,
            FRAME_SIZE,
        );
        let (left, top) = (Val::Px(left - 7.0), Val::Px(top - 7.0));
        match icons
            .iter_mut()
            .find(|(_, icon, _, _)| icon.npc_id == npc_id)
        {
            Some((_, mut icon, mut node, mut image)) => {
                node.left = left;
                node.top = top;
                if (icon.icon, icon.color) != (mark.icon, mark.color) {
                    image.image = assets.load(path);
                    icon.icon = mark.icon;
                    icon.color = mark.color;
                }
            }
            None => {
                commands.spawn((
                    QuestMarkIcon {
                        npc_id,
                        icon: mark.icon,
                        color: mark.color,
                    },
                    ImageNode::new(assets.load(path)),
                    Node {
                        position_type: PositionType::Absolute,
                        left,
                        top,
                        width: Val::Px(14.0),
                        height: Val::Px(14.0),
                        ..default()
                    },
                    Pickable::IGNORE,
                    ChildOf(frame),
                ));
            }
        }
    }
}

/// Caches the current map's minimap dimensions and loaded image handle so the
/// marker/coord systems can detect a map switch by name rather than relying on
/// the transient map entity.
#[derive(Resource, Default)]
pub struct MinimapState {
    pub name: String,
    pub width: u32,
    pub height: u32,
    pub handle: Option<Handle<Image>>,
}

/// Maps grid coordinates `(gx, gy)` on a `w`x`h` map to a pixel position
/// `(left, top)` inside a `frame_w`x`frame_h` frame, proportionally, flipping
/// Y since the GAT origin is bottom-left but the UI origin is top-left.
pub fn grid_to_frame_px(
    gx: u16,
    gy: u16,
    w: u32,
    h: u32,
    frame_w: f32,
    frame_h: f32,
) -> (f32, f32) {
    if w == 0 || h == 0 {
        return (0.0, 0.0);
    }

    let frac_x = (gx as f32 / w as f32).clamp(0.0, 1.0);
    let frac_y = (1.0 - gy as f32 / h as f32).clamp(0.0, 1.0);

    (frac_x * frame_w, frac_y * frame_h)
}

/// Maps a facing direction to clockwise degrees for the marker's rotation, with
/// North (up) as the arrow's default orientation.
pub fn direction_to_degrees(facing: Direction) -> f32 {
    ((facing as i32 - 4).rem_euclid(8)) as f32 * 45.0
}

/// Side length in px of the fixed square minimap viewport.
const FRAME_SIZE: f32 = 180.0;

/// Half the marker's side length in px, used to center it on its grid point.
const MARKER_HALF: f32 = 6.0;

/// Half a viewpoint dot's side length in px, used to center it on its grid point.
const DOT_HALF: f32 = 3.0;

/// Builds the minimap under `parent`: a fixed-size map image anchored top-right
/// with the player marker over it and a coordinate readout below. The image stays
/// empty and the marker hidden until the loading/tracking systems run. The root is
/// pickable so the player can drag it.
pub fn spawn_minimap(commands: &mut Commands, parent: Entity, asset_server: &AssetServer) {
    let font_body = asset_server.load(lifthrasir_ui::theme::FONT_BODY);

    let root = commands
        .spawn((
            MinimapRoot,
            Node {
                position_type: PositionType::Absolute,
                top: Val::Px(16.0),
                right: Val::Px(16.0),
                flex_direction: FlexDirection::Column,
                align_items: AlignItems::Center,
                ..default()
            },
            ChildOf(parent),
        ))
        .id();
    make_movable(commands, root, HudWidget::Minimap);

    let frame = commands
        .spawn((
            MinimapFrame,
            Node {
                width: Val::Px(FRAME_SIZE),
                height: Val::Px(FRAME_SIZE),
                position_type: PositionType::Relative,
                overflow: Overflow::clip(),
                ..default()
            },
            Pickable::IGNORE,
            ChildOf(root),
        ))
        .id();

    commands.spawn((
        MinimapImage,
        ImageNode::default(),
        Node {
            position_type: PositionType::Absolute,
            width: Val::Percent(100.0),
            height: Val::Percent(100.0),
            ..default()
        },
        Pickable::IGNORE,
        ChildOf(frame),
    ));

    commands.spawn((
        MinimapMarker,
        ImageNode {
            image: asset_server.load(format!("{}arrow.svg", lifthrasir_ui::theme::ICON_DIR)),
            color: lifthrasir_ui::theme::EMERALD_BRI,
            ..default()
        },
        Node {
            position_type: PositionType::Absolute,
            width: Val::Px(12.0),
            height: Val::Px(12.0),
            ..default()
        },
        Visibility::Hidden,
        ZIndex(1),
        Pickable::IGNORE,
        ChildOf(frame),
    ));

    commands.spawn((
        MinimapCoordText,
        Text::new(""),
        TextFont {
            font: font_body.into(),
            font_size: 11.5.into(),
            ..default()
        },
        TextColor(lifthrasir_ui::theme::TEXT_DIM),
        TextShadow {
            offset: Vec2::splat(1.0),
            color: Color::srgba(0.0, 0.0, 0.0, 0.75),
        },
        Pickable::IGNORE,
        ChildOf(root),
    ));
}

pub struct MinimapPlugin;

impl Plugin for MinimapPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<MinimapState>();
        app.add_systems(
            Update,
            (
                sync_minimap_image.in_set(MinimapStateSync),
                update_minimap_marker,
                update_minimap_coords,
                sync_viewpoint_dots,
                sync_quest_mark_icons,
            )
                .run_if(in_state(GameState::InGame)),
        );
    }
}

/// Detects a map switch by name, loads the new map's minimap BMP into
/// `MinimapState`, and applies the cached handle to `MinimapImage` whenever the
/// node shows anything else, so a HUD rebuilt on the same map gets it back. Each
/// run also polls the current handle's load state: on failure the image and
/// marker are hidden (coords-only fallback), on success the image becomes visible
/// again.
fn sync_minimap_image(
    map_query: Query<&MapData>,
    aliases: Option<Res<MapAliases>>,
    asset_server: Res<AssetServer>,
    mut minimap_state: ResMut<MinimapState>,
    mut image_query: Query<(&mut ImageNode, &mut Visibility), With<MinimapImage>>,
    mut marker_query: Query<&mut Visibility, (With<MinimapMarker>, Without<MinimapImage>)>,
) {
    let Ok(map) = map_query.single() else {
        return;
    };
    let Ok((mut image_node, mut image_visibility)) = image_query.single_mut() else {
        return;
    };

    if map.name != minimap_state.name {
        minimap_state.name = map.name.clone();
        minimap_state.width = map.width;
        minimap_state.height = map.height;
        let minimap = aliases
            .as_ref()
            .map_or(map.name.as_str(), |a| a.minimap(&map.name));
        minimap_state.handle = Some(asset_server.load(minimap_path(minimap)));
    }

    let Some(handle) = minimap_state.handle.clone() else {
        return;
    };
    if image_node.image != handle {
        image_node.image = handle.clone();
    }

    match asset_server.load_state(&handle) {
        LoadState::Failed(_) => {
            *image_visibility = Visibility::Hidden;
            if let Ok(mut marker_visibility) = marker_query.single_mut() {
                *marker_visibility = Visibility::Hidden;
            }
        }
        LoadState::Loaded => {
            *image_visibility = Visibility::Inherited;
        }
        LoadState::Loading | LoadState::NotLoaded => {}
    }
}

/// Marker's mutable node, transform, and visibility, disjoint from `MinimapImage`.
type MarkerQuery<'w, 's> = Query<
    'w,
    's,
    (
        &'static mut Node,
        &'static mut UiTransform,
        &'static mut Visibility,
    ),
    (With<MinimapMarker>, Without<MinimapImage>),
>;

/// Positions and rotates `MinimapMarker` over the local player's grid position each
/// frame. Stays hidden when there is no local player, no map has been synced yet,
/// or the current map has no minimap BMP (mirrored from `MinimapImage`'s
/// visibility, which `sync_minimap_image` hides on load failure).
fn update_minimap_marker(
    player_query: Query<(&Transform, &CharacterDirection), With<LocalPlayer>>,
    minimap_state: Res<MinimapState>,
    image_visibility_query: Query<&Visibility, (With<MinimapImage>, Without<MinimapMarker>)>,
    mut marker_query: MarkerQuery,
) {
    let Ok((transform, direction)) = player_query.single() else {
        return;
    };
    if minimap_state.width == 0 || minimap_state.height == 0 {
        return;
    }
    let Ok(image_visibility) = image_visibility_query.single() else {
        return;
    };
    if *image_visibility == Visibility::Hidden {
        return;
    }
    let Ok((mut node, mut ui_transform, mut marker_visibility)) = marker_query.single_mut() else {
        return;
    };

    let (gx, gy) = world_position_to_spawn_coords(transform.translation);
    let (left, top) = grid_to_frame_px(
        gx,
        gy,
        minimap_state.width,
        minimap_state.height,
        FRAME_SIZE,
        FRAME_SIZE,
    );

    node.left = Val::Px(left - MARKER_HALF);
    node.top = Val::Px(top - MARKER_HALF);
    ui_transform.rotation = Rot2::degrees(direction_to_degrees(direction.facing));
    *marker_visibility = Visibility::Inherited;
}

/// Reconciles one [`ViewpointDot`] per live [`ViewpointMarker`] under the frame:
/// despawns dots whose marker is gone, spawns dots for new markers, and keeps
/// every dot's position and color in sync with its marker.
fn sync_viewpoint_dots(
    markers: Query<&ViewpointMarker>,
    mut dots: Query<(Entity, &ViewpointDot, &mut Node, &mut BackgroundColor)>,
    frame: Query<Entity, With<MinimapFrame>>,
    state: Res<MinimapState>,
    mut commands: Commands,
) {
    let Ok(frame) = frame.single() else {
        return;
    };
    if state.width == 0 || state.height == 0 {
        return;
    }

    for (entity, dot, _, _) in &dots {
        let marker_exists = markers.iter().any(|marker| marker.id == dot.0);
        if !marker_exists {
            commands.entity(entity).despawn();
        }
    }

    for marker in &markers {
        let (left, top) = grid_to_frame_px(
            marker.x,
            marker.y,
            state.width,
            state.height,
            FRAME_SIZE,
            FRAME_SIZE,
        );
        let (left, top) = (Val::Px(left - DOT_HALF), Val::Px(top - DOT_HALF));
        match dots.iter_mut().find(|(_, dot, _, _)| dot.0 == marker.id) {
            Some((_, _, mut node, mut background)) => {
                node.left = left;
                node.top = top;
                background.0 = marker.color;
            }
            None => {
                commands.spawn((
                    ViewpointDot(marker.id),
                    Node {
                        position_type: PositionType::Absolute,
                        left,
                        top,
                        width: Val::Px(6.0),
                        height: Val::Px(6.0),
                        ..default()
                    },
                    BackgroundColor(marker.color),
                    Pickable::IGNORE,
                    ChildOf(frame),
                ));
            }
        }
    }
}

/// Writes the `<mapname> <x>, <y>` readout each frame, only touching the `Text`
/// when the value actually changes.
fn update_minimap_coords(
    player_query: Query<&Transform, With<LocalPlayer>>,
    minimap_state: Res<MinimapState>,
    mut coord_query: Query<&mut Text, With<MinimapCoordText>>,
) {
    let Ok(transform) = player_query.single() else {
        return;
    };
    if minimap_state.name.is_empty() {
        return;
    }
    let Ok(mut text) = coord_query.single_mut() else {
        return;
    };

    let (gx, gy) = world_position_to_spawn_coords(transform.translation);
    let value = format!("{} {}, {}", minimap_state.name, gx, gy);
    set_text(&mut text, value);
}

fn set_text(text: &mut Text, value: String) {
    if text.0 != value {
        *text = Text::new(value);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FRAME: f32 = 180.0;

    #[test]
    fn grid_to_frame_px_top_left_corner() {
        assert_eq!(grid_to_frame_px(0, 100, 100, 100, FRAME, FRAME), (0.0, 0.0));
    }

    #[test]
    fn grid_to_frame_px_bottom_left_corner() {
        assert_eq!(grid_to_frame_px(0, 0, 100, 100, FRAME, FRAME), (0.0, FRAME));
    }

    #[test]
    fn grid_to_frame_px_top_right_corner() {
        assert_eq!(
            grid_to_frame_px(100, 100, 100, 100, FRAME, FRAME),
            (FRAME, 0.0)
        );
    }

    #[test]
    fn grid_to_frame_px_bottom_right_corner() {
        assert_eq!(
            grid_to_frame_px(100, 0, 100, 100, FRAME, FRAME),
            (FRAME, FRAME)
        );
    }

    #[test]
    fn grid_to_frame_px_center() {
        assert_eq!(
            grid_to_frame_px(50, 50, 100, 100, FRAME, FRAME),
            (FRAME / 2.0, FRAME / 2.0)
        );
    }

    #[test]
    fn grid_to_frame_px_clamps_out_of_range_coords() {
        let (left, top) = grid_to_frame_px(500, 500, 100, 100, FRAME, FRAME);
        assert_eq!((left, top), (FRAME, 0.0));
    }

    #[test]
    fn grid_to_frame_px_zero_dimensions_returns_sane_default() {
        assert_eq!(grid_to_frame_px(10, 10, 0, 100, FRAME, FRAME), (0.0, 0.0));
        assert_eq!(grid_to_frame_px(10, 10, 100, 0, FRAME, FRAME), (0.0, 0.0));
    }

    #[test]
    fn direction_to_degrees_maps_all_eight_directions() {
        assert_eq!(direction_to_degrees(Direction::North), 0.0);
        assert_eq!(direction_to_degrees(Direction::NorthEast), 45.0);
        assert_eq!(direction_to_degrees(Direction::East), 90.0);
        assert_eq!(direction_to_degrees(Direction::SouthEast), 135.0);
        assert_eq!(direction_to_degrees(Direction::South), 180.0);
        assert_eq!(direction_to_degrees(Direction::SouthWest), 225.0);
        assert_eq!(direction_to_degrees(Direction::West), 270.0);
        assert_eq!(direction_to_degrees(Direction::NorthWest), 315.0);
    }

    fn dot_app() -> App {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins);
        app.add_systems(Update, sync_viewpoint_dots);
        app
    }

    fn dot_count(app: &mut App) -> usize {
        app.world_mut()
            .query_filtered::<Entity, With<ViewpointDot>>()
            .iter(app.world())
            .count()
    }

    #[test]
    fn viewpoint_marker_spawns_one_centered_colored_dot_under_the_frame() {
        let mut app = dot_app();
        let color = Color::srgb_u8(255, 128, 0);
        let frame = app.world_mut().spawn(MinimapFrame).id();
        app.world_mut().spawn(ViewpointMarker {
            id: 1,
            x: 50,
            y: 50,
            color,
        });
        app.insert_resource(MinimapState {
            name: "prontera".to_string(),
            width: 100,
            height: 100,
            handle: None,
        });
        app.update();

        let (left, top) = grid_to_frame_px(50, 50, 100, 100, FRAME_SIZE, FRAME_SIZE);
        let (entity, dot, node, background) = app
            .world_mut()
            .query::<(Entity, &ViewpointDot, &Node, &BackgroundColor)>()
            .single(app.world())
            .unwrap();
        assert_eq!(dot.0, 1);
        assert_eq!(node.left, Val::Px(left - DOT_HALF));
        assert_eq!(node.top, Val::Px(top - DOT_HALF));
        assert_eq!(background.0, color);
        let children = app.world().get::<Children>(frame).unwrap();
        assert!(children.contains(&entity));
    }

    fn quest_app() -> App {
        use bevy::asset::{AssetApp, AssetPlugin};
        use lifthrasir_assets::source::{CompositeAssetSource, register_ro_asset_source};
        use std::sync::{Arc, RwLock};

        let mut app = App::new();
        register_ro_asset_source(&mut app, Arc::new(RwLock::new(CompositeAssetSource::new())));
        app.add_plugins((MinimalPlugins, AssetPlugin::default()))
            .init_asset::<Image>()
            .init_asset::<Font>()
            .init_resource::<lifthrasir_client::domain::quest::QuestMarks>()
            .insert_resource(MinimapState {
                width: 100,
                height: 100,
                ..default()
            })
            .add_systems(Update, sync_quest_mark_icons);
        app
    }

    #[test]
    fn colored_mark_spawns_one_icon_under_the_frame() {
        use net_contract::events::QuestMarkChanged;
        let mut app = quest_app();
        let frame = app.world_mut().spawn(MinimapFrame).id();
        app.world_mut()
            .resource_mut::<lifthrasir_client::domain::quest::QuestMarks>()
            .apply(&QuestMarkChanged::Show {
                npc_id: 7,
                x: 25,
                y: 75,
                icon: 1,
                color: 1,
            });
        app.update();
        let (entity, node) = app
            .world_mut()
            .query_filtered::<(Entity, &Node), With<QuestMarkIcon>>()
            .single(app.world())
            .unwrap();
        assert_eq!((node.left, node.top), (Val::Px(38.0), Val::Px(38.0)));
        assert_eq!((node.width, node.height), (Val::Px(14.0), Val::Px(14.0)));
        assert!(
            app.world()
                .get::<Children>(frame)
                .unwrap()
                .contains(&entity)
        );
    }

    fn show_mark(app: &mut App, icon: u32, color: u32) {
        app.world_mut().resource_mut::<QuestMarks>().apply(
            &net_contract::events::QuestMarkChanged::Show {
                npc_id: 7,
                x: 25,
                y: 75,
                icon,
                color,
            },
        );
    }

    fn quest_icon_count(app: &mut App) -> usize {
        app.world_mut()
            .query_filtered::<Entity, With<QuestMarkIcon>>()
            .iter(app.world())
            .count()
    }

    #[test]
    fn color_zero_mark_has_no_minimap_icon() {
        let mut app = quest_app();
        app.world_mut().spawn(MinimapFrame);
        show_mark(&mut app, 1, 0);
        app.update();
        assert_eq!(quest_icon_count(&mut app), 0);
    }

    #[test]
    fn unknown_icon_gets_no_minimap_icon() {
        let mut app = quest_app();
        app.world_mut().spawn(MinimapFrame);
        show_mark(&mut app, 11, 1);
        app.update();
        assert_eq!(quest_icon_count(&mut app), 0);
    }

    #[test]
    fn cleared_mark_removes_its_icon() {
        let mut app = quest_app();
        app.world_mut().spawn(MinimapFrame);
        show_mark(&mut app, 1, 1);
        app.update();
        assert_eq!(quest_icon_count(&mut app), 1);
        app.world_mut()
            .resource_mut::<QuestMarks>()
            .apply(&net_contract::events::QuestMarkChanged::Clear { npc_id: 7 });
        app.update();
        assert_eq!(quest_icon_count(&mut app), 0);
    }

    #[test]
    fn changed_icon_replaces_the_image() {
        let mut app = quest_app();
        app.world_mut().spawn(MinimapFrame);
        show_mark(&mut app, 1, 1);
        app.update();
        let (entity, image) = app
            .world_mut()
            .query_filtered::<(Entity, &ImageNode), With<QuestMarkIcon>>()
            .single(app.world())
            .unwrap();
        assert!(
            image
                .image
                .path()
                .unwrap()
                .path()
                .ends_with("quest_1_1.bmp")
        );
        show_mark(&mut app, 2, 3);
        app.update();
        let (new_entity, image) = app
            .world_mut()
            .query_filtered::<(Entity, &ImageNode), With<QuestMarkIcon>>()
            .single(app.world())
            .unwrap();
        assert_eq!(new_entity, entity);
        assert!(
            image
                .image
                .path()
                .unwrap()
                .path()
                .ends_with("quest_2_3.bmp")
        );
    }

    #[test]
    fn arrow_sits_above_dots_and_quest_icons() {
        use bevy::ecs::system::RunSystemOnce;
        let mut app = quest_app();
        let root = app.world_mut().spawn(Node::default()).id();
        app.world_mut()
            .run_system_once(move |mut commands: Commands, assets: Res<AssetServer>| {
                spawn_minimap(&mut commands, root, &assets);
            })
            .unwrap();
        app.add_systems(Update, sync_viewpoint_dots);
        app.world_mut().spawn(ViewpointMarker {
            id: 1,
            x: 1,
            y: 1,
            color: Color::WHITE,
        });
        show_mark(&mut app, 1, 1);
        app.update();
        let arrow = app
            .world_mut()
            .query_filtered::<&ZIndex, With<MinimapMarker>>()
            .single(app.world())
            .unwrap();
        assert_eq!(arrow.0, 1);
        let dot = app
            .world_mut()
            .query_filtered::<Option<&ZIndex>, With<ViewpointDot>>()
            .single(app.world())
            .unwrap();
        assert!(dot.is_none_or(|z| z.0 == 0));
        let icon = app
            .world_mut()
            .query_filtered::<Option<&ZIndex>, With<QuestMarkIcon>>()
            .single(app.world())
            .unwrap();
        assert!(icon.is_none_or(|z| z.0 == 0));
    }

    #[test]
    fn quest_icons_wait_for_map_dimensions() {
        let mut app = quest_app();
        app.world_mut().spawn(MinimapFrame);
        app.world_mut().resource_mut::<MinimapState>().width = 0;
        show_mark(&mut app, 1, 1);
        app.update();
        assert_eq!(quest_icon_count(&mut app), 0);
        app.world_mut().resource_mut::<MinimapState>().width = 100;
        app.update();
        assert_eq!(quest_icon_count(&mut app), 1);
        app.world_mut().resource_mut::<MinimapState>().height = 0;
        app.world_mut()
            .resource_mut::<QuestMarks>()
            .apply(&net_contract::events::QuestMarkChanged::Clear { npc_id: 7 });
        app.update();
        assert_eq!(quest_icon_count(&mut app), 1);
    }

    #[test]
    fn viewpoint_dot_is_not_behind_map_image() {
        let mut app = dot_app();
        app.world_mut().spawn(MinimapFrame);
        app.world_mut().spawn(ViewpointMarker {
            id: 1,
            x: 10,
            y: 20,
            color: Color::WHITE,
        });
        app.insert_resource(MinimapState {
            width: 100,
            height: 100,
            ..default()
        });
        app.update();
        let z = app
            .world_mut()
            .query_filtered::<Option<&ZIndex>, With<ViewpointDot>>()
            .single(app.world())
            .unwrap();
        assert!(z.is_none_or(|z| z.0 == 0));
    }

    #[test]
    fn rebuilt_minimap_image_on_the_same_map_gets_the_cached_texture() {
        use bevy::asset::{AssetApp, AssetPlugin};
        use lifthrasir_assets::source::{CompositeAssetSource, register_ro_asset_source};
        use std::sync::{Arc, RwLock};

        let mut app = App::new();
        register_ro_asset_source(&mut app, Arc::new(RwLock::new(CompositeAssetSource::new())));
        app.add_plugins((MinimalPlugins, AssetPlugin::default()))
            .init_asset::<Image>()
            .init_resource::<MinimapState>()
            .add_systems(Update, sync_minimap_image);
        app.world_mut().spawn(MapData {
            name: "prontera".to_string(),
            width: 100,
            height: 100,
        });
        let image = app
            .world_mut()
            .spawn((MinimapImage, ImageNode::default(), Visibility::default()))
            .id();
        app.update();
        let cached = app
            .world()
            .resource::<MinimapState>()
            .handle
            .clone()
            .unwrap();

        app.world_mut().despawn(image);
        app.world_mut()
            .spawn((MinimapImage, ImageNode::default(), Visibility::default()));
        app.update();

        let node = app
            .world_mut()
            .query_filtered::<&ImageNode, With<MinimapImage>>()
            .single(app.world())
            .unwrap();
        assert_eq!(node.image, cached);
    }

    #[test]
    fn an_aliased_map_shows_its_target_minimap() {
        use bevy::asset::{AssetApp, AssetPlugin};
        use lifthrasir_assets::source::{CompositeAssetSource, register_ro_asset_source};
        use std::sync::{Arc, RwLock};

        let mut app = App::new();
        register_ro_asset_source(&mut app, Arc::new(RwLock::new(CompositeAssetSource::new())));
        app.add_plugins((MinimalPlugins, AssetPlugin::default()))
            .init_asset::<Image>()
            .init_resource::<MinimapState>()
            .insert_resource(MapAliases(lifthrasir_data::MapAliasData {
                minimaps: [("new_1-1".to_string(), "new_zone01".to_string())].into(),
                ..default()
            }))
            .add_systems(Update, sync_minimap_image);
        app.world_mut().spawn(MapData {
            name: "new_1-1".to_string(),
            width: 100,
            height: 100,
        });
        app.world_mut()
            .spawn((MinimapImage, ImageNode::default(), Visibility::default()));
        app.update();

        let state = app.world().resource::<MinimapState>();
        assert_eq!(state.name, "new_1-1");
        let path = state.handle.as_ref().unwrap().path().unwrap().to_string();
        assert!(path.ends_with("map/new_zone01.bmp"), "{path}");
    }

    #[test]
    fn despawning_the_viewpoint_marker_despawns_its_dot() {
        let mut app = dot_app();
        app.world_mut().spawn(MinimapFrame);
        let marker = app
            .world_mut()
            .spawn(ViewpointMarker {
                id: 1,
                x: 10,
                y: 20,
                color: Color::srgb_u8(0, 0, 255),
            })
            .id();
        app.insert_resource(MinimapState {
            name: "prontera".to_string(),
            width: 100,
            height: 100,
            handle: None,
        });
        app.update();
        assert_eq!(dot_count(&mut app), 1);

        app.world_mut().despawn(marker);
        app.update();

        assert_eq!(dot_count(&mut app), 0);
    }
}
