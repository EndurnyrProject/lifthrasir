use bevy::prelude::*;
use bevy_auto_plugin::prelude::auto_add_system;

use lifthrasir_assets::catalogs::item::registry::ItemDb;
use net_contract::events::{
    ChatNotice, LearnSkillResultReceived, ProductionResult, RespawnResultReceived, SkillCastFailed,
    SkillCastFailureReason,
};

fn cast_failure_message(
    reason: SkillCastFailureReason,
    detail: u32,
    item_db: Option<&ItemDb>,
) -> String {
    match reason {
        SkillCastFailureReason::MissingCatalyst => {
            "You are missing a catalyst required to cast this skill."
        }
        SkillCastFailureReason::InsufficientSp => "You do not have enough SP.",
        SkillCastFailureReason::InsufficientZeny => "You do not have enough zeny.",
        // Also the answer to a plain bow attack without arrows.
        SkillCastFailureReason::NoAmmo => "You do not have the ammunition for this.",
        SkillCastFailureReason::NeedMoreAmmo => "You do not have enough ammunition.",
        SkillCastFailureReason::OnCooldown => "This skill is still on cooldown.",
        SkillCastFailureReason::InvalidTarget => "You cannot cast this skill on that target.",
        SkillCastFailureReason::NotLearned => "You have not learned this skill.",
        SkillCastFailureReason::OutOfRange => "The target is out of range.",
        SkillCastFailureReason::Busy => "You cannot cast a skill right now.",
        SkillCastFailureReason::WrongWeapon => "You need a different weapon to cast this skill.",
        SkillCastFailureReason::VersusMapOnly => "This skill can only be used in versus areas.",
        SkillCastFailureReason::NpcNearby => "An NPC is too close.",
        SkillCastFailureReason::Overweight => "You are carrying too much weight.",
        SkillCastFailureReason::ToTarget => "This skill cannot be used on that target.",
        SkillCastFailureReason::HpInsufficient => "Your HP is too high to cast this skill.",
        SkillCastFailureReason::Spirits if detail > 0 => {
            return format!("You need {detail} spirit spheres to cast this skill.");
        }
        SkillCastFailureReason::Spirits => "You do not have enough spirit spheres.",
        SkillCastFailureReason::Cart => "You need a pushcart to cast this skill.",
        SkillCastFailureReason::NeedEquipment if detail > 0 => {
            let name = item_db
                .and_then(|db| db.name(detail, true))
                .map(str::to_string)
                .unwrap_or_else(|| format!("item #{detail}"));
            return format!("You need {name} equipped to cast this skill.");
        }
        SkillCastFailureReason::NeedEquipment => "You need the required equipment equipped.",
        // The server sends the same refusal for a low level, a mute and emote flooding.
        SkillCastFailureReason::BasicSkillLevel if detail == 1 => {
            "You cannot use emotes right now. They need Basic Skill level 2 and a short pause between them."
        }
        SkillCastFailureReason::BasicSkillLevel if detail == 2 => {
            "You need Basic Skill level 3 to sit down."
        }
        SkillCastFailureReason::BasicSkillLevel => "Your Basic Skill level is too low.",
        SkillCastFailureReason::Coins if detail > 0 => {
            return format!("You need {detail} coins to cast this skill.");
        }
        SkillCastFailureReason::Coins => "You do not have enough coins.",
        SkillCastFailureReason::FullyProtected => {
            "The target's equipment is fully protected and cannot be stripped."
        }
        // The server sends one reason for all three.
        SkillCastFailureReason::ProductionFailed => {
            "The item could not be made: missing materials, no room for it, or a failed attempt."
        }
        SkillCastFailureReason::Failed => "The skill failed.",
        SkillCastFailureReason::Unspecified => "The skill cast failed.",
    }
    .to_string()
}

#[auto_add_system(
    plugin = crate::domain::world::plugin::ZoneDomainAutoPlugin,
    schedule = Update
)]
pub fn report_skill_cast_failure(
    mut failures: MessageReader<SkillCastFailed>,
    mut chat: MessageWriter<ChatNotice>,
    item_db: Option<Res<ItemDb>>,
) {
    for failure in failures.read() {
        chat.write(ChatNotice {
            error: false,
            message: cast_failure_message(failure.reason, failure.detail, item_db.as_deref()),
        });
    }
}

#[auto_add_system(
    plugin = crate::domain::world::plugin::ZoneDomainAutoPlugin,
    schedule = Update
)]
pub fn report_learn_skill_reject(
    mut results: MessageReader<LearnSkillResultReceived>,
    mut chat: MessageWriter<ChatNotice>,
) {
    for result in results.read() {
        if result.ok {
            continue;
        }

        chat.write(ChatNotice {
            error: false,
            message: format!("Cannot learn skill (reason {})", result.reason),
        });
    }
}

