use crate::envelope::Body;
use crate::proto::aesir::net;
use net_contract::dto::{
    GuildActionResult, GuildActivityInfo, GuildActivityKind, GuildAllianceInviteInfo,
    GuildErrorKind, GuildInfo, GuildInviteInfo, GuildMemberInfo, GuildPositionInfo,
    GuildRelationInfo, GuildRelationKind, GuildSkillInfo,
};
use net_contract::events::GuildIngressPayload;

fn guild_error(value: i32) -> GuildErrorKind {
    match net::GuildError::try_from(value) {
        Ok(net::GuildError::GuildErrNone) => GuildErrorKind::None,
        Ok(net::GuildError::GuildErrNameTaken) => GuildErrorKind::NameTaken,
        Ok(net::GuildError::GuildErrAlreadyInGuild) => GuildErrorKind::AlreadyInGuild,
        Ok(net::GuildError::GuildErrGuildFull) => GuildErrorKind::GuildFull,
        Ok(net::GuildError::GuildErrNoPermission) => GuildErrorKind::NoPermission,
        Ok(net::GuildError::GuildErrNotMember) => GuildErrorKind::NotMember,
        Ok(net::GuildError::GuildErrTargetOffline) => GuildErrorKind::TargetOffline,
        Ok(net::GuildError::GuildErrNoEmperium) => GuildErrorKind::NoEmperium,
        Ok(net::GuildError::GuildErrInvalidEmblem) => GuildErrorKind::InvalidEmblem,
        Ok(net::GuildError::GuildErrCannotTargetMaster) => GuildErrorKind::CannotTargetMaster,
        Ok(net::GuildError::GuildErrInvalidPosition) => GuildErrorKind::InvalidPosition,
        Ok(net::GuildError::GuildErrNoSkillPoints) => GuildErrorKind::NoSkillPoints,
        Ok(net::GuildError::GuildErrSkillRequirement) => GuildErrorKind::SkillRequirement,
        Ok(net::GuildError::GuildErrSkillMaxed) => GuildErrorKind::SkillMaxed,
        Ok(net::GuildError::GuildErrAllyLimit) => GuildErrorKind::AllyLimit,
        Ok(net::GuildError::GuildErrAntagonistLimit) => GuildErrorKind::AntagonistLimit,
        Ok(net::GuildError::GuildErrAlreadyAllied) => GuildErrorKind::AlreadyAllied,
        Ok(net::GuildError::GuildErrAlreadyAntagonist) => GuildErrorKind::AlreadyAntagonist,
        Ok(net::GuildError::GuildErrNotRelated) => GuildErrorKind::NotRelated,
        Ok(net::GuildError::GuildErrSameGuild) => GuildErrorKind::SameGuild,
        Ok(net::GuildError::GuildErrSiegeActive) => GuildErrorKind::SiegeActive,
        Ok(net::GuildError::GuildErrRequestPending) => GuildErrorKind::RequestPending,
        Ok(net::GuildError::GuildErrAllianceDeclined) => GuildErrorKind::AllianceDeclined,
        Ok(net::GuildError::GuildErrInviteDeclined) => GuildErrorKind::InviteDeclined,
        Err(_) => GuildErrorKind::Unknown(value),
    }
}

fn guild_position(position: net::GuildPosition) -> GuildPositionInfo {
    GuildPositionInfo {
        index: position.index,
        name: position.name,
        can_invite: position.can_invite,
        can_expel: position.can_expel,
        can_storage: position.can_storage,
        tax: position.tax,
        can_notice: position.can_notice,
        can_relations: position.can_relations,
    }
}

fn guild_member(member: net::GuildMember) -> GuildMemberInfo {
    GuildMemberInfo {
        char_id: member.char_id,
        name: member.name,
        job_id: member.job_id,
        base_level: member.base_level,
        online: member.online,
        map: member.map,
        position_index: member.position_index,
        hp: member.hp,
        max_hp: member.max_hp,
        sp: member.sp,
        max_sp: member.max_sp,
        ap: member.ap,
        max_ap: member.max_ap,
        exp: member.exp,
        last_seen: member.last_seen,
    }
}

