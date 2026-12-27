use bevy::ecs::system::SystemParam;
use bevy::prelude::*;
use bevy_auto_plugin::prelude::auto_add_system;
use bevy_quinnet::client::client_connected;

use super::super::mapping::combat::{
    cast_cancel, damage_dealt, ground_skill, knockback, learn_skill_result, skill_cast_failed,
    skill_casting, skill_cooldown, skill_damage, skill_effect, skill_list, special_effect,
};
use crate::dispatch::IncomingMessage;
use crate::envelope::Body;
use crate::proto::aesir::net::star_gladiator_info::{
    Designation, Result as DesignationResult, Slot,
};
use crate::zone::QuicZoneState;
use net_contract::events::{
    CastCancelled, DamageReceived, GroundSkillPlaced, KnockedBack, LearnSkillResultReceived,
    SkillCastFailed, SkillCastStarted, SkillCooldownSet, SkillDamageReceived, SkillEffectShown,
    SkillListReceived, SpecialEffectShown,
};

/// The combat/skill event writers `zone_drain_combat` fans incoming bodies out
/// to, grouped so the drainer takes one parameter instead of twelve.
#[derive(SystemParam)]
pub struct CombatEventWriters<'w> {
    damage: MessageWriter<'w, DamageReceived>,
    knocked: MessageWriter<'w, KnockedBack>,
    cast_started: MessageWriter<'w, SkillCastStarted>,
    skill_dmg: MessageWriter<'w, SkillDamageReceived>,
    skill_fx: MessageWriter<'w, SkillEffectShown>,
    cancelled: MessageWriter<'w, CastCancelled>,
    cooldown: MessageWriter<'w, SkillCooldownSet>,
    cast_failed: MessageWriter<'w, SkillCastFailed>,
    ground: MessageWriter<'w, GroundSkillPlaced>,
    skills: MessageWriter<'w, SkillListReceived>,
    learn_result: MessageWriter<'w, LearnSkillResultReceived>,
    special_fx: MessageWriter<'w, SpecialEffectShown>,
}

