use crate::proto::aesir::net;
use net_contract::events::{
    CastCancelled, DamageReceived, GroundSkillPlaced, KnockedBack, LearnSkillResultReceived,
    SkillCastFailed, SkillCastFailureReason, SkillCastStarted, SkillCooldownSet,
    SkillDamageReceived, SkillEffectShown, SkillLevelDisplay, SkillListReceived,
    SpecialEffectShown, ZoneSkillInfo,
};

pub fn damage_dealt(d: net::DamageDealt) -> DamageReceived {
    DamageReceived {
        src_id: d.src_id,
        target_id: d.target_id,
        server_tick: d.server_tick,
        src_speed: d.src_speed,
        dmg_speed: d.dmg_speed,
        damage: d.damage,
        div: d.div,
        type_: d.r#type,
        damage2: d.damage2,
    }
}

// NOTE: no client consumer yet; kept for future implementation.
pub fn knockback(k: net::Knockback) -> KnockedBack {
    KnockedBack {
        unit_id: k.unit_id,
        dst_x: k.dst_x,
        dst_y: k.dst_y,
    }
}

pub fn skill_casting(s: net::SkillCasting) -> SkillCastStarted {
    SkillCastStarted {
        src_id: s.src_id,
        target_id: s.target_id,
        x: s.x,
        y: s.y,
        skill_id: s.skill_id,
        property: s.property,
        cast_time: s.cast_time,
    }
}

fn skill_level_display(display: i32) -> SkillLevelDisplay {
    match net::SkillLevelDisplay::try_from(display).unwrap_or(net::SkillLevelDisplay::Level) {
        net::SkillLevelDisplay::Level => SkillLevelDisplay::Level,
        net::SkillLevelDisplay::Unleveled => SkillLevelDisplay::Unleveled,
        net::SkillLevelDisplay::NoAnimation => SkillLevelDisplay::NoAnimation,
    }
}

pub fn skill_damage(s: net::SkillDamage) -> SkillDamageReceived {
    SkillDamageReceived {
        skill_id: s.skill_id,
        level: s.level,
        src_id: s.src_id,
        target_id: s.target_id,
        server_tick: s.server_tick,
        damage: s.damage,
        div: s.div,
        type_: s.r#type,
        src_delay: s.src_delay,
        dst_delay: s.dst_delay,
        missed: s.missed,
        level_display: skill_level_display(s.level_display),
    }
}

pub fn skill_effect(s: net::SkillEffect) -> SkillEffectShown {
    SkillEffectShown {
        skill_id: s.skill_id,
        level: s.level,
        src_id: s.src_id,
        target_id: s.target_id,
        result: s.result,
        level_display: skill_level_display(s.level_display),
    }
}

// NOTE: no client consumer yet; kept for future implementation.
pub fn cast_cancel(c: net::CastCancel) -> CastCancelled {
    CastCancelled { gid: c.gid }
}

pub fn skill_cooldown(s: net::SkillCooldown) -> SkillCooldownSet {
    SkillCooldownSet {
        skill_id: s.skill_id,
        tick: s.tick,
    }
}