fn guild_activity(entry: net::GuildActivity) -> GuildActivityInfo {
    use net::GuildActivityKind as Wire;
    let kind = match Wire::try_from(entry.kind) {
        Ok(Wire::GuildActivityCreated) => GuildActivityKind::Created,
        Ok(Wire::GuildActivityJoined) => GuildActivityKind::Joined,
        Ok(Wire::GuildActivityLeft) => GuildActivityKind::Left,
        Ok(Wire::GuildActivityExpelled) => GuildActivityKind::Expelled,
        Ok(Wire::GuildActivityPositionChanged) => GuildActivityKind::PositionChanged,
        Ok(Wire::GuildActivitySkillLearned) => GuildActivityKind::SkillLearned,
        Ok(Wire::GuildActivityLevelUp) => GuildActivityKind::LevelUp,
        Ok(Wire::GuildActivityAllianceFormed) => GuildActivityKind::AllianceFormed,
        Ok(Wire::GuildActivityAllianceBroken) => GuildActivityKind::AllianceBroken,
        Ok(Wire::GuildActivityAntagonistDeclared) => GuildActivityKind::AntagonistDeclared,
        Ok(Wire::GuildActivityAntagonistRemoved) => GuildActivityKind::AntagonistRemoved,
        Ok(Wire::GuildActivityCastleTaken) => GuildActivityKind::CastleTaken,
        Ok(Wire::GuildActivityCastleLost) => GuildActivityKind::CastleLost,
        Err(_) => GuildActivityKind::Unknown(entry.kind),
    };
    GuildActivityInfo {
        kind,
        subject: entry.subject,
        actor: entry.actor,
        detail: entry.detail,
        skill_id: entry.skill_id,
        level: entry.level,
        at: entry.at,
    }
}

fn guild_skill(skill: net::GuildSkillEntry) -> GuildSkillInfo {
    GuildSkillInfo {
        skill_id: skill.skill_id,
        level: skill.level,
        max_level: skill.max_level,
    }
}

fn guild_relation(relation: net::GuildRelation) -> GuildRelationInfo {
    let kind = match net::GuildRelationKind::try_from(relation.kind) {
        Ok(net::GuildRelationKind::GuildRelationAlly) => GuildRelationKind::Ally,
        Ok(net::GuildRelationKind::GuildRelationAntagonist) => GuildRelationKind::Antagonist,
        Err(_) => GuildRelationKind::Unknown(relation.kind),
    };
    GuildRelationInfo {
        guild_id: relation.guild_id,
        name: relation.name,
        kind,
        level: relation.level,
        member_count: relation.member_count,
        master_name: relation.master_name,
        emblem_id: relation.emblem_id,
        castles: relation.castles,
    }
}

fn guild_info(info: net::GuildInfo) -> GuildInfo {
    GuildInfo {
        guild_id: info.guild_id,
        name: info.name,
        master_char_id: info.master_char_id,
        emblem_id: info.emblem_id,
        notice_subject: info.notice_subject,
        notice_body: info.notice_body,
        positions: info.positions.into_iter().map(guild_position).collect(),
        members: info.members.into_iter().map(guild_member).collect(),
        level: info.level,
        exp: info.exp,
        next_exp: info.next_exp,
        skill_points: info.skill_points,
        skills: info.skills.into_iter().map(guild_skill).collect(),
        relations: info.relations.into_iter().map(guild_relation).collect(),
        max_members: info.max_members,
        notice_author: info.notice_author,
        notice_posted_at: info.notice_posted_at,
        castles: info.castles,
        activity: info.activity.into_iter().map(guild_activity).collect(),
    }
}

