use crate::proto::aesir::net;
use net_contract::events::MonsterSensed;

pub fn monster_sensed(r: net::EstimationResult) -> MonsterSensed {
    MonsterSensed {
        gid: r.target_id,
        class_id: r.class_id,
        level: r.level,
        hp: r.hp,
        def: r.def,
        mdef: r.mdef,
        size: r.size,
        race: r.race,
        element: r.element,
        damage_taken: [
            r.water_modifier,
            r.earth_modifier,
            r.fire_modifier,
            r.wind_modifier,
            r.poison_modifier,
            r.holy_modifier,
            r.shadow_modifier,
            r.ghost_modifier,
            r.undead_modifier,
        ],
    }
}
