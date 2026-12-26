use bevy::prelude::*;
use bevy_auto_plugin::prelude::*;
use net_contract::events::CostumesHiddenChanged;

/// Whether the player hides its worn costumes from everyone, as the server last
/// confirmed. The server sends it on every login.
#[derive(Resource, Debug, Default, PartialEq, Eq)]
#[auto_init_resource(plugin = crate::domain::world::plugin::ZoneDomainAutoPlugin)]
pub struct CostumesHidden(pub bool);

#[auto_add_system(
    plugin = crate::domain::world::plugin::ZoneDomainAutoPlugin,
    schedule = Update
)]
pub fn track_hidden_costumes(
    mut changes: MessageReader<CostumesHiddenChanged>,
    mut hidden: ResMut<CostumesHidden>,
) {
    for change in changes.read() {
        hidden.0 = change.hidden;
    }
}