pub(crate) fn guild_scope_id(body: &Body) -> Option<u32> {
    match body {
        Body::GuildInviteNotify(invite) => Some(invite.guild_id),
        Body::GuildInfo(info) => Some(info.guild_id),
        Body::GuildLevelUp(level_up) => Some(level_up.guild_id),
        Body::GuildAllianceRequestNotify(request) => Some(request.guild_id),
        Body::GuildMemberUpdate(update) => Some(update.guild_id),
        Body::GuildEmblemChanged(emblem) => Some(emblem.guild_id),
        Body::GuildEmblemData(emblem) => Some(emblem.guild_id),
        Body::GuildDisbanded(disbanded) => Some(disbanded.guild_id),
        _ => None,
    }
}

pub(crate) fn guild_payload(body: Body) -> Option<GuildIngressPayload> {
    if guild_scope_id(&body) == Some(0) {
        return None;
    }
    match body {
        Body::GuildActionResult(result) => {
            Some(GuildIngressPayload::ActionResult(GuildActionResult {
                action: result.action,
                success: result.success,
                error: guild_error(result.error),
            }))
        }
        Body::GuildInviteNotify(invite) => {
            Some(GuildIngressPayload::InviteNotified(GuildInviteInfo {
                guild_id: invite.guild_id,
                guild_name: invite.guild_name,
                inviter_name: invite.inviter_name,
                inviter_char_id: invite.inviter_char_id,
                guild: invite.guild.map(guild_info).unwrap_or_default(),
            }))
        }
        Body::GuildInfo(info) => Some(GuildIngressPayload::Info(guild_info(info))),
        Body::GuildLevelUp(level_up) => Some(GuildIngressPayload::LevelUp {
            guild_id: level_up.guild_id,
            level: level_up.level,
            skill_points: level_up.skill_points,
        }),
        Body::GuildAllianceRequestNotify(request) => Some(
            GuildIngressPayload::AllianceRequestNotified(GuildAllianceInviteInfo {
                guild_id: request.guild_id,
                guild_name: request.guild_name,
                requester_name: request.requester_name,
            }),
        ),
        Body::GuildMemberUpdate(update) => {
            update
                .member
                .map(guild_member)
                .map(|member| GuildIngressPayload::MemberUpdated {
                    guild_id: update.guild_id,
                    member,
                })
        }
        Body::GuildEmblemChanged(emblem) => Some(GuildIngressPayload::EmblemChanged {
            guild_id: emblem.guild_id,
            emblem_id: emblem.emblem_id,
        }),
        Body::GuildEmblemData(emblem) => Some(GuildIngressPayload::EmblemData {
            guild_id: emblem.guild_id,
            emblem_id: emblem.emblem_id,
            data: emblem.data,
        }),
        Body::GuildDisbanded(disbanded) => Some(GuildIngressPayload::Disbanded {
            guild_id: disbanded.guild_id,
            reason: disbanded.reason,
        }),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn guild_error_maps_every_known_variant_and_preserves_unknown_values() {
        let known = [
            (net::GuildError::GuildErrNone, GuildErrorKind::None),
            (
                net::GuildError::GuildErrNameTaken,
                GuildErrorKind::NameTaken,
            ),
            (
                net::GuildError::GuildErrAlreadyInGuild,
                GuildErrorKind::AlreadyInGuild,
            ),
            (
                net::GuildError::GuildErrGuildFull,
                GuildErrorKind::GuildFull,
            ),
            (
                net::GuildError::GuildErrNoPermission,
                GuildErrorKind::NoPermission,
            ),
            (
                net::GuildError::GuildErrNotMember,
                GuildErrorKind::NotMember,
            ),
            (
                net::GuildError::GuildErrTargetOffline,
                GuildErrorKind::TargetOffline,
            ),
            (
                net::GuildError::GuildErrNoEmperium,
                GuildErrorKind::NoEmperium,
            ),
            (
                net::GuildError::GuildErrInvalidEmblem,
                GuildErrorKind::InvalidEmblem,
            ),
            (
                net::GuildError::GuildErrCannotTargetMaster,
                GuildErrorKind::CannotTargetMaster,
            ),
            (
                net::GuildError::GuildErrInvalidPosition,
                GuildErrorKind::InvalidPosition,
            ),
        ];

        for (wire, expected) in known {
            assert_eq!(guild_error(wire as i32), expected);
        }
        assert_eq!(guild_error(77), GuildErrorKind::Unknown(77));
    }

    #[test]
    fn guild_error_maps_progression_and_relation_errors_distinctly() {
        let known = [
            (
                net::GuildError::GuildErrNoSkillPoints,
                GuildErrorKind::NoSkillPoints,
            ),
            (
                net::GuildError::GuildErrSkillRequirement,
                GuildErrorKind::SkillRequirement,
            ),
            (
                net::GuildError::GuildErrSkillMaxed,
                GuildErrorKind::SkillMaxed,
            ),
            (
                net::GuildError::GuildErrAllyLimit,
                GuildErrorKind::AllyLimit,
            ),
            (
                net::GuildError::GuildErrAntagonistLimit,
                GuildErrorKind::AntagonistLimit,
            ),
            (
                net::GuildError::GuildErrAlreadyAllied,
                GuildErrorKind::AlreadyAllied,
            ),
            (
                net::GuildError::GuildErrAlreadyAntagonist,
                GuildErrorKind::AlreadyAntagonist,
            ),
            (
                net::GuildError::GuildErrNotRelated,
                GuildErrorKind::NotRelated,
            ),
            (
                net::GuildError::GuildErrSameGuild,
                GuildErrorKind::SameGuild,
            ),
            (
                net::GuildError::GuildErrSiegeActive,
                GuildErrorKind::SiegeActive,
            ),
            (
                net::GuildError::GuildErrRequestPending,
                GuildErrorKind::RequestPending,
            ),
            (
                net::GuildError::GuildErrAllianceDeclined,
                GuildErrorKind::AllianceDeclined,
            ),
        ];

        for (wire, expected) in known {
            assert_eq!(guild_error(wire as i32), expected);
        }
    }

    #[test]
    fn guild_info_maps_the_complete_authoritative_snapshot() {
        let payload = guild_payload(Body::GuildInfo(net::GuildInfo {
            guild_id: 7,
            name: "Vikings".into(),
            master_char_id: 42,
            emblem_id: 3,
            notice_subject: "Welcome".into(),
            notice_body: "Be kind".into(),
            positions: vec![net::GuildPosition {
                index: 1,
                name: "Officer".into(),
                can_invite: true,
                can_expel: true,
                can_storage: false,
                tax: 12,
                ..Default::default()
            }],
            members: vec![net::GuildMember {
                char_id: 42,
                name: "Odin".into(),
                job_id: 4001,
                base_level: 99,
                online: true,
                map: "prontera".into(),
                position_index: 1,
                hp: u32::MAX as u64 + 1,
                max_hp: u32::MAX as u64 + 2,
                sp: u32::MAX as u64 + 3,
                max_sp: u32::MAX as u64 + 4,
                ap: 5,
                max_ap: 6,
                ..Default::default()
            }],
            level: 0,
            exp: 0,
            next_exp: 0,
            skill_points: 0,
            skills: vec![],
            relations: vec![],
            ..Default::default()
        }))
        .expect("guild info should map");

        let GuildIngressPayload::Info(info) = payload else {
            panic!("expected guild info payload");
        };
        assert_eq!(info.guild_id, 7);
        assert_eq!(info.name, "Vikings");
        assert_eq!(info.master_char_id, 42);
        assert_eq!(info.emblem_id, 3);
        assert_eq!(info.notice_subject, "Welcome");
        assert_eq!(info.notice_body, "Be kind");
        assert_eq!(info.positions.len(), 1);
        assert_eq!(info.positions[0].index, 1);
        assert_eq!(info.positions[0].name, "Officer");
        assert!(info.positions[0].can_invite);
        assert!(info.positions[0].can_expel);
        assert!(!info.positions[0].can_storage);
        assert_eq!(info.positions[0].tax, 12);
        assert_eq!(info.members.len(), 1);
        assert_eq!(info.members[0].char_id, 42);
        assert_eq!(info.members[0].name, "Odin");
        assert_eq!(info.members[0].job_id, 4001);
        assert_eq!(info.members[0].base_level, 99);
        assert!(info.members[0].online);
        assert_eq!(info.members[0].map, "prontera");
        assert_eq!(info.members[0].position_index, 1);
        assert_eq!(info.members[0].hp, u32::MAX as u64 + 1);
        assert_eq!(info.members[0].max_hp, u32::MAX as u64 + 2);
        assert_eq!(info.members[0].sp, u32::MAX as u64 + 3);
        assert_eq!(info.members[0].max_sp, u32::MAX as u64 + 4);
        assert_eq!(info.members[0].ap, 5);
        assert_eq!(info.members[0].max_ap, 6);
    }

    #[test]
    fn guild_info_preserves_progression_skills_and_relations() {
        let payload = guild_payload(Body::GuildInfo(net::GuildInfo {
            guild_id: 7,
            name: "Vikings".into(),
            master_char_id: 42,
            emblem_id: 3,
            notice_subject: String::new(),
            notice_body: String::new(),
            positions: vec![],
            members: vec![],
            level: 17,
            exp: u32::MAX as u64 + 99,
            next_exp: u32::MAX as u64 + 1_000,
            skill_points: 4,
            skills: vec![
                net::GuildSkillEntry {
                    skill_id: 10000,
                    level: 2,
                    max_level: 5,
                },
                net::GuildSkillEntry {
                    skill_id: 10001,
                    level: 0,
                    max_level: 0,
                },
            ],
            relations: vec![
                net::GuildRelation {
                    guild_id: 8,
                    name: "Allies".into(),
                    kind: net::GuildRelationKind::GuildRelationAlly as i32,
                    ..Default::default()
                },
                net::GuildRelation {
                    guild_id: 9,
                    name: "Rivals".into(),
                    kind: net::GuildRelationKind::GuildRelationAntagonist as i32,
                    ..Default::default()
                },
                net::GuildRelation {
                    guild_id: 10,
                    name: "Future".into(),
                    kind: 77,
                    ..Default::default()
                },
            ],
            ..Default::default()
        }))
        .expect("guild info should map");

        let GuildIngressPayload::Info(info) = payload else {
            panic!("expected guild info payload");
        };
        assert_eq!(info.level, 17);
        assert_eq!(info.exp, u32::MAX as u64 + 99);
        assert_eq!(info.next_exp, u32::MAX as u64 + 1_000);
        assert_eq!(info.skill_points, 4);
        assert_eq!(
            info.skills,
            vec![
                GuildSkillInfo {
                    skill_id: 10000,
                    level: 2,
                    max_level: 5,
                },
                GuildSkillInfo {
                    skill_id: 10001,
                    level: 0,
                    max_level: 0,
                },
            ]
        );
        assert_eq!(
            info.relations,
            vec![
                GuildRelationInfo {
                    guild_id: 8,
                    name: "Allies".into(),
                    kind: GuildRelationKind::Ally,
                    ..Default::default()
                },
                GuildRelationInfo {
                    guild_id: 9,
                    name: "Rivals".into(),
                    kind: GuildRelationKind::Antagonist,
                    ..Default::default()
                },
                GuildRelationInfo {
                    guild_id: 10,
                    name: "Future".into(),
                    kind: GuildRelationKind::Unknown(77),
                    ..Default::default()
                },
            ]
        );
    }

    #[test]
    fn guild_info_maps_roster_facts_castles_relations_and_activity() {
        let payload = guild_payload(Body::GuildInfo(net::GuildInfo {
            guild_id: 7,
            max_members: 22,
            notice_author: "Astrid".into(),
            notice_posted_at: 1_700_000_000,
            castles: vec!["Kriemhild".into()],
            positions: vec![net::GuildPosition {
                index: 1,
                can_notice: true,
                can_relations: true,
                ..Default::default()
            }],
            members: vec![net::GuildMember {
                char_id: 43,
                exp: u32::MAX as u64 + 5,
                last_seen: 1_699_999_000,
                ..Default::default()
            }],
            relations: vec![net::GuildRelation {
                guild_id: 8,
                name: "Ravens".into(),
                level: 14,
                member_count: 47,
                master_name: "Hrafn".into(),
                emblem_id: 2,
                castles: vec!["Swanhild".into()],
                ..Default::default()
            }],
            activity: vec![
                net::GuildActivity {
                    kind: net::GuildActivityKind::GuildActivitySkillLearned as i32,
                    actor: "Astrid".into(),
                    skill_id: 10_002,
                    level: 3,
                    at: 1_700_000_100,
                    ..Default::default()
                },
                net::GuildActivity {
                    kind: 99,
                    ..Default::default()
                },
            ],
            ..Default::default()
        }))
        .expect("guild info should map");

        let GuildIngressPayload::Info(info) = payload else {
            panic!("expected guild info payload");
        };
        assert_eq!(info.max_members, 22);
        assert_eq!(info.notice_author, "Astrid");
        assert_eq!(info.notice_posted_at, 1_700_000_000);
        assert_eq!(info.castles, vec!["Kriemhild".to_string()]);
        assert!(info.positions[0].can_notice);
        assert!(info.positions[0].can_relations);
        assert_eq!(info.members[0].exp, u32::MAX as u64 + 5);
        assert_eq!(info.members[0].last_seen, 1_699_999_000);
        assert_eq!(
            info.relations,
            vec![GuildRelationInfo {
                guild_id: 8,
                name: "Ravens".into(),
                kind: GuildRelationKind::Ally,
                level: 14,
                member_count: 47,
                master_name: "Hrafn".into(),
                emblem_id: 2,
                castles: vec!["Swanhild".into()],
            }]
        );
        assert_eq!(
            info.activity,
            vec![
                GuildActivityInfo {
                    kind: GuildActivityKind::SkillLearned,
                    actor: "Astrid".into(),
                    skill_id: 10_002,
                    level: 3,
                    at: 1_700_000_100,
                    ..Default::default()
                },
                GuildActivityInfo {
                    kind: GuildActivityKind::Unknown(99),
                    ..Default::default()
                },
            ]
        );
    }

    #[test]
    fn guild_payload_maps_each_delta_and_notification_variant() {
        let cases = [
            (
                Body::GuildActionResult(net::GuildActionResult {
                    action: "invite".into(),
                    success: false,
                    error: net::GuildError::GuildErrNoPermission as i32,
                }),
                GuildIngressPayload::ActionResult(net_contract::dto::GuildActionResult {
                    action: "invite".into(),
                    success: false,
                    error: GuildErrorKind::NoPermission,
                }),
            ),
            (
                Body::GuildInviteNotify(net::GuildInviteNotify {
                    guild_id: 7,
                    guild_name: "Vikings".into(),
                    inviter_name: "Odin".into(),
                    inviter_char_id: 42,
                    guild: Some(net::GuildInfo {
                        guild_id: 7,
                        level: 12,
                        ..Default::default()
                    }),
                }),
                GuildIngressPayload::InviteNotified(net_contract::dto::GuildInviteInfo {
                    guild_id: 7,
                    guild_name: "Vikings".into(),
                    inviter_name: "Odin".into(),
                    inviter_char_id: 42,
                    guild: GuildInfo {
                        guild_id: 7,
                        level: 12,
                        ..Default::default()
                    },
                }),
            ),
            (
                Body::GuildMemberUpdate(net::GuildMemberUpdate {
                    guild_id: 7,
                    member: Some(net::GuildMember {
                        char_id: 43,
                        name: "Thor".into(),
                        job_id: 7,
                        base_level: 50,
                        online: false,
                        map: "geffen".into(),
                        position_index: 2,
                        hp: 8,
                        max_hp: 9,
                        sp: 10,
                        max_sp: 11,
                        ap: 12,
                        max_ap: 13,
                        ..Default::default()
                    }),
                }),
                GuildIngressPayload::MemberUpdated {
                    guild_id: 7,
                    member: net_contract::dto::GuildMemberInfo {
                        char_id: 43,
                        name: "Thor".into(),
                        job_id: 7,
                        base_level: 50,
                        online: false,
                        map: "geffen".into(),
                        position_index: 2,
                        hp: 8,
                        max_hp: 9,
                        sp: 10,
                        max_sp: 11,
                        ap: 12,
                        max_ap: 13,
                        ..Default::default()
                    },
                },
            ),
            (
                Body::GuildEmblemChanged(net::GuildEmblemChanged {
                    guild_id: 7,
                    emblem_id: 3,
                }),
                GuildIngressPayload::EmblemChanged {
                    guild_id: 7,
                    emblem_id: 3,
                },
            ),
            (
                Body::GuildEmblemData(net::GuildEmblemData {
                    guild_id: 7,
                    emblem_id: 3,
                    data: vec![0x42, 0x4d],
                }),
                GuildIngressPayload::EmblemData {
                    guild_id: 7,
                    emblem_id: 3,
                    data: vec![0x42, 0x4d],
                },
            ),
            (
                Body::GuildDisbanded(net::GuildDisbanded {
                    guild_id: 7,
                    reason: "master left".into(),
                }),
                GuildIngressPayload::Disbanded {
                    guild_id: 7,
                    reason: "master left".into(),
                },
            ),
        ];

        for (body, expected) in cases {
            assert_eq!(guild_payload(body), Some(expected));
        }
    }

    #[test]
    fn guild_scoped_payloads_reject_zero_guild_ids() {
        let bodies = [
            Body::GuildInviteNotify(net::GuildInviteNotify {
                guild_id: 0,
                guild_name: "Invalid".into(),
                inviter_name: "Odin".into(),
                ..Default::default()
            }),
            Body::GuildInfo(net::GuildInfo {
                guild_id: 0,
                name: "Invalid".into(),
                master_char_id: 42,
                emblem_id: 1,
                notice_subject: String::new(),
                notice_body: String::new(),
                positions: vec![],
                members: vec![],
                level: 0,
                exp: 0,
                next_exp: 0,
                skill_points: 0,
                skills: vec![],
                relations: vec![],
                ..Default::default()
            }),
            Body::GuildMemberUpdate(net::GuildMemberUpdate {
                guild_id: 0,
                member: Some(net::GuildMember {
                    char_id: 42,
                    name: "Odin".into(),
                    job_id: 1,
                    base_level: 1,
                    online: true,
                    map: "prontera".into(),
                    position_index: 0,
                    hp: 1,
                    max_hp: 1,
                    sp: 1,
                    max_sp: 1,
                    ap: 0,
                    max_ap: 0,
                    ..Default::default()
                }),
            }),
            Body::GuildEmblemChanged(net::GuildEmblemChanged {
                guild_id: 0,
                emblem_id: 1,
            }),
            Body::GuildEmblemData(net::GuildEmblemData {
                guild_id: 0,
                emblem_id: 1,
                data: vec![0x42, 0x4d],
            }),
            Body::GuildDisbanded(net::GuildDisbanded {
                guild_id: 0,
                reason: "invalid".into(),
            }),
        ];

        for body in bodies {
            assert_eq!(guild_payload(body), None);
        }
    }
}