pub fn skill_cast_failed(f: net::SkillCastFailed) -> SkillCastFailed {
    let reason = match net::SkillCastFailureReason::try_from(f.reason)
        .unwrap_or(net::SkillCastFailureReason::Unspecified)
    {
        net::SkillCastFailureReason::Unspecified => SkillCastFailureReason::Unspecified,
        net::SkillCastFailureReason::MissingCatalyst => SkillCastFailureReason::MissingCatalyst,
        net::SkillCastFailureReason::InsufficientSp => SkillCastFailureReason::InsufficientSp,
        net::SkillCastFailureReason::InsufficientZeny => SkillCastFailureReason::InsufficientZeny,
        net::SkillCastFailureReason::NoAmmo => SkillCastFailureReason::NoAmmo,
        net::SkillCastFailureReason::NeedMoreBullet => SkillCastFailureReason::NeedMoreAmmo,
        net::SkillCastFailureReason::OnCooldown => SkillCastFailureReason::OnCooldown,
        net::SkillCastFailureReason::InvalidTarget => SkillCastFailureReason::InvalidTarget,
        net::SkillCastFailureReason::NotLearned => SkillCastFailureReason::NotLearned,
        net::SkillCastFailureReason::OutOfRange => SkillCastFailureReason::OutOfRange,
        net::SkillCastFailureReason::Busy => SkillCastFailureReason::Busy,
        net::SkillCastFailureReason::WrongWeapon => SkillCastFailureReason::WrongWeapon,
        net::SkillCastFailureReason::VersusMapOnly => SkillCastFailureReason::VersusMapOnly,
        net::SkillCastFailureReason::NpcNearby => SkillCastFailureReason::NpcNearby,
        net::SkillCastFailureReason::Overweight => SkillCastFailureReason::Overweight,
        net::SkillCastFailureReason::ToTarget => SkillCastFailureReason::ToTarget,
        net::SkillCastFailureReason::HpInsufficient => SkillCastFailureReason::HpInsufficient,
        net::SkillCastFailureReason::Spirits => SkillCastFailureReason::Spirits,
        net::SkillCastFailureReason::Cart => SkillCastFailureReason::Cart,
        net::SkillCastFailureReason::NeedEquipment => SkillCastFailureReason::NeedEquipment,
        net::SkillCastFailureReason::Failed => SkillCastFailureReason::Failed,
        net::SkillCastFailureReason::FullstripCoated => SkillCastFailureReason::FullyProtected,
        net::SkillCastFailureReason::StuffInsufficient => SkillCastFailureReason::ProductionFailed,
        net::SkillCastFailureReason::Coins => SkillCastFailureReason::Coins,
        net::SkillCastFailureReason::BasicSkillLevel => SkillCastFailureReason::BasicSkillLevel,
    };

    SkillCastFailed {
        skill_id: f.skill_id,
        reason,
        detail: f.detail,
    }
}

pub fn ground_skill(g: net::GroundSkill) -> GroundSkillPlaced {
    GroundSkillPlaced {
        skill_id: g.skill_id,
        src_id: g.src_id,
        level: g.level,
        x: g.x,
        y: g.y,
        server_tick: g.server_tick,
    }
}

pub fn skill_list(l: net::SkillList) -> SkillListReceived {
    SkillListReceived {
        skills: l.skills.into_iter().map(skill_info).collect(),
    }
}

fn skill_info(s: net::SkillInfo) -> ZoneSkillInfo {
    ZoneSkillInfo {
        skill_id: s.skill_id,
        type_: s.r#type,
        level: s.level,
        sp: s.sp,
        range: s.range,
        name: s.name,
        upgradable: s.upgradable,
        max_level: s.max_level,
        requires: s
            .requires
            .into_iter()
            .map(|r| (r.skill_id, r.level))
            .collect(),
        req_base_level: s.req_base_level,
        req_job_level: s.req_job_level,
        job_id: s.job_id,
        splash_radius: s.splash_radius as u16,
        cast_time: s.cast_time,
        cooldown: s.cooldown,
    }
}

pub fn learn_skill_result(r: net::LearnSkillResult) -> LearnSkillResultReceived {
    LearnSkillResultReceived {
        skill_id: r.skill_id,
        ok: r.ok,
        reason: r.reason,
    }
}

