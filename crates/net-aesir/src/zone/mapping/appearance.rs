use bevy::prelude::warn;
use net_contract::events::{CostumesHiddenChanged, UnitHatEffectsChanged};

use crate::proto::aesir::net;

pub fn unit_hat_effects(m: net::UnitHatEffects) -> UnitHatEffectsChanged {
    UnitHatEffectsChanged {
        gid: m.gid,
        enabled: m.enabled,
        effect_ids: m.effect_ids,
    }
}

pub fn player_setting(m: net::PlayerSettingState) -> Option<CostumesHiddenChanged> {
    match net::PlayerSetting::try_from(m.setting) {
        Ok(net::PlayerSetting::HideCostumes) => Some(CostumesHiddenChanged { hidden: m.enabled }),
        _ => {
            warn!("unknown player setting {}; skipping", m.setting);
            None
        }
    }
}
