//! Outbound command Messages (client to server).

use crate::dto::{
    BuyEntry, ChatRoomSettings, HomunculusAction, NavigationTarget, NpcResponse, PetAction,
    SellEntry, StorageKind, VendingBuyLine, VendingCloseTarget, VendingOffer,
};
use crate::state::ZoneSessionGeneration;
use bevy::prelude::*;
use bevy_auto_plugin::prelude::auto_add_message;

/// Action for the authenticated character's sole Homunculus.
#[derive(Message, Debug, Clone, PartialEq, Eq)]
#[auto_add_message(plugin = crate::NetContractPlugin)]
pub struct HomunculusCommand {
    pub generation: ZoneSessionGeneration,
    pub request_id: u64,
    pub action: HomunculusAction,
}

/// Action for the local player's pet, egg list or catch.
#[derive(Message, Debug, Clone, PartialEq, Eq)]
#[auto_add_message(plugin = crate::NetContractPlugin)]
pub struct PetCommand {
    pub generation: ZoneSessionGeneration,
    pub request_id: u64,
    pub action: PetAction,
}

/// What the local player asks of chat rooms. Kick, owner change and settings only
/// work for the owner of the room the player is in.
#[derive(Message, Debug, Clone, PartialEq, Eq)]
#[auto_add_message(plugin = crate::NetContractPlugin)]
pub enum ChatRoomCommand {
    /// Open a room over the player's own head.
    Create(ChatRoomSettings),
    /// `password` is only checked for a room that is not public.
    Join {
        room_id: u32,
        password: String,
    },
    /// Leave the room the player is in.
    Leave,
    Say(String),
    /// Remove the member with this name. They cannot come back to this room.
    Kick(String),
    /// Hand the room to the member with this name.
    MakeOwner(String),
    ChangeSettings(ChatRoomSettings),
}

/// What the local player asks of the quest log.
#[derive(Message, Debug, Clone, PartialEq, Eq)]
#[auto_add_message(plugin = crate::NetContractPlugin)]
pub enum QuestCommand {
    /// Shelve (`false`) or resume (`true`) a quest. The server answers with
    /// `QuestEvent::StateChanged`, and not at all for a completed or unknown quest.
    SetActive { quest_id: u32, active: bool },
}

/// Answer a skill text request. `None` cancels the request.
#[derive(Message, Debug, Clone)]
#[auto_add_message(plugin = crate::NetContractPlugin)]
pub struct SkillTextInputAnswered {
    pub request_id: u64,
    pub raw_text: Option<Vec<u8>>,
}

/// Request to move the local player to a destination cell.
#[derive(Message, Debug, Clone)]
#[auto_add_message(plugin = crate::NetContractPlugin)]
pub struct MoveRequested {
    pub dest_x: u16,
    pub dest_y: u16,
}

/// Ask the server to plan a route to `target`.
#[derive(Message, Debug, Clone)]
#[auto_add_message(plugin = crate::NetContractPlugin)]
pub struct NavigationRequested {
    pub target: NavigationTarget,
    pub flag: u32,
    pub hide_window: bool,
}

/// Ask the server to end the active navigation session.
#[derive(Message, Debug, Clone)]
#[auto_add_message(plugin = crate::NetContractPlugin)]
pub struct NavigationCancelRequested;

/// Request to equip the inventory item at `index` to its worn `location` mask.
#[derive(Message, Debug, Clone)]
#[auto_add_message(plugin = crate::NetContractPlugin)]
pub struct EquipRequested {
    pub index: u16,
    pub location: u32,
}

/// Request to unequip the inventory item at `index`.
#[derive(Message, Debug, Clone)]
#[auto_add_message(plugin = crate::NetContractPlugin)]
pub struct UnequipRequested {
    pub index: u16,
}

/// Request to use (consume) the inventory item at `index`.
#[derive(Message, Debug, Clone)]
#[auto_add_message(plugin = crate::NetContractPlugin)]
pub struct UseRequested {
    pub index: u32,
}

/// Confirm compounding the card in `card_index` into `equipment_index`.
#[derive(Message, Debug, Clone)]
#[auto_add_message(plugin = crate::NetContractPlugin)]
pub struct ComposeCardRequested {
    pub card_index: u32,
    pub equipment_index: u32,
}

