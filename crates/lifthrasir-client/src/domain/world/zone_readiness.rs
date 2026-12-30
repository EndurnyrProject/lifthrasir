use bevy::prelude::*;
use bevy_auto_plugin::prelude::auto_add_system;
use net_contract::commands::{LocalMapLoaded, LocalPlayerReady};

use crate::domain::entities::markers::LocalPlayer;
use crate::domain::system_sets::ZoneMoveSystems;
use crate::domain::world::map::MapData;
use crate::presentation::world::SelectedMapScene;

/// Signal the adapter that the local map asset finished loading.
///
/// The adapter latches this and drives its own map-load handshake; the domain no
/// longer touches the zone phase machine. Runs after the frame's zone moves, so a map
/// one of them replaced is never reported.
#[auto_add_system(
    plugin = crate::domain::world::plugin::ZoneDomainAutoPlugin,
    schedule = Last,
    config(in_set = ZoneMoveSystems::MapReport)
)]
pub fn notify_map_loaded(
    map_added: Query<(), Added<MapData>>,
    selected: Option<Res<SelectedMapScene>>,
    mut w: MessageWriter<LocalMapLoaded>,
) {
    if selected.is_some_and(|selected| map_added.contains(selected.0)) {
        w.write(LocalMapLoaded);
    }
}

/// Signal the adapter that the local-player entity exists.
///
/// Fires once on spawn via `Added<LocalPlayer>`; the adapter latches it, so its
/// order relative to the map-load signal does not matter.
#[auto_add_system(
    plugin = crate::domain::world::plugin::ZoneDomainAutoPlugin,
    schedule = Update
)]
pub fn notify_player_ready(
    player_added: Query<(), Added<LocalPlayer>>,
    mut w: MessageWriter<LocalPlayerReady>,
) {
    if !player_added.is_empty() {
        w.write(LocalPlayerReady);
    }
}
