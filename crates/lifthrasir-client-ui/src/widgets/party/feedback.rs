//! Party results and lifecycle transitions as colored chat lines, mirroring
//! `announcement.rs::ingest_announcements`.
//!
//! [`PartyActionResulted`] and [`PartyDisbanded`] are UI-only concerns (the roster
//! itself is driven solely by `PartyInfoReceived`/`PartyDisbanded` in `game-engine`'s
//! `PartyState`), so this module owns their entire rendering: a per-`PartyErrorKind`
//! failure table, a per-action success table, lines naming an invited character, and a
//! disband line.

use bevy::prelude::*;
use net_contract::dto::PartyErrorKind;
use net_contract::events::{PartyActionResulted, PartyDisbanded};

use crate::widgets::chat_box::{ChatHistory, append_colored_line};
use crate::widgets::party::PendingPartyInvite;

/// A distinct, human-readable line for every `PartyErrorKind`. `None` shouldn't occur
/// on a `success:false` result, but still gets a generic fallback rather than a panic.
pub fn party_error_text(error: PartyErrorKind) -> &'static str {
    match error {
        PartyErrorKind::None => "Party action failed.",
        PartyErrorKind::NameTaken => "That party name is already taken.",
        PartyErrorKind::AlreadyInParty => "You are already in a party.",
        PartyErrorKind::PartyFull => "The party is full.",
        PartyErrorKind::NotLeader => "Only the party leader can do that.",
        PartyErrorKind::LevelRange => "That player is outside the party's level range.",
        PartyErrorKind::SameAccount => "You cannot invite a character on your own account.",
        PartyErrorKind::TargetOffline => "That player is offline.",
        PartyErrorKind::NotMember => "That player is not in your party.",
        PartyErrorKind::NotSameMap => "That player must be on the same map.",
        PartyErrorKind::BasicSkillRequired => "You need a higher Basic Skill level to do that.",
        PartyErrorKind::InviteDeclined => "Party invitation was declined.",
        PartyErrorKind::Unknown => "Party action failed due to an unknown error.",
    }
}

/// A confirming line for a successful `PartyActionResulted`, keyed by aesir's exact
/// `action` string (`party_handler.ex`: `create`, `invite`, `invite_result`,
/// `invite_response`, `leave`). An unrecognized action still gets a generic confirmation.
pub fn party_success_text(action: &str) -> String {
    match action {
        "create" => "Party created.".to_string(),
        "invite" => "Invite sent.".to_string(),
        "invite_result" => "Party invitation was accepted.".to_string(),
        "invite_response" => "You joined the party.".to_string(),
        "leave" => "You left the party.".to_string(),
        _ => "Party action succeeded.".to_string(),
    }
}

/// The line for `event`, naming the invited character where the server does. Its reply
/// to an answered invite is the same either way, so `declined` tells what was answered.
fn result_text(event: &PartyActionResulted, declined: bool) -> String {
    if declined && event.success && event.action == "invite_response" {
        return "You declined the party invitation.".to_string();
    }
    let name = &event.target_name;
    let named = match (event.action.as_str(), event.success, event.error) {
        _ if name.is_empty() => None,
        ("invite", true, _) => Some(format!("Invite sent to {name}.")),
        ("invite_result", true, _) => Some(format!("{name} accepted your party invitation.")),
        (_, false, PartyErrorKind::InviteDeclined) => {
            Some(format!("{name} declined your party invitation."))
        }
        (_, false, PartyErrorKind::AlreadyInParty) => Some(format!(
            "{name} is in a party or has an invitation to answer."
        )),
        (_, false, PartyErrorKind::PartyFull) => {
            Some(format!("{name} cannot join: the party is full."))
        }
        (_, false, PartyErrorKind::SameAccount) => Some(format!(
            "{name} cannot join: a character of the same account is in the party."
        )),
        _ => None,
    };
    named.unwrap_or_else(|| {
        if event.success {
            party_success_text(&event.action)
        } else {
            party_error_text(event.error).to_string()
        }
    })
}

/// The disband line: the reason in parentheses when the server supplied one.
fn disband_text(reason: &str) -> String {
    if reason.is_empty() {
        "The party has disbanded.".to_string()
    } else {
        format!("The party has disbanded. ({reason})")
    }
}