/// Request to pick up the ground item identified by `ground_id`.
#[derive(Message, Debug, Clone)]
#[auto_add_message(plugin = crate::NetContractPlugin)]
pub struct PickupRequested {
    pub ground_id: u64,
}

/// Request to say `text` on `channel`. The server knows the speaker, so `text` is
/// the words only.
#[derive(Message, Debug, Clone, Default, PartialEq, Eq)]
#[auto_add_message(plugin = crate::NetContractPlugin)]
pub struct ChatSent {
    pub channel: crate::dto::ChatChannel,
    pub text: String,
    /// Recipient character name; whispers only.
    pub whisper_to: String,
    /// Inventory indices of the linked items: the n-th
    /// [`CHAT_LINK_MARK`](crate::dto::CHAT_LINK_MARK) in `text` shows the n-th.
    pub link_indices: Vec<u32>,
}

/// Request to run a GM command; `command` has no leading `@`.
#[derive(Message, Debug, Clone, PartialEq, Eq)]
#[auto_add_message(plugin = crate::NetContractPlugin)]
pub struct GmCommandSent {
    pub command: String,
}

/// Request to perform an emote identified by `emote_type`.
#[derive(Message, Debug, Clone)]
#[auto_add_message(plugin = crate::NetContractPlugin)]
pub struct EmoteSent {
    pub emote_type: u32,
}

/// Remember the authenticated character's current location as a Warp Portal memo.
#[derive(Message, Debug, Clone, Copy)]
#[auto_add_message(plugin = crate::NetContractPlugin)]
pub struct MemoRequested;

/// Ask for the `/doridori` bonus: the next skill SP recovery is doubled. The server
/// decides who gets it and sends no reply.
#[derive(Message, Debug, Clone, Copy)]
#[auto_add_message(plugin = crate::NetContractPlugin)]
pub struct DoridoriRequested;

/// Close the current NPC shop without submitting a deal.
#[derive(Message, Debug, Clone, Copy)]
#[auto_add_message(plugin = crate::NetContractPlugin)]
pub struct CloseNpcShop {
    pub unit_id: u64,
}

/// Request to cast a single-target skill (`skill_id` at `level`) at `target_id`.
#[derive(Message, Debug, Clone)]
#[auto_add_message(plugin = crate::NetContractPlugin)]
pub struct SkillCastRequested {
    pub skill_id: u32,
    pub level: u32,
    pub target_id: u32,
}

/// Request to cast a ground-targeted skill (`skill_id` at `level`) on cell (`x`, `y`).
#[derive(Message, Debug, Clone)]
#[auto_add_message(plugin = crate::NetContractPlugin)]
pub struct GroundSkillCastRequested {
    pub skill_id: u32,
    pub level: u32,
    pub x: u32,
    pub y: u32,
}

/// Request a basic attack against the entity identified by `target_id`.
#[derive(Message, Debug, Clone)]
#[auto_add_message(plugin = crate::NetContractPlugin)]
pub struct AttackRequested {
    pub target_id: u32,
}

/// Request to sit (`sit == true`) or stand (`sit == false`) the local player.
#[derive(Message, Debug, Clone)]
#[auto_add_message(plugin = crate::NetContractPlugin)]
pub struct SitToggled {
    pub sit: bool,
}

/// Request to allocate `amount` points into the stat identified by `stat_id`.
#[derive(Message, Debug, Clone)]
#[auto_add_message(plugin = crate::NetContractPlugin)]
pub struct StatRaiseRequested {
    pub stat_id: u32,
    pub amount: u32,
}

/// Request to learn (raise a level of) the skill identified by `skill_id`.
#[derive(Message, Debug, Clone)]
#[auto_add_message(plugin = crate::NetContractPlugin)]
pub struct LearnSkillRequested {
    pub skill_id: u32,
}

/// Request the display name of the entity identified by `gid`.
#[derive(Message, Debug, Clone)]
#[auto_add_message(plugin = crate::NetContractPlugin)]
pub struct NameRequested {
    pub gid: u32,
}

/// Request to select the character in the given char-list `slot`.
#[derive(Message, Debug, Clone)]
#[auto_add_message(plugin = crate::NetContractPlugin)]
pub struct SelectCharacter {
    pub slot: u32,
}

