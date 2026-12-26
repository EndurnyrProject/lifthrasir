use bevy::prelude::*;
use bevy_auto_plugin::prelude::auto_add_system;
use bevy_quinnet::client::{QuinnetClient, client_connected};
use net_contract::commands::HideCostumesRequested;

use crate::channels::GAMEPLAY;
use crate::envelope::Body;
use crate::proto::aesir::net::{PlayerSetting, PlayerSettingRequest};
use crate::zone::{QuicZoneState, ZonePhase};

fn hide_costumes_body(c: &HideCostumesRequested) -> Body {
    Body::PlayerSettingRequest(PlayerSettingRequest {
        setting: PlayerSetting::HideCostumes as i32,
        enabled: c.hidden,
    })
}

#[auto_add_system(
    plugin = crate::AesirNetPlugin,
    schedule = Update,
    config(run_if = client_connected)
)]
pub fn send_hide_costumes(
    mut events: MessageReader<HideCostumesRequested>,
    mut client: ResMut<QuinnetClient>,
    mut zone: ResMut<QuicZoneState>,
) {
    if zone.phase != ZonePhase::Playing {
        events.clear();
        return;
    }
    for ev in events.read() {
        if let Err(e) = zone.send(&mut client, GAMEPLAY, hide_costumes_body(ev)) {
            error!("failed to send PlayerSettingRequest: {e}");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hide_costumes_body_names_the_setting_and_keeps_the_choice() {
        for hidden in [true, false] {
            assert_eq!(
                hide_costumes_body(&HideCostumesRequested { hidden }),
                Body::PlayerSettingRequest(PlayerSettingRequest {
                    setting: 1,
                    enabled: hidden,
                })
            );
        }
    }
}