/// Drains combat and skill bodies. These span the gameplay, world, and bulk
/// channels, so the match is on the `Body` variant directly, not the channel.
#[auto_add_system(
    plugin = crate::AesirNetPlugin,
    schedule = Update,
    config(run_if = client_connected)
)]
pub fn zone_drain_combat(
    mut incoming: MessageReader<IncomingMessage>,
    mut out: CombatEventWriters,
    zone: Option<Res<QuicZoneState>>,
) {
    for msg in incoming.read() {
        match msg.body.clone() {
            Body::DamageDealt(d) => {
                out.damage.write(damage_dealt(d));
            }
            Body::Knockback(k) => {
                out.knocked.write(knockback(k));
            }
            Body::SkillCasting(s) => {
                out.cast_started.write(skill_casting(s));
            }
            Body::SkillDamage(s) => {
                out.skill_dmg.write(skill_damage(s));
            }
            Body::SkillEffect(s) => {
                out.skill_fx.write(skill_effect(s));
            }
            // Feeling has no SkillEffect packet. Only a confirmed map save completes it.
            Body::StarGladiatorInfo(info)
                if info.result() == DesignationResult::Saved
                    && info.slot() != Slot::None
                    && matches!(info.designation, Some(Designation::MapName(_))) =>
            {
                let Some(id) = zone.as_ref().map(|z| z.auth.char_id).filter(|id| *id != 0) else {
                    continue;
                };
                out.skill_fx.write(SkillEffectShown {
                    skill_id: 427,
                    level: info.slot() as u32,
                    src_id: id,
                    target_id: id,
                    result: 1,
                    level_display: net_contract::events::SkillLevelDisplay::Level,
                });
            }
            Body::CastCancel(c) => {
                out.cancelled.write(cast_cancel(c));
            }
            Body::SkillCooldown(s) => {
                out.cooldown.write(skill_cooldown(s));
            }
            Body::SkillCastFailed(f) => {
                out.cast_failed.write(skill_cast_failed(f));
            }
            Body::GroundSkill(g) => {
                out.ground.write(ground_skill(g));
            }
            Body::SkillList(l) => {
                out.skills.write(skill_list(l));
            }
            Body::LearnSkillResult(r) => {
                out.learn_result.write(learn_skill_result(r));
            }
            Body::SpecialEffect(s) => {
                out.special_fx.write(special_effect(s));
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::channels::GAMEPLAY;
    use crate::proto::aesir::net;

    fn drain(bodies: Vec<(u8, Body)>) -> App {
        let mut app = App::new();
        app.add_message::<IncomingMessage>()
            .add_message::<DamageReceived>()
            .add_message::<KnockedBack>()
            .add_message::<SkillCastStarted>()
            .add_message::<SkillDamageReceived>()
            .add_message::<SkillEffectShown>()
            .add_message::<CastCancelled>()
            .add_message::<SkillCooldownSet>()
            .add_message::<SkillCastFailed>()
            .add_message::<GroundSkillPlaced>()
            .add_message::<SkillListReceived>()
            .add_message::<LearnSkillResultReceived>()
            .add_message::<SpecialEffectShown>()
            .add_systems(Update, zone_drain_combat);

        let mut incoming = app.world_mut().resource_mut::<Messages<IncomingMessage>>();
        for (channel, body) in bodies {
            incoming.write(IncomingMessage {
                channel,
                sequence: 0,
                body,
            });
        }
        app.update();
        app
    }

    #[test]
    fn feeling_plays_only_for_a_newly_saved_map() {
        use net::star_gladiator_info::{Designation, Result, Slot};
        let mut app = drain(vec![]);
        let mut zone = crate::zone::QuicZoneState::default();
        zone.auth.char_id = 42;
        app.insert_resource(zone);
        for (result, designation) in [
            (Result::Existing, Designation::MapName("prontera".into())),
            (Result::Saved, Designation::ClassId(1002)),
            (Result::Saved, Designation::MapName("payon".into())),
        ] {
            app.world_mut().write_message(IncomingMessage {
                channel: GAMEPLAY,
                sequence: 0,
                body: Body::StarGladiatorInfo(net::StarGladiatorInfo {
                    result: result as i32,
                    slot: Slot::Moon as i32,
                    designation: Some(designation),
                }),
            });
        }
        app.update();
        let effects = app.world().resource::<Messages<SkillEffectShown>>();
        let mut shown = effects.iter_current_update_messages();
        let effect = shown.next().unwrap();
        assert_eq!((effect.skill_id, effect.level, effect.result), (427, 2, 1));
        assert_eq!((effect.src_id, effect.target_id), (42, 42));
        assert!(shown.next().is_none());
    }

    #[test]
    fn damage_dealt_preserves_negative_sign() {
        let app = drain(vec![(
            GAMEPLAY,
            Body::DamageDealt(net::DamageDealt {
                src_id: 1,
                target_id: 2,
                damage: -50,
                r#type: 4,
                damage2: -25,
                ..Default::default()
            }),
        )]);

        let damage = app.world().resource::<Messages<DamageReceived>>();
        let events: Vec<_> = damage.iter_current_update_messages().collect();
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].damage, -50);
        assert_eq!(events[0].type_, 4);
        assert_eq!(events[0].damage2, -25);
    }

    #[test]
    fn ground_skill_on_world_channel_still_drains() {
        use crate::channels::WORLD;
        let app = drain(vec![(
            WORLD,
            Body::GroundSkill(net::GroundSkill {
                skill_id: 5,
                src_id: 1,
                ..Default::default()
            }),
        )]);

        let ground = app.world().resource::<Messages<GroundSkillPlaced>>();
        assert_eq!(ground.iter_current_update_messages().count(), 1);
    }

    #[test]
    fn skill_cast_failure_drains_with_reason() {
        let app = drain(vec![(
            GAMEPLAY,
            Body::SkillCastFailed(net::SkillCastFailed {
                skill_id: 12,
                reason: net::SkillCastFailureReason::MissingCatalyst as i32,
                detail: 0,
            }),
        )]);

        let failures = app.world().resource::<Messages<SkillCastFailed>>();
        let events: Vec<_> = failures.iter_current_update_messages().collect();
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].skill_id, 12);
        assert_eq!(
            events[0].reason,
            net_contract::events::SkillCastFailureReason::MissingCatalyst
        );
    }

    #[test]
    fn skill_damage_distinguishes_misses_from_zero_damage_hits() {
        for missed in [true, false] {
            let app = drain(vec![(
                GAMEPLAY,
                Body::SkillDamage(net::SkillDamage {
                    skill_id: 5,
                    damage: 0,
                    missed,
                    ..Default::default()
                }),
            )]);
            let damage = app.world().resource::<Messages<SkillDamageReceived>>();
            let events: Vec<_> = damage.iter_current_update_messages().collect();
            assert_eq!(events.len(), 1);
            assert_eq!(events[0].missed, missed);
        }
    }

    #[test]
    fn cast_failure_preserves_reason_specific_detail() {
        for (reason, detail) in [
            (net::SkillCastFailureReason::Spirits, 5),
            (net::SkillCastFailureReason::NeedEquipment, 1201),
        ] {
            let app = drain(vec![(
                GAMEPLAY,
                Body::SkillCastFailed(net::SkillCastFailed {
                    skill_id: 12,
                    reason: reason as i32,
                    detail,
                }),
            )]);
            let failures = app.world().resource::<Messages<SkillCastFailed>>();
            let events: Vec<_> = failures.iter_current_update_messages().collect();
            assert_eq!(events.len(), 1);
            assert_eq!(events[0].detail, detail);
        }
    }

    #[test]
    fn skill_list_on_bulk_channel_still_drains() {
        use crate::channels::BULK;
        let app = drain(vec![(BULK, Body::SkillList(net::SkillList::default()))]);

        let skills = app.world().resource::<Messages<SkillListReceived>>();
        assert_eq!(skills.iter_current_update_messages().count(), 1);
    }

    #[test]
    fn special_effect_drains_to_event() {
        let app = drain(vec![(
            GAMEPLAY,
            Body::SpecialEffect(net::SpecialEffect {
                source_id: 150001,
                effect_id: 42,
            }),
        )]);

        let events = app.world().resource::<Messages<SpecialEffectShown>>();
        let drained: Vec<_> = events.iter_current_update_messages().collect();
        assert_eq!(drained.len(), 1);
        assert_eq!(drained[0].source_id, 150001);
        assert_eq!(drained[0].effect_id, 42);
    }
}