/// Request to create a character; the domain flattens and validates the form first.
#[derive(Message, Debug, Clone)]
#[auto_add_message(plugin = crate::NetContractPlugin)]
pub struct CreateCharacter {
    pub name: String,
    pub slot: u32,
    pub hair_color: u32,
    pub hair_style: u32,
    pub starting_job: u32,
    pub sex: u32,
}

/// Request to delete the character identified by `char_id`.
#[derive(Message, Debug, Clone)]
#[auto_add_message(plugin = crate::NetContractPlugin)]
pub struct DeleteCharacter {
    pub char_id: u32,
}

/// Request a fresh character list from the char server.
#[derive(Message, Debug, Clone)]
#[auto_add_message(plugin = crate::NetContractPlugin)]
pub struct RefreshCharacterList;

/// Locally configured identity for login and every subsequent server handoff.
#[derive(Debug, Clone)]
pub enum ServerTrust {
    Development,
    PublicCa {
        server_name: String,
    },
    PrivateCa {
        server_name: String,
        ca_pem: Vec<u8>,
    },
}

/// Request to open the login-server connection and begin the login handshake.
#[derive(Message, Debug, Clone)]
#[auto_add_message(plugin = crate::NetContractPlugin)]
pub struct ConnectLogin {
    pub address: String,
    pub trust: ServerTrust,
    pub username: String,
    pub password: String,
    pub client_version: u32,
    pub build: String,
}

/// Request to open the char-server connection and begin the char-session handshake.
#[derive(Message, Debug, Clone)]
#[auto_add_message(plugin = crate::NetContractPlugin)]
pub struct ConnectCharServer {
    pub address: String,
    pub account_id: u32,
    pub login_id1: u32,
    pub login_id2: u32,
    pub sex: u32,
}

/// Request to open the zone-server connection and begin the zone handshake.
#[derive(Message, Debug, Clone)]
#[auto_add_message(plugin = crate::NetContractPlugin)]
pub struct ConnectZone {
    pub address: String,
    pub account_id: u32,
    pub login_id1: u32,
    pub login_id2: u32,
    pub sex: u32,
    pub char_id: u32,
    pub zone_auth_token: Vec<u8>,
    pub map_name: String,
}

/// Request to end the account session: close every server connection.
#[derive(Message, Debug, Clone)]
#[auto_add_message(plugin = crate::NetContractPlugin)]
pub struct Logout;

/// Request to abandon the active zone session (e.g. on return to the login screen).
#[derive(Message, Debug, Clone)]
#[auto_add_message(plugin = crate::NetContractPlugin)]
pub struct LeaveZone;

/// Domain to adapter readiness signal: the local map asset finished loading.
#[derive(Message, Debug, Clone)]
#[auto_add_message(plugin = crate::NetContractPlugin)]
pub struct LocalMapLoaded;

/// Domain to adapter readiness signal: the local player entity exists.
#[derive(Message, Debug, Clone)]
#[auto_add_message(plugin = crate::NetContractPlugin)]
pub struct LocalPlayerReady;

/// Request to start an NPC dialogue with the NPC identified by `npc_id` (gid).
#[derive(Message, Debug, Clone)]
#[auto_add_message(plugin = crate::NetContractPlugin)]
pub struct TalkToNpc {
    pub npc_id: u32,
}

/// Respond to the active NPC dialogue frame for `npc_id`.
#[derive(Message, Debug, Clone)]
#[auto_add_message(plugin = crate::NetContractPlugin)]
pub struct RespondToNpc {
    pub npc_id: u32,
    pub response: NpcResponse,
}

/// Request to buy `items` from the shop NPC identified by `unit_id`.
#[derive(Message, Debug, Clone)]
#[auto_add_message(plugin = crate::NetContractPlugin)]
pub struct BuyFromShop {
    pub unit_id: u64,
    pub items: Vec<BuyEntry>,
}

/// Request to sell `items` to the shop NPC identified by `unit_id`.
#[derive(Message, Debug, Clone)]
#[auto_add_message(plugin = crate::NetContractPlugin)]
pub struct SellToShop {
    pub unit_id: u64,
    pub items: Vec<SellEntry>,
}