/// Tells the player why the server kept them in the game after they asked to leave.
#[auto_add_system(
    plugin = crate::domain::world::plugin::ZoneDomainAutoPlugin,
    schedule = Update
)]
pub fn report_respawn_refusal(
    mut results: MessageReader<RespawnResultReceived>,
    mut chat: MessageWriter<ChatNotice>,
) {
    for result in results.read().filter(|result| !result.ok) {
        let message = match result.type_ {
            1 => {
                "You cannot return to character select while hidden or within 10 seconds of combat."
            }
            _ => "You cannot respawn right now.",
        };
        chat.write(ChatNotice {
            error: true,
            message: message.into(),
        });
    }
}

/// Report the outcome of an item-production attempt (forging, brewing, ...).
/// The produced item arrives through the normal inventory updates; this is
/// only the player-facing line.
#[auto_add_system(
    plugin = crate::domain::world::plugin::ZoneDomainAutoPlugin,
    schedule = Update
)]
pub fn report_production_result(
    mut results: MessageReader<ProductionResult>,
    mut chat: MessageWriter<ChatNotice>,
    item_db: Option<Res<ItemDb>>,
) {
    for result in results.read() {
        let name = item_db
            .as_ref()
            .and_then(|db| db.name(result.item_id, true))
            .map(str::to_string)
            .unwrap_or_else(|| format!("item #{}", result.item_id));
        let message = if result.success {
            format!("You successfully created {name}.")
        } else {
            format!("You failed to create {name}.")
        };

        chat.write(ChatNotice {
            error: false,
            message,
        });
    }
}