pub fn special_effect(s: net::SpecialEffect) -> SpecialEffectShown {
    SpecialEffectShown {
        source_id: s.source_id,
        effect_id: s.effect_id,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn damage_dealt_preserves_sign_and_type() {
        let received = damage_dealt(net::DamageDealt {
            src_id: 150001,
            target_id: 150002,
            server_tick: 123456,
            src_speed: 150,
            dmg_speed: 200,
            damage: -50,
            div: 1,
            r#type: 4,
            damage2: -25,
            is_sp_damage: false,
        });

        assert_eq!(received.src_id, 150001);
        assert_eq!(received.target_id, 150002);
        assert_eq!(received.server_tick, 123456);
        assert_eq!(received.src_speed, 150);
        assert_eq!(received.dmg_speed, 200);
        assert_eq!(received.damage, -50);
        assert_eq!(received.div, 1);
        assert_eq!(received.type_, 4);
        assert_eq!(received.damage2, -25);
    }

    #[test]
    fn knockback_maps_destination() {
        let knocked = knockback(net::Knockback {
            unit_id: 150001,
            dst_x: 88,
            dst_y: 99,
        });

        assert_eq!(knocked.unit_id, 150001);
        assert_eq!(knocked.dst_x, 88);
        assert_eq!(knocked.dst_y, 99);
    }

    #[test]
    fn skill_casting_maps_cast_bar() {
        let started = skill_casting(net::SkillCasting {
            src_id: 1,
            target_id: 2,
            x: 10,
            y: 20,
            skill_id: 5,
            property: 3,
            cast_time: 1500,
        });

        assert_eq!(started.src_id, 1);
        assert_eq!(started.target_id, 2);
        assert_eq!(started.x, 10);
        assert_eq!(started.y, 20);
        assert_eq!(started.skill_id, 5);
        assert_eq!(started.property, 3);
        assert_eq!(started.cast_time, 1500);
    }

    #[test]
    fn skill_damage_preserves_sign_and_type() {
        let received = skill_damage(net::SkillDamage {
            skill_id: 5,
            level: 10,
            src_id: 1,
            target_id: 2,
            server_tick: 777,
            damage: -100,
            div: 3,
            r#type: 8,
            src_delay: 50,
            dst_delay: 60,
            ..Default::default()
        });

        assert_eq!(received.skill_id, 5);
        assert_eq!(received.level, 10);
        assert_eq!(received.damage, -100);
        assert_eq!(received.type_, 8);
        assert_eq!(received.div, 3);
        assert_eq!(received.src_delay, 50);
        assert_eq!(received.dst_delay, 60);
    }

    #[test]
    fn motion_only_skill_damage_matches_the_contract_value() {
        let received = skill_damage(net::SkillDamage {
            damage: -30_000,
            ..Default::default()
        });

        assert_eq!(received.damage, SkillDamageReceived::MOTION_ONLY);
    }

    #[test]
    fn skill_hits_and_effects_keep_their_level_display() {
        for (wire, expected) in [
            (net::SkillLevelDisplay::Level, SkillLevelDisplay::Level),
            (
                net::SkillLevelDisplay::Unleveled,
                SkillLevelDisplay::Unleveled,
            ),
            (
                net::SkillLevelDisplay::NoAnimation,
                SkillLevelDisplay::NoAnimation,
            ),
        ] {
            let level_display = wire as i32;
            let hit = skill_damage(net::SkillDamage {
                level_display,
                ..Default::default()
            });
            let effect = skill_effect(net::SkillEffect {
                level_display,
                ..Default::default()
            });

            assert_eq!(hit.level_display, expected);
            assert_eq!(effect.level_display, expected);
        }
    }

    #[test]
    fn similar_cast_failures_keep_distinct_reasons() {
        use SkillCastFailureReason as Reason;
        use net::SkillCastFailureReason as Wire;
        for (wire, expected) in [
            (Wire::NoAmmo, Reason::NoAmmo),
            (Wire::NeedMoreBullet, Reason::NeedMoreAmmo),
            (Wire::Failed, Reason::Failed),
            (Wire::FullstripCoated, Reason::FullyProtected),
            (Wire::StuffInsufficient, Reason::ProductionFailed),
            (Wire::Coins, Reason::Coins),
        ] {
            let failed = skill_cast_failed(net::SkillCastFailed {
                reason: wire as i32,
                ..Default::default()
            });
            assert_eq!(failed.reason, expected);
        }
    }

    #[test]
    fn basic_skill_refusal_keeps_its_reason_and_action() {
        let failed = skill_cast_failed(net::SkillCastFailed {
            skill_id: 1,
            reason: net::SkillCastFailureReason::BasicSkillLevel as i32,
            detail: 2,
        });

        assert_eq!(failed.reason, SkillCastFailureReason::BasicSkillLevel);
        assert_eq!(failed.detail, 2);
    }

    #[test]
    fn skill_effect_maps_result() {
        let shown = skill_effect(net::SkillEffect {
            skill_id: 5,
            level: 1,
            src_id: 1,
            target_id: 2,
            result: 1,
            ..Default::default()
        });

        assert_eq!(shown.skill_id, 5);
        assert_eq!(shown.result, 1);
    }

    #[test]
    fn cast_cancel_maps_gid() {
        assert_eq!(cast_cancel(net::CastCancel { gid: 42 }).gid, 42);
    }

    #[test]
    fn skill_cooldown_maps_tick() {
        let cooldown = skill_cooldown(net::SkillCooldown {
            skill_id: 5,
            tick: 3000,
        });

        assert_eq!(cooldown.skill_id, 5);
        assert_eq!(cooldown.tick, 3000);
    }

    #[test]
    fn ground_skill_maps_cell() {
        let placed = ground_skill(net::GroundSkill {
            skill_id: 5,
            src_id: 1,
            level: 10,
            x: 30,
            y: 40,
            server_tick: 888,
        });

        assert_eq!(placed.skill_id, 5);
        assert_eq!(placed.src_id, 1);
        assert_eq!(placed.level, 10);
        assert_eq!(placed.x, 30);
        assert_eq!(placed.y, 40);
        assert_eq!(placed.server_tick, 888);
    }

    #[test]
    fn skill_list_maps_each_skill() {
        let received = skill_list(net::SkillList {
            skills: vec![
                net::SkillInfo {
                    skill_id: 1,
                    r#type: 2,
                    level: 3,
                    sp: 4,
                    range: 5,
                    name: "Bash".into(),
                    upgradable: true,
                    max_level: 10,
                    requires: vec![net::SkillRequirement {
                        skill_id: 6,
                        level: 5,
                    }],
                    req_base_level: 12,
                    req_job_level: 8,
                    job_id: 4002,
                    splash_radius: 0,
                    cast_time: vec![],
                    cooldown: vec![],
                },
                net::SkillInfo {
                    skill_id: 6,
                    r#type: 7,
                    level: 8,
                    sp: 9,
                    range: 10,
                    name: "Provoke".into(),
                    upgradable: false,
                    max_level: 0,
                    requires: vec![],
                    req_base_level: 0,
                    req_job_level: 0,
                    job_id: 0,
                    splash_radius: 2,
                    cast_time: vec![],
                    cooldown: vec![],
                },
            ],
        });

        assert_eq!(received.skills.len(), 2);
        assert_eq!(received.skills[0].skill_id, 1);
        assert_eq!(received.skills[0].type_, 2);
        assert_eq!(received.skills[0].name, "Bash");
        assert!(received.skills[0].upgradable);
        assert_eq!(received.skills[0].max_level, 10);
        assert_eq!(received.skills[0].requires, vec![(6, 5)]);
        assert_eq!(received.skills[0].req_base_level, 12);
        assert_eq!(received.skills[0].req_job_level, 8);
        assert_eq!(received.skills[0].job_id, 4002);
        assert_eq!(received.skills[0].splash_radius, 0);
        assert_eq!(received.skills[1].skill_id, 6);
        assert!(!received.skills[1].upgradable);
        assert_eq!(received.skills[1].splash_radius, 2);
    }

    #[test]
    fn skill_list_keeps_per_level_cast_time_and_cooldown() {
        let received = skill_list(net::SkillList {
            skills: vec![net::SkillInfo {
                skill_id: 19,
                cast_time: vec![800, 1200],
                cooldown: vec![0, 2000],
                ..Default::default()
            }],
        });

        assert_eq!(received.skills[0].cast_time, vec![800, 1200]);
        assert_eq!(received.skills[0].cooldown, vec![0, 2000]);
    }

    #[test]
    fn learn_skill_result_maps_ok_and_reject() {
        let ok = learn_skill_result(net::LearnSkillResult {
            skill_id: 5,
            ok: true,
            reason: 0,
        });
        assert_eq!(ok.skill_id, 5);
        assert!(ok.ok);
        assert_eq!(ok.reason, 0);

        let reject = learn_skill_result(net::LearnSkillResult {
            skill_id: 7,
            ok: false,
            reason: 3,
        });
        assert_eq!(reject.skill_id, 7);
        assert!(!reject.ok);
        assert_eq!(reject.reason, 3);
    }

    #[test]
    fn special_effect_maps_source_and_effect() {
        let shown = special_effect(net::SpecialEffect {
            source_id: 150001,
            effect_id: 42,
        });

        assert_eq!(shown.source_id, 150001);
        assert_eq!(shown.effect_id, 42);
    }
}