/// Request to respawn after death: `type_ == 0` at the save point, `type_ == 1` to char select.
#[derive(Message, Debug, Clone)]
#[auto_add_message(plugin = crate::NetContractPlugin)]
pub struct RespawnRequested {
    pub type_: u32,
}

/// Request to mount (`mount == true`) or unmount the pushcart.
#[derive(Message, Debug, Clone)]
#[auto_add_message(plugin = crate::NetContractPlugin)]
pub struct MountCart {
    pub mount: bool,
}

/// Request to mount (`mount == true`) or unmount the Peco Peco.
#[derive(Message, Debug, Clone)]
#[auto_add_message(plugin = crate::NetContractPlugin)]
pub struct MountPeco {
    pub mount: bool,
}

/// Request to hide (`hidden == true`) or show the local player's worn costumes for
/// everyone. The server saves the choice and answers with `CostumesHiddenChanged`.
#[derive(Message, Debug, Clone, Copy, PartialEq, Eq)]
#[auto_add_message(plugin = crate::NetContractPlugin)]
pub struct HideCostumesRequested {
    pub hidden: bool,
}

/// Request to move `amount` of the inventory item at `inventory_index` into the cart.
#[derive(Message, Debug, Clone)]
#[auto_add_message(plugin = crate::NetContractPlugin)]
pub struct MoveToCart {
    pub inventory_index: u16,
    pub amount: u16,
}

/// Request to move `amount` of the cart item at `cart_index` back into the inventory.
#[derive(Message, Debug, Clone)]
#[auto_add_message(plugin = crate::NetContractPlugin)]
pub struct MoveFromCart {
    pub cart_index: u16,
    pub amount: u16,
}

/// Request to deposit `amount` of an inventory item into Storage.
#[derive(Message, Debug, Clone)]
#[auto_add_message(plugin = crate::NetContractPlugin)]
pub struct DepositStorageItem {
    pub kind: StorageKind,
    pub inventory_index: u32,
    pub amount: u32,
}

/// Request to withdraw `amount` of a Storage item into the inventory.
#[derive(Message, Debug, Clone)]
#[auto_add_message(plugin = crate::NetContractPlugin)]
pub struct WithdrawStorageItem {
    pub kind: StorageKind,
    pub storage_index: u32,
    pub amount: u32,
}

/// Request to close the active Storage session.
#[derive(Message, Debug, Clone)]
#[auto_add_message(plugin = crate::NetContractPlugin)]
pub struct CloseStorage {
    pub kind: StorageKind,
}

/// Request to create a party named `name`.
#[derive(Message, Debug, Clone)]
#[auto_add_message(plugin = crate::NetContractPlugin)]
pub struct PartyCreateRequested {
    pub name: String,
}

/// Request to invite a player to the local player's party; exactly one of
/// `target_char_id` / `target_name` is populated, the other left `0` / `""`.
#[derive(Message, Debug, Clone)]
#[auto_add_message(plugin = crate::NetContractPlugin)]
pub struct PartyInviteRequested {
    pub target_char_id: u32,
    pub target_name: String,
}

/// Respond to a pending invite for `party_id`: accept or decline.
#[derive(Message, Debug, Clone)]
#[auto_add_message(plugin = crate::NetContractPlugin)]
pub struct PartyInviteResponded {
    pub party_id: u32,
    pub accept: bool,
}

/// Request to leave the local player's current party.
#[derive(Message, Debug, Clone)]
#[auto_add_message(plugin = crate::NetContractPlugin)]
pub struct PartyLeaveRequested;

/// Request to kick a member from the local player's party.
#[derive(Message, Debug, Clone)]
#[auto_add_message(plugin = crate::NetContractPlugin)]
pub struct PartyKickRequested {
    pub target_char_id: u32,
}

/// Request to set both party options (exp share / item pickup share) as full desired state.
#[derive(Message, Debug, Clone)]
#[auto_add_message(plugin = crate::NetContractPlugin)]
pub struct PartyOptionsRequested {
    pub exp_share: bool,
    pub item_pickup_share: bool,
}

/// Request to transfer party leadership to `target_char_id`.
#[derive(Message, Debug, Clone)]
#[auto_add_message(plugin = crate::NetContractPlugin)]
pub struct PartyLeaderRequested {
    pub target_char_id: u32,
}