/// Display server rejection notices without changing authoritative gameplay state.
#[auto_add_system(
    plugin = crate::domain::world::plugin::ZoneDomainAutoPlugin,
    schedule = Update
)]
pub fn report_gameplay_feedback(
    mut failures: MessageReader<net_contract::events::InventoryAddRejected>,
    mut notices: MessageReader<net_contract::events::GameplayNoticeReceived>,
    mut chat: MessageWriter<ChatNotice>,
) {
    use net_contract::dto::{GameplayNoticeKind as Notice, ItemAddFailure as Failure};
    for failure in failures.read() {
        let message = match failure.reason {
            Failure::Invalid => "This item could not be added to your inventory.".into(),
            Failure::Overweight => "You cannot carry the item: too much weight.".into(),
            Failure::Item => "You cannot carry this item.".into(),
            Failure::TooManyItems => "You cannot carry any more inventory items.".into(),
            Failure::TooManyOfItem => "You cannot carry any more of this item.".into(),
            Failure::RefusedTime => "This item cannot be obtained at this time.".into(),
            Failure::StackLimit => "This item would exceed its stack limit.".into(),
            Failure::Unknown(code) => format!("Cannot add item to inventory (reason {code})."),
        };
        chat.write(ChatNotice {
            error: false,
            message,
        });
    }
    for notice in notices.read() {
        let message = match notice.kind {
            Notice::Busy => "You are busy and cannot do that right now.".into(),
            Notice::ImpossibleSkillArea => {
                "^00FFFFThis skill cannot be used in this area.^000000".into()
            }
            Notice::CannotEquipItem => {
                "^FF0000You cannot change equipment right now.^000000".into()
            }
            Notice::MapCannotTeleport => "Teleporting is not allowed on this map.".into(),
            Notice::MapCannotMemo => "You cannot memorize a location on this map.".into(),
            Notice::MapCannotUseSkill => "This skill cannot be used on this map.".into(),
            Notice::NoFreeInventorySlot => {
                "^FF0000No free inventory slot for this item.^000000".into()
            }
            Notice::GospelCleanse => "Battle Chant: all negative statuses removed.".into(),
            Notice::GospelStatusImmunity => "Battle Chant: you are immune to all statuses.".into(),
            Notice::GospelMaxHp => "Battle Chant: Max HP +100%.".into(),
            Notice::GospelMaxSp => "Battle Chant: Max SP +100%.".into(),
            Notice::GospelAllStats => "Battle Chant: all stats +20.".into(),
            Notice::GospelHolyWeapon => {
                "Battle Chant: your weapon is enchanted with the Holy element.".into()
            }
            Notice::GospelHolyArmor => {
                "Battle Chant: your armor is enchanted with the Holy element.".into()
            }
            Notice::GospelDef => "Battle Chant: DEF +25%.".into(),
            Notice::GospelAtk => "Battle Chant: ATK +100%.".into(),
            Notice::GospelHitFlee => "Battle Chant: HIT and Flee +50.".into(),
            Notice::Unknown(code) => format!("Server notice (code {code})."),
        };
        chat.write(ChatNotice {
            error: false,
            message,
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gameplay_feedback_keeps_notice_colors_and_unknown_codes() {
        use net_contract::{
            dto::{GameplayNoticeKind as Notice, ItemAddFailure},
            events::{GameplayNoticeReceived, InventoryAddRejected},
        };
        let mut app = App::new();
        app.add_message::<GameplayNoticeReceived>()
            .add_message::<InventoryAddRejected>()
            .add_message::<ChatNotice>()
            .add_systems(Update, report_gameplay_feedback);
        for kind in [
            Notice::ImpossibleSkillArea,
            Notice::CannotEquipItem,
            Notice::Unknown(-23),
        ] {
            app.world_mut()
                .write_message(GameplayNoticeReceived { kind });
        }
        app.world_mut().write_message(InventoryAddRejected {
            reason: ItemAddFailure::Overweight,
        });
        app.update();
        let lines: Vec<_> = app
            .world()
            .resource::<Messages<ChatNotice>>()
            .iter_current_update_messages()
            .map(|line| line.message.as_str())
            .collect();
        assert_eq!(lines.len(), 4);
        assert!(
            lines
                .iter()
                .any(|line| line.starts_with("^00FFFF") && line.contains("area"))
        );
        assert!(
            lines
                .iter()
                .any(|line| line.starts_with("^FF0000") && line.contains("equip"))
        );
        assert!(lines.iter().any(|line| line.contains("-23")));
        assert!(lines.iter().any(|line| line.contains("weight")));
    }

    #[test]
    fn inventory_slot_notice_explains_the_failure_in_red() {
        use net_contract::events::{GameplayNoticeReceived, InventoryAddRejected};

        let mut app = App::new();
        app.add_message::<GameplayNoticeReceived>()
            .add_message::<InventoryAddRejected>()
            .add_message::<ChatNotice>()
            .add_systems(Update, report_gameplay_feedback);
        app.world_mut().write_message(GameplayNoticeReceived {
            kind: net_contract::dto::GameplayNoticeKind::NoFreeInventorySlot,
        });
        app.update();

        let chat = app.world().resource::<Messages<ChatNotice>>();
        let lines: Vec<_> = chat.iter_current_update_messages().collect();
        assert_eq!(lines.len(), 1);
        assert_eq!(
            lines[0].message,
            "^FF0000No free inventory slot for this item.^000000"
        );
    }

    fn production_chat(result: ProductionResult, item_db: Option<ItemDb>) -> Vec<ChatNotice> {
        let mut app = App::new();
        app.add_message::<ProductionResult>()
            .add_message::<ChatNotice>()
            .add_systems(Update, report_production_result);
        if let Some(db) = item_db {
            app.insert_resource(db);
        }

        app.world_mut()
            .resource_mut::<Messages<ProductionResult>>()
            .write(result);
        app.update();

        app.world()
            .resource::<Messages<ChatNotice>>()
            .iter_current_update_messages()
            .cloned()
            .collect()
    }

    fn item_db_with(id: u32, name: &str) -> ItemDb {
        let mut data = lifthrasir_data::ItemData::default();
        data.items.insert(
            id,
            lifthrasir_data::ItemInfo {
                identified_name: name.to_string(),
                ..Default::default()
            },
        );
        ItemDb::from_item_data(data)
    }

    #[test]
    fn success_names_the_produced_item() {
        let msgs = production_chat(
            ProductionResult {
                success: true,
                item_id: 1201,
            },
            Some(item_db_with(1201, "Knife")),
        );

        assert_eq!(msgs.len(), 1);
        assert!(!msgs[0].error);
        assert_eq!(msgs[0].message, "You successfully created Knife.");
    }

    #[test]
    fn failure_names_the_produced_item() {
        let msgs = production_chat(
            ProductionResult {
                success: false,
                item_id: 1201,
            },
            Some(item_db_with(1201, "Knife")),
        );

        assert_eq!(msgs.len(), 1);
        assert_eq!(msgs[0].message, "You failed to create Knife.");
    }

    #[test]
    fn unknown_item_falls_back_to_the_id() {
        let msgs = production_chat(
            ProductionResult {
                success: true,
                item_id: 999,
            },
            None,
        );

        assert_eq!(msgs.len(), 1);
        assert_eq!(msgs[0].message, "You successfully created item #999.");
    }

    fn run_with(result: LearnSkillResultReceived) -> Vec<ChatNotice> {
        let mut app = App::new();
        app.add_message::<LearnSkillResultReceived>()
            .add_message::<ChatNotice>()
            .add_systems(Update, report_learn_skill_reject);

        app.world_mut()
            .resource_mut::<Messages<LearnSkillResultReceived>>()
            .write(result);

        app.update();

        app.world()
            .resource::<Messages<ChatNotice>>()
            .iter_current_update_messages()
            .cloned()
            .collect()
    }

    #[test]
    fn reject_writes_one_chat_line() {
        let msgs = run_with(LearnSkillResultReceived {
            skill_id: 40,
            ok: false,
            reason: 3,
        });

        assert_eq!(msgs.len(), 1);
        assert!(!msgs[0].error);
        assert_eq!(msgs[0].message, "Cannot learn skill (reason 3)");
    }

    #[test]
    fn ok_writes_nothing() {
        let msgs = run_with(LearnSkillResultReceived {
            skill_id: 40,
            ok: true,
            reason: 0,
        });

        assert!(msgs.is_empty());
    }

    #[test]
    fn only_a_refused_character_select_is_reported() {
        let mut app = App::new();
        app.add_message::<RespawnResultReceived>()
            .add_message::<ChatNotice>()
            .add_systems(Update, report_respawn_refusal);
        for ok in [true, false] {
            app.world_mut()
                .write_message(RespawnResultReceived { type_: 1, ok });
        }
        app.update();

        let chat = app.world().resource::<Messages<ChatNotice>>();
        let lines: Vec<_> = chat.iter_current_update_messages().collect();
        assert_eq!(lines.len(), 1);
        assert!(lines[0].error);
        assert!(lines[0].message.contains("character select"));
    }

    #[test]
    fn cast_failure_reports_required_spheres_and_equipment() {
        let mut app = App::new();
        app.add_message::<SkillCastFailed>()
            .add_message::<ChatNotice>()
            .insert_resource(item_db_with(1201, "Knife"))
            .add_systems(Update, report_skill_cast_failure);
        for (reason, detail) in [
            (SkillCastFailureReason::Spirits, 5),
            (SkillCastFailureReason::NeedEquipment, 1201),
            (SkillCastFailureReason::NeedEquipment, 999),
            (SkillCastFailureReason::Spirits, 0),
            (SkillCastFailureReason::NeedEquipment, 0),
        ] {
            app.world_mut().write_message(SkillCastFailed {
                skill_id: 12,
                reason,
                detail,
            });
        }
        app.update();

        let chat = app.world().resource::<Messages<ChatNotice>>();
        let messages: Vec<_> = chat
            .iter_current_update_messages()
            .map(|m| m.message.as_str())
            .collect();
        assert_eq!(
            messages,
            vec![
                "You need 5 spirit spheres to cast this skill.",
                "You need Knife equipped to cast this skill.",
                "You need item #999 equipped to cast this skill.",
                "You do not have enough spirit spheres.",
                "You need the required equipment equipped.",
            ]
        );
        app.update();
        assert_eq!(
            app.world()
                .resource::<Messages<ChatNotice>>()
                .iter_current_update_messages()
                .count(),
            0
        );

        app.world_mut().remove_resource::<ItemDb>();
        app.world_mut().write_message(SkillCastFailed {
            skill_id: 12,
            reason: SkillCastFailureReason::NeedEquipment,
            detail: 1201,
        });
        app.update();
        let chat = app.world().resource::<Messages<ChatNotice>>();
        let messages: Vec<_> = chat.iter_current_update_messages().collect();
        assert_eq!(messages.len(), 1);
        assert_eq!(
            messages[0].message,
            "You need item #1201 equipped to cast this skill."
        );
    }

    #[test]
    fn coin_shortfall_names_the_required_count() {
        let message = |detail| cast_failure_message(SkillCastFailureReason::Coins, detail, None);

        assert_eq!(message(5), "You need 5 coins to cast this skill.");
        assert_eq!(message(0), "You do not have enough coins.");
    }

    #[test]
    fn basic_skill_refusal_names_the_refused_action() {
        let message =
            |detail| cast_failure_message(SkillCastFailureReason::BasicSkillLevel, detail, None);

        assert!(message(1).contains("emotes"));
        assert!(message(2).contains("sit down"));
        assert_eq!(message(0), "Your Basic Skill level is too low.");
    }

    #[test]
    fn missing_catalyst_reports_chat_feedback() {
        let mut app = App::new();
        app.add_message::<SkillCastFailed>()
            .add_message::<ChatNotice>()
            .add_systems(Update, report_skill_cast_failure);

        app.world_mut()
            .resource_mut::<Messages<SkillCastFailed>>()
            .write(SkillCastFailed {
                skill_id: 12,
                reason: SkillCastFailureReason::MissingCatalyst,
                detail: 0,
            });

        app.update();

        let chat = app.world().resource::<Messages<ChatNotice>>();
        let messages: Vec<_> = chat.iter_current_update_messages().collect();
        assert_eq!(messages.len(), 1);
        assert_eq!(
            messages[0].message,
            "You are missing a catalyst required to cast this skill."
        );
    }
}
