use crate::dto::{PartyErrorKind, PartyMemberInfo};
use bevy::prelude::*;
use bevy_auto_plugin::prelude::auto_add_message;

/// Full party roster, replacing any prior `PartyState`.
#[derive(Message, Debug, Clone)]
#[auto_add_message(plugin = crate::NetContractPlugin)]
pub struct PartyInfoReceived {
    pub party_id: u32,
    pub name: String,
    pub leader_char_id: u32,
    pub exp_share: bool,
    pub item_pickup_share: bool,
    pub members: Vec<PartyMemberInfo>,
}

/// Complete current snapshot for one party member.
#[derive(Message, Debug, Clone)]
#[auto_add_message(plugin = crate::NetContractPlugin)]
pub struct PartyMemberUpdated {
    pub party_id: u32,
    pub member: PartyMemberInfo,
}

/// An incoming invite to join a party, with the party as its members see it so the
/// invitee can judge it before answering.
#[derive(Message, Debug, Clone, Default)]
#[auto_add_message(plugin = crate::NetContractPlugin)]
pub struct PartyInviteNotified {
    pub party_id: u32,
    pub party_name: String,
    pub inviter_name: String,
    /// One of `members`.
    pub inviter_char_id: u32,
    pub leader_char_id: u32,
    pub exp_share: bool,
    pub item_pickup_share: bool,
    pub members: Vec<PartyMemberInfo>,
}

/// Result of an outbound party action (create, invite, respond, leave), or the invited
/// character's later answer (`invite_result`).
#[derive(Message, Debug, Clone)]
#[auto_add_message(plugin = crate::NetContractPlugin)]
pub struct PartyActionResulted {
    pub action: String,
    pub success: bool,
    pub error: PartyErrorKind,
    /// The invited character on `invite` and `invite_result`; empty when unknown.
    pub target_name: String,
}

/// The local player's party was disbanded.
#[derive(Message, Debug, Clone)]
#[auto_add_message(plugin = crate::NetContractPlugin)]
pub struct PartyDisbanded {
    pub party_id: u32,
    pub reason: String,
}