/// Request to create a guild named `name`.
#[derive(Message, Debug, Clone)]
#[auto_add_message(plugin = crate::NetContractPlugin)]
pub struct GuildCreateRequested {
    pub name: String,
}

/// Request to invite a player to the local player's guild; exactly one of
/// `target_char_id` / `target_name` is populated, the other left `0` / `""`.
#[derive(Message, Debug, Clone)]
#[auto_add_message(plugin = crate::NetContractPlugin)]
pub struct GuildInviteRequested {
    pub target_char_id: u32,
    pub target_name: String,
}

/// Respond to a pending invite for `guild_id`: accept or decline.
#[derive(Message, Debug, Clone)]
#[auto_add_message(plugin = crate::NetContractPlugin)]
pub struct GuildInviteResponded {
    pub guild_id: u32,
    pub accept: bool,
}

/// Request to leave the local player's current guild.
#[derive(Message, Debug, Clone)]
#[auto_add_message(plugin = crate::NetContractPlugin)]
pub struct GuildLeaveRequested;

/// Request to expel a guild member for the supplied reason.
#[derive(Message, Debug, Clone)]
#[auto_add_message(plugin = crate::NetContractPlugin)]
pub struct GuildExpelRequested {
    pub target_char_id: u32,
    pub reason: String,
}

/// Request to edit a fixed guild position slot.
#[derive(Message, Debug, Clone)]
#[auto_add_message(plugin = crate::NetContractPlugin)]
pub struct GuildPositionEditRequested {
    pub index: u32,
    pub name: String,
    pub can_invite: bool,
    pub can_expel: bool,
    pub tax: Option<u32>,
    pub can_storage: Option<bool>,
    /// `None` leaves the position's notice permission unchanged.
    pub can_notice: Option<bool>,
    /// `None` leaves the position's relations permission unchanged.
    pub can_relations: Option<bool>,
}

/// Request to spend one guild skill point on `skill_id`.
#[derive(Message, Debug, Clone)]
#[auto_add_message(plugin = crate::NetContractPlugin)]
pub struct GuildSkillUpRequested {
    pub skill_id: u32,
}

/// Request an alliance with a character's guild.
#[derive(Message, Debug, Clone)]
#[auto_add_message(plugin = crate::NetContractPlugin)]
pub struct GuildAllianceRequested {
    pub target_char_id: u32,
    pub target_name: String,
}

/// Respond to an alliance request from `guild_id`.
#[derive(Message, Debug, Clone)]
#[auto_add_message(plugin = crate::NetContractPlugin)]
pub struct GuildAllianceResponded {
    pub guild_id: u32,
    pub accept: bool,
}

/// Request to break the alliance with `guild_id`.
#[derive(Message, Debug, Clone)]
#[auto_add_message(plugin = crate::NetContractPlugin)]
pub struct GuildAllianceBreakRequested {
    pub guild_id: u32,
}

/// Request antagonist status against a character's guild.
#[derive(Message, Debug, Clone)]
#[auto_add_message(plugin = crate::NetContractPlugin)]
pub struct GuildAntagonistRequested {
    pub target_char_id: u32,
    pub target_name: String,
}

/// Request to remove the antagonist relation with `guild_id`.
#[derive(Message, Debug, Clone)]
#[auto_add_message(plugin = crate::NetContractPlugin)]
pub struct GuildAntagonistRemoveRequested {
    pub guild_id: u32,
}

/// Request to assign a guild member to a fixed position slot.
#[derive(Message, Debug, Clone)]
#[auto_add_message(plugin = crate::NetContractPlugin)]
pub struct GuildMemberPositionRequested {
    pub target_char_id: u32,
    pub index: u32,
}

/// Request to replace the guild notice.
#[derive(Message, Debug, Clone)]
#[auto_add_message(plugin = crate::NetContractPlugin)]
pub struct GuildNoticeEditRequested {
    pub subject: String,
    pub body: String,
}

/// Request to upload the original guild emblem bytes.
#[derive(Message, Debug, Clone)]
#[auto_add_message(plugin = crate::NetContractPlugin)]
pub struct GuildEmblemUploadRequested {
    pub data: Vec<u8>,
}

/// Request the exact emblem version for a guild.
#[derive(Message, Debug, Clone)]
#[auto_add_message(plugin = crate::NetContractPlugin)]
pub struct GuildEmblemFetchRequested {
    pub guild_id: u32,
    pub emblem_id: u32,
}