/// Reads `PartyActionResulted` and `PartyDisbanded` and echoes each as one chat line:
/// green for a success, red for a failure (`party_error_text`), amber for a disband.
pub(crate) fn ingest_party_feedback(
    mut results: MessageReader<PartyActionResulted>,
    mut disbanded: MessageReader<PartyDisbanded>,
    invite: Res<PendingPartyInvite>,
    container: Query<Entity, With<ChatHistory>>,
    asset_server: Res<AssetServer>,
    mut commands: Commands,
) {
    if results.is_empty() && disbanded.is_empty() {
        return;
    }
    let Ok(container) = container.single() else {
        return;
    };
    let font = asset_server.load(lifthrasir_ui::theme::FONT_BODY);

    for event in results.read() {
        let color = if event.success {
            lifthrasir_ui::theme::EMERALD
        } else {
            lifthrasir_ui::theme::BAD
        };
        append_colored_line(
            &mut commands,
            container,
            &result_text(event, invite.declined()),
            color,
            font.clone(),
        );
    }

    for event in disbanded.read() {
        append_colored_line(
            &mut commands,
            container,
            &disband_text(&event.reason),
            lifthrasir_ui::theme::WARN,
            font.clone(),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    const ALL_ERRORS: [PartyErrorKind; 12] = [
        PartyErrorKind::None,
        PartyErrorKind::NameTaken,
        PartyErrorKind::AlreadyInParty,
        PartyErrorKind::PartyFull,
        PartyErrorKind::NotLeader,
        PartyErrorKind::LevelRange,
        PartyErrorKind::SameAccount,
        PartyErrorKind::TargetOffline,
        PartyErrorKind::NotMember,
        PartyErrorKind::NotSameMap,
        PartyErrorKind::BasicSkillRequired,
        PartyErrorKind::Unknown,
    ];

    #[test]
    fn party_error_text_is_distinct_and_nonempty_per_variant() {
        let texts: HashSet<&'static str> =
            ALL_ERRORS.iter().copied().map(party_error_text).collect();
        assert_eq!(texts.len(), ALL_ERRORS.len());
        assert!(texts.iter().all(|text| !text.is_empty()));
    }

    #[test]
    fn party_success_text_maps_known_actions() {
        assert_eq!(party_success_text("create"), "Party created.");
        assert_eq!(party_success_text("invite"), "Invite sent.");
        assert_eq!(
            party_success_text("invite_response"),
            "You joined the party."
        );
        assert_eq!(party_success_text("leave"), "You left the party.");
    }

    #[test]
    fn party_success_text_falls_back_for_unknown_action() {
        assert_eq!(party_success_text("kick"), "Party action succeeded.");
    }

    #[test]
    fn disband_text_includes_reason_only_when_present() {
        assert_eq!(disband_text(""), "The party has disbanded.");
        assert_eq!(
            disband_text("leader left"),
            "The party has disbanded. (leader left)"
        );
    }

    fn ingest_app() -> App {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, AssetPlugin::default()));
        app.init_asset::<Font>();
        app.add_message::<PartyActionResulted>();
        app.add_message::<PartyDisbanded>();
        app.init_resource::<PendingPartyInvite>();
        app.world_mut().spawn(ChatHistory);
        app.add_systems(Update, ingest_party_feedback);
        app
    }

    #[test]
    fn ingest_reports_basic_skill_and_unknown_rejections_as_errors() {
        for (error, expected) in [
            (
                PartyErrorKind::BasicSkillRequired,
                "You need a higher Basic Skill level to do that.",
            ),
            (
                PartyErrorKind::Unknown,
                "Party action failed due to an unknown error.",
            ),
        ] {
            let mut app = ingest_app();
            app.world_mut().write_message(PartyActionResulted {
                action: "create".into(),
                success: false,
                error,
                target_name: String::new(),
            });
            app.update();

            let mut lines = app.world_mut().query::<(&Text, &TextColor)>();
            let (text, color) = lines.single(app.world()).unwrap();
            assert_eq!(text.0, expected);
            assert_eq!(color.0, lifthrasir_ui::theme::BAD);

            app.update();
            assert_eq!(lines.iter(app.world()).count(), 1);
        }
    }

    #[test]
    fn invite_results_name_the_invited_character() {
        use PartyErrorKind::*;
        for (action, error, expected) in [
            ("invite", None, "Invite sent to Odin."),
            (
                "invite_result",
                None,
                "Odin accepted your party invitation.",
            ),
            (
                "invite_result",
                InviteDeclined,
                "Odin declined your party invitation.",
            ),
            (
                "invite_result",
                PartyFull,
                "Odin cannot join: the party is full.",
            ),
            (
                "invite_result",
                SameAccount,
                "Odin cannot join: a character of the same account is in the party.",
            ),
            (
                "invite",
                AlreadyInParty,
                "Odin is in a party or has an invitation to answer.",
            ),
        ] {
            let mut app = ingest_app();
            let success = error == None;
            app.world_mut().write_message(PartyActionResulted {
                action: action.into(),
                success,
                error,
                target_name: "Odin".into(),
            });
            app.update();

            let mut lines = app.world_mut().query::<(&Text, &TextColor)>();
            let (text, color) = lines.single(app.world()).unwrap();
            assert_eq!(text.0, expected);
            let tone = if success {
                lifthrasir_ui::theme::EMERALD
            } else {
                lifthrasir_ui::theme::BAD
            };
            assert_eq!(color.0, tone, "{expected}");
        }
    }

    #[test]
    fn ingest_appends_a_line_per_event() {
        let mut app = ingest_app();
        app.world_mut()
            .resource_mut::<Messages<PartyActionResulted>>()
            .write(PartyActionResulted {
                action: "create".to_string(),
                success: true,
                error: PartyErrorKind::None,
                target_name: String::new(),
            });
        app.world_mut()
            .resource_mut::<Messages<PartyActionResulted>>()
            .write(PartyActionResulted {
                action: "invite".to_string(),
                success: false,
                error: PartyErrorKind::NotLeader,
                target_name: String::new(),
            });
        app.world_mut()
            .resource_mut::<Messages<PartyDisbanded>>()
            .write(PartyDisbanded {
                party_id: 1,
                reason: String::new(),
            });
        app.update();

        let container = app
            .world_mut()
            .query_filtered::<Entity, With<ChatHistory>>()
            .single(app.world())
            .unwrap();
        let lines = app
            .world()
            .get::<Children>(container)
            .map(|c| c.len())
            .unwrap_or(0);
        assert_eq!(lines, 3);
    }
}