/// The player's answer to a pending
/// [`SkillMenuOffered`](crate::events::SkillMenuOffered). `src_skill_id` must
/// echo the offer or the server drops the reply; `selected_id` must be one of
/// the offered ids. Backing out sets `cancel`, which the server reads instead of
/// `selected_id` — inventory-slot menus offer slot `0`, so no id can double as a
/// cancel sentinel. `extra_ids` carries up to three
/// catalyst item ids (forging star crumbs / elemental stones) and is empty for
/// every other menu.
#[derive(Message, Debug, Clone, PartialEq, Eq)]
#[auto_add_message(plugin = crate::NetContractPlugin)]
pub struct AnswerSkillMenu {
    pub src_skill_id: u32,
    pub selected_id: u32,
    pub extra_ids: Vec<u32>,
    /// The player dismissed the menu; `selected_id` is ignored when set.
    pub cancel: bool,
}

/// Client-to-server request to trade with the character identified by `target_char_id`.
#[derive(Message, Debug, Clone)]
#[auto_add_message(plugin = crate::NetContractPlugin)]
pub struct RequestTrade {
    pub target_char_id: u32,
}

/// Client-to-server answer to a pending trade request.
#[derive(Message, Debug, Clone)]
#[auto_add_message(plugin = crate::NetContractPlugin)]
pub struct RespondTrade {
    pub accept: bool,
}

/// Client-to-server request to offer `amount` of the inventory item at `index`.
#[derive(Message, Debug, Clone)]
#[auto_add_message(plugin = crate::NetContractPlugin)]
pub struct AddTradeItem {
    pub index: u32,
    pub amount: u32,
}

/// Client-to-server request to remove the offered item at inventory `index`.
#[derive(Message, Debug, Clone)]
#[auto_add_message(plugin = crate::NetContractPlugin)]
pub struct RemoveTradeItem {
    pub index: u32,
}

/// Client-to-server request to offer `amount` zeny.
#[derive(Message, Debug, Clone)]
#[auto_add_message(plugin = crate::NetContractPlugin)]
pub struct SetTradeZeny {
    pub amount: u64,
}

/// Client-to-server request to lock the local player's offer.
#[derive(Message, Debug, Clone)]
#[auto_add_message(plugin = crate::NetContractPlugin)]
pub struct LockTrade;

/// Client-to-server request to confirm the locked trade.
#[derive(Message, Debug, Clone)]
#[auto_add_message(plugin = crate::NetContractPlugin)]
pub struct ConfirmTrade;

/// Client-to-server request to cancel the trade.
#[derive(Message, Debug, Clone)]
#[auto_add_message(plugin = crate::NetContractPlugin)]
pub struct CancelTrade;

/// Submit listings against a paid server setup grant without recasting the skill.
#[derive(Message, Debug, Clone, PartialEq, Eq)]
#[auto_add_message(plugin = crate::NetContractPlugin)]
pub struct OpenVendingRequested {
    pub request_id: u64,
    pub setup_id: String,
    pub title: String,
    pub entries: Vec<VendingOffer>,
}

/// Browse one displayed shop; an absent expected ID is only for owner recovery.
#[derive(Message, Debug, Clone, PartialEq, Eq)]
#[auto_add_message(plugin = crate::NetContractPlugin)]
pub struct ListVendingRequested {
    pub request_id: u64,
    pub vendor_unit_id: u64,
    pub expected_shop_id: Option<String>,
}

/// Confirm quantities and quoted unit prices against one particular shop.
#[derive(Message, Debug, Clone, PartialEq, Eq)]
#[auto_add_message(plugin = crate::NetContractPlugin)]
pub struct PurchaseVendingRequested {
    pub request_id: u64,
    pub vendor_unit_id: u64,
    pub shop_id: String,
    pub items: Vec<VendingBuyLine>,
}

/// Cancel a particular setup or close a particular owned shop, never its replacement.
#[derive(Message, Debug, Clone, PartialEq, Eq)]
#[auto_add_message(plugin = crate::NetContractPlugin)]
pub struct CloseVendingRequested {
    pub request_id: u64,
    pub target: VendingCloseTarget,
}
