use bevy::prelude::*;
use bevy_auto_plugin::prelude::auto_add_message;

use crate::dto::{
    ItemOption, SkillUnitCellState, SkillUnitDespawnReason, SkillUnitGroupState,
    SkillUnitUpdateReason,
};

/// Zone entry accepted: AID folded into EnterAck (collapses ZC_ACCEPT_ENTER + ZC_AID).
#[derive(Message, Debug, Clone)]
#[auto_add_message(plugin = crate::NetContractPlugin)]
pub struct ZoneEntered {
    pub account_id: u32,
    pub x: u32,
    pub y: u32,
    pub dir: u32,
    pub start_time: u64,
}

/// Own-character authoritative movement.
#[derive(Message, Debug, Clone)]
#[auto_add_message(plugin = crate::NetContractPlugin)]
pub struct SelfMoved {
    pub src_x: u32,
    pub src_y: u32,
    pub dst_x: u32,
    pub dst_y: u32,
    pub start_time: u64,
}

/// Server commanded a map change (warp); the client unloads, loads `map_name`, and re-places at (x, y).
#[derive(Message, Debug, Clone)]
#[auto_add_message(plugin = crate::NetContractPlugin)]
pub struct MapChangeRequested {
    pub map_name: String,
    pub x: u32,
    pub y: u32,
}

/// An entity stopped moving.
#[derive(Message, Debug, Clone)]
#[auto_add_message(plugin = crate::NetContractPlugin)]
pub struct UnitMoveStopped {
    pub gid: u32,
    pub x: u32,
    pub y: u32,
}

/// An entity entered view (collapses new/stand/move-entry; move fields carry the moving case).
#[derive(Message, Debug, Clone)]
#[auto_add_message(plugin = crate::NetContractPlugin)]
pub struct UnitEntered {
    pub gid: u32,
    pub aid: u32,
    pub object_type: u32,
    pub job: u32,
    pub x: u32,
    pub y: u32,
    pub dir: u32,
    pub speed: u32,
    pub hp: u32,
    pub max_hp: u32,
    pub clevel: u32,
    pub body_state: u32,
    pub health_state: u32,
    pub effect_state: u32,
    pub virtue: u32,
    pub spirit_sphere_count: u32,
    pub head: u32,
    pub weapon: u32,
    pub shield: u32,
    pub accessory: u32,
    pub accessory2: u32,
    pub accessory3: u32,
    pub head_palette: u32,
    pub body_palette: u32,
    pub head_dir: u32,
    pub robe: u32,
    pub guild_id: u32,
    pub guild_name: String,
    pub emblem_id: u32,
    pub sex: u32,
    pub is_boss: bool,
    /// Monsters only: attacks players on sight.
    pub aggressive: bool,
    /// Players only: seated as it enters view; false stands up a unit still shown seated.
    pub sitting: bool,
    pub name: String,
    /// Visual size category: 0 normal, 1 small, 2 big.
    pub display_size: u32,
    pub moving: bool,
    pub dst_x: u32,
    pub dst_y: u32,
    pub move_start_time: u64,
}

/// An entity left view.
#[derive(Message, Debug, Clone)]
#[auto_add_message(plugin = crate::NetContractPlugin)]
pub struct UnitLeft {
    pub gid: u32,
    pub reason: u32,
}

/// An entity's name (collapses ZC_ACK_REQNAME + ZC_ACK_REQNAMEALL).
#[derive(Message, Debug, Clone)]
#[auto_add_message(plugin = crate::NetContractPlugin)]
pub struct EntityNamed {
    pub gid: u32,
    pub name: String,
    pub party_name: String,
    pub guild_name: String,
    pub position_name: String,
}

/// One line of speech on a chat channel. The speaker hears its own lines too.
#[derive(Message, Debug, Clone, Default, PartialEq)]
#[auto_add_message(plugin = crate::NetContractPlugin)]
pub struct ChatHeard {
    pub channel: crate::dto::ChatChannel,
    /// The speaking unit: a player, an NPC or a Talkie Box cell.
    pub sender_gid: u32,
    /// Empty when the speaker has no name (a Talkie Box).
    pub sender_name: String,
    pub text: String,
    /// Whispers only: who the whisper was sent to.
    pub whisper_to: String,
    /// The linked items: the n-th
    /// [`CHAT_LINK_MARK`](crate::dto::CHAT_LINK_MARK) in `text` shows the n-th.
    pub links: Vec<ZoneInventoryItem>,
}

/// A chat log line that nobody said: command replies, refusals and notices, from
/// the server or from the client itself.
#[derive(Message, Debug, Clone, Default, PartialEq, Eq)]
#[auto_add_message(plugin = crate::NetContractPlugin)]
pub struct ChatNotice {
    /// Whether the line reports a failure.
    pub error: bool,
    pub message: String,
}

/// An entity performed an emote.
#[derive(Message, Debug, Clone)]
#[auto_add_message(plugin = crate::NetContractPlugin)]
pub struct EmoteShown {
    pub gid: u32,
    pub emote_type: u32,
}

/// Basic-attack damage result; `damage`/`damage2` stay signed.
#[derive(Message, Debug, Clone)]
#[auto_add_message(plugin = crate::NetContractPlugin)]
pub struct DamageReceived {
    pub src_id: u32,
    pub target_id: u32,
    pub server_tick: u64,
    pub src_speed: u32,
    pub dmg_speed: u32,
    pub damage: i32,
    pub div: u32,
    pub type_: u32,
    pub damage2: i32,
}

/// An entity's HP changed.
// NOTE: no client consumer yet; kept for future implementation.
#[derive(Message, Debug, Clone)]
#[auto_add_message(plugin = crate::NetContractPlugin)]
pub struct UnitHpChanged {
    pub gid: u32,
    pub hp: u32,
    pub max_hp: u32,
}

/// A status effect (EFST icon) was applied (`on = true`) or removed on a unit.
#[derive(Message, Debug, Clone)]
#[auto_add_message(plugin = crate::NetContractPlugin)]
pub struct StatusEffectChanged {
    pub unit_id: u32,
    pub efst: u32,
    pub on: bool,
    /// Total duration in ms as sent by the server; `0` = infinite/permanent.
    pub total_ms: u32,
    /// Remaining duration in ms at the time of this event; `0` = infinite/permanent.
    pub remain_ms: u32,
    /// Skill represented by this status, when available (such as an active performance).
    pub source_skill_id: Option<u32>,
}

/// A fire-and-forget visual effect (rAthena `EF_*` id) triggered by `source_id`.
#[derive(Message, Debug, Clone)]
#[auto_add_message(plugin = crate::NetContractPlugin)]
pub struct SpecialEffectShown {
    pub source_id: u32,
    pub effect_id: u32,
}

/// Legacy unit-state flags (opt1/opt2/option/opt3): stone/freeze/stun/sleep
/// poses, poison/curse/silence, hide/cloak/mount, and virtue. A separate
/// channel from the EFST `StatusEffectChanged`.
#[derive(Message, Debug, Clone)]
#[auto_add_message(plugin = crate::NetContractPlugin)]
pub struct UnitStateChanged {
    pub unit_id: u32,
    pub body_state: u32,
    pub health_state: u32,
    pub effect_state: u32,
    pub virtue: u32,
}

/// Authoritative absolute spirit-sphere count for a unit.
#[derive(Message, Debug, Clone)]
#[auto_add_message(plugin = crate::NetContractPlugin)]
pub struct SpiritSphereChanged {
    pub unit_id: u32,
    pub count: u32,
}

/// A parameter changed (collapses ZC_PAR_CHANGE u16 + ZC_LONGPAR_CHANGE u32).
#[derive(Message, Debug, Clone)]
#[auto_add_message(plugin = crate::NetContractPlugin)]
pub struct ParamChanged {
    pub var: u32,
    pub value: u64,
}

/// One inventory slot, mirroring the proto InventoryList item shape.
#[derive(Debug, Clone, PartialEq)]
pub struct ZoneInventoryItem {
    pub index: u32,
    pub nameid: u32,
    pub type_: u32,
    pub amount: u32,
    pub location: u32,
    pub identified: bool,
    pub attribute: u32,
    pub refine: u32,
    pub cards: Vec<u32>,
    /// Random option slots in order; id `0` is an empty slot.
    pub options: Vec<ItemOption>,
    pub expire_time: u64,
    /// Bound type: 0 = none, 1 = account, 2 = guild,
    /// 3 = party, 4 = character.
    pub bound: i32,
    pub favorite: bool,
    pub look: u32,
}

/// The full inventory dump (collapses ZC_INVENTORY_START/ITEMLIST_*/END).
#[derive(Message, Debug, Clone)]
#[auto_add_message(plugin = crate::NetContractPlugin)]
pub struct InventoryReceived {
    pub items: Vec<ZoneInventoryItem>,
}

/// Server-approved equipment client indices for compounding a card.
#[derive(Message, Debug, Clone)]
#[auto_add_message(plugin = crate::NetContractPlugin)]
pub struct CardTargetsOffered {
    pub card_index: u32,
    pub equipment_indices: Vec<u32>,
}

/// The authoritative outcome of a card-compounding request.
#[derive(Message, Debug, Clone)]
#[auto_add_message(plugin = crate::NetContractPlugin)]
pub struct CardCompositionFinished {
    pub card_index: u32,
    pub equipment_index: u32,
    pub outcome: CardComposeOutcome,
    pub cards: Vec<u32>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CardComposeOutcome {
    Success,
    CardNotFound,
    NotACard,
    SourceEquipped,
    TargetNotFound,
    SameInventorySlot,
    NotEquipment,
    TargetUnidentified,
    TargetEquipped,
    LocationMismatch,
    NoFreeSocket,
    ItemUseDisabled,
    PersistenceFailed,
    Unknown(i32),
}

/// A skill cast bar started.
#[derive(Message, Debug, Clone)]
#[auto_add_message(plugin = crate::NetContractPlugin)]
pub struct SkillCastStarted {
    pub src_id: u32,
    pub target_id: u32,
    pub x: u32,
    pub y: u32,
    pub skill_id: u32,
    pub property: u32,
    pub cast_time: u32,
}

/// How a skill hit or effect shows; its `level` is the cast level in every case.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SkillLevelDisplay {
    Level,
    /// Without naming the skill over its caster.
    Unleveled,
    /// Without naming the skill, and without its animation on the target.
    NoAnimation,
}

/// Skill damage result.
#[derive(Message, Debug, Clone)]
#[auto_add_message(plugin = crate::NetContractPlugin)]
pub struct SkillDamageReceived {
    pub skill_id: u32,
    pub level: u32,
    pub src_id: u32,
    pub target_id: u32,
    pub server_tick: u64,
    /// Total damage, or [`Self::MOTION_ONLY`].
    pub damage: i32,
    pub div: u32,
    pub type_: u32,
    pub src_delay: u32,
    pub dst_delay: u32,
    /// A miss is distinct from a successful hit dealing zero damage.
    pub missed: bool,
    pub level_display: SkillLevelDisplay,
}

impl SkillDamageReceived {
    /// `damage` value for a skill shown on its target without a damage number.
    pub const MOTION_ONLY: i32 = -30_000;
}

/// No-damage skill effect.
#[derive(Message, Debug, Clone)]
#[auto_add_message(plugin = crate::NetContractPlugin)]
pub struct SkillEffectShown {
    pub skill_id: u32,
    pub level: u32,
    pub src_id: u32,
    pub target_id: u32,
    pub result: u32,
    pub level_display: SkillLevelDisplay,
}

/// A skill cast was cancelled.
#[derive(Message, Debug, Clone)]
#[auto_add_message(plugin = crate::NetContractPlugin)]
pub struct CastCancelled {
    pub gid: u32,
}

/// Full skill-unit state for the zone, sent on zone-in (e.g. Storm Gust
/// groups already active on the map).
#[derive(Message, Debug, Clone)]
#[auto_add_message(plugin = crate::NetContractPlugin)]
pub struct SkillUnitSnapshotReceived {
    pub server_tick: u64,
    pub groups: Vec<SkillUnitGroupState>,
}

/// A skill-unit group was placed (e.g. a Storm Gust cast, an Ice Wall).
#[derive(Message, Debug, Clone)]
#[auto_add_message(plugin = crate::NetContractPlugin)]
pub struct SkillUnitSpawned {
    pub group: SkillUnitGroupState,
}

/// A skill-unit cell's HP changed.
#[derive(Message, Debug, Clone)]
#[auto_add_message(plugin = crate::NetContractPlugin)]
pub struct SkillUnitUpdated {
    pub group_id: u64,
    pub cell_id: u32,
    pub hp: u32,
    pub max_hp: u32,
    pub hp_delta: i32,
    pub reason: SkillUnitUpdateReason,
}

/// A known skill-unit group moved with its caster (a pre-renewal song or dance
/// field following its performer). `cells` is the group's complete cell set;
/// cell ids are stable, so each listed cell is the same cell at new coordinates.
/// Identity, timing and phase are unchanged.
#[derive(Message, Debug, Clone)]
#[auto_add_message(plugin = crate::NetContractPlugin)]
pub struct SkillUnitMoved {
    pub group_id: u64,
    pub center_x: i32,
    pub center_y: i32,
    pub cells: Vec<SkillUnitCellState>,
}

/// One or more cells of a skill-unit group were removed; the group root
/// despawns once its last cell is gone.
#[derive(Message, Debug, Clone)]
#[auto_add_message(plugin = crate::NetContractPlugin)]
pub struct SkillUnitDespawned {
    pub group_id: u64,
    pub cell_ids: Vec<u32>,
    pub reason: SkillUnitDespawnReason,
}

/// A skill went on cooldown.
#[derive(Message, Debug, Clone)]
#[auto_add_message(plugin = crate::NetContractPlugin)]
pub struct SkillCooldownSet {
    pub skill_id: u32,
    pub tick: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SkillCastFailureReason {
    Unspecified,
    MissingCatalyst,
    InsufficientSp,
    InsufficientZeny,
    NoAmmo,
    /// Too few bullets, grenades or shells, for a skill or a plain gun attack.
    NeedMoreAmmo,
    OnCooldown,
    InvalidTarget,
    NotLearned,
    OutOfRange,
    Busy,
    WrongWeapon,
    VersusMapOnly,
    NpcNearby,
    Overweight,
    ToTarget,
    HpInsufficient,
    Spirits,
    Cart,
    NeedEquipment,
    /// A basic action was refused; `detail` is 1 for an emote, 2 for sitting down.
    BasicSkillLevel,
    /// Too few coins; `detail` is the number required.
    Coins,
    /// Full Strip on a target whose whole equipment is chemically protected.
    FullyProtected,
    /// A production skill lacked materials or room, or its attempt failed.
    ProductionFailed,
    Failed,
}

/// A player-initiated skill cast was rejected by the server.
#[derive(Message, Debug, Clone)]
#[auto_add_message(plugin = crate::NetContractPlugin)]
pub struct SkillCastFailed {
    pub skill_id: u32,
    pub reason: SkillCastFailureReason,
    /// Required count for `Spirits` and `Coins`, item id for `NeedEquipment`, refused action for
    /// `BasicSkillLevel`, otherwise zero.
    pub detail: u32,
}

/// One learned skill within a SkillListReceived.
#[derive(Debug, Clone)]
pub struct ZoneSkillInfo {
    pub skill_id: u32,
    pub type_: u32,
    pub level: u32,
    pub sp: u32,
    pub range: u32,
    pub name: String,
    /// Whether the server currently allows this skill to be raised by spending a skill point.
    ///
    /// Consumers may treat this only as current server capability, not as a permanent
    /// classification. `false` means the skill is permanently non-point-learnable or a
    /// current gate fails: no available skill points, no maximum-level room, unmet
    /// prerequisites, insufficient base level, or insufficient job level.
    pub upgradable: bool,
    pub max_level: u32,
    /// Prerequisite skills as `(skill_id, level)` pairs.
    pub requires: Vec<(u32, u32)>,
    pub req_base_level: u32,
    pub req_job_level: u32,
    pub job_id: u32,
    pub splash_radius: u16,
    /// Base cast time in milliseconds per level (index 0 = level 1): the cast with no
    /// DEX or INT, equipment bonuses or statuses. Empty when every level is instant.
    pub cast_time: Vec<u32>,
    /// Cooldown in milliseconds per level (index 0 = level 1). Empty when it has none.
    pub cooldown: Vec<u32>,
}

/// The full learned-skill list.
#[derive(Message, Debug, Clone)]
#[auto_add_message(plugin = crate::NetContractPlugin)]
pub struct SkillListReceived {
    pub skills: Vec<ZoneSkillInfo>,
}

/// The result of a learn attempt.
#[derive(Message, Debug, Clone)]
#[auto_add_message(plugin = crate::NetContractPlugin)]
pub struct LearnSkillResultReceived {
    pub skill_id: u32,
    pub ok: bool,
    pub reason: u32,
}

/// A ground-targeted skill landed.
#[derive(Message, Debug, Clone)]
#[auto_add_message(plugin = crate::NetContractPlugin)]
pub struct GroundSkillPlaced {
    pub skill_id: u32,
    pub src_id: u32,
    pub level: u32,
    pub x: u32,
    pub y: u32,
    pub server_tick: u64,
}

/// An entity was knocked back to the server's authoritative destination.
#[derive(Message, Debug, Clone)]
#[auto_add_message(plugin = crate::NetContractPlugin)]
pub struct KnockedBack {
    pub unit_id: u32,
    pub dst_x: u32,
    pub dst_y: u32,
}

/// An item was added to the inventory.
#[derive(Message, Debug, Clone)]
#[auto_add_message(plugin = crate::NetContractPlugin)]
pub struct ItemAdded {
    pub index: u32,
    pub amount: u32,
    pub nameid: u32,
    pub identified: bool,
    pub attribute: u32,
    pub refine: u32,
    pub cards: Vec<u32>,
    /// Random option slots in order; id `0` is an empty slot.
    pub options: Vec<ItemOption>,
    pub location: u32,
    pub type_: u32,
    pub result: u32,
    pub expire_time: u64,
    pub look: u32,
}

/// An item appeared on the ground.
#[derive(Message, Debug, Clone)]
#[auto_add_message(plugin = crate::NetContractPlugin)]
pub struct ItemOnGround {
    pub ground_id: u64,
    pub nameid: u32,
    pub amount: u32,
    pub x: u16,
    pub y: u16,
    pub identified: bool,
    pub is_falling: bool,
    pub sub_x: u8,
    pub sub_y: u8,
}

/// A ground item was removed from view.
#[derive(Message, Debug, Clone)]
#[auto_add_message(plugin = crate::NetContractPlugin)]
pub struct ItemVanished {
    pub ground_id: u64,
    pub reason: VanishReason,
}

/// Result of a pickup request.
#[derive(Message, Debug, Clone)]
#[auto_add_message(plugin = crate::NetContractPlugin)]
pub struct PickupResult {
    pub ground_id: u64,
    pub outcome: PickupOutcome,
}

/// Why a ground item vanished.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VanishReason {
    PickedUp,
    Expired,
}

/// Outcome of a pickup attempt.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PickupOutcome {
    Ok,
    TooFar,
    Overweight,
    InventoryFull,
    Gone,
    Failed,
    /// The item is loot-protected for its owners' pickup windows; retry after the protection lapses.
    LootProtected,
}

/// An item was removed from the inventory.
#[derive(Message, Debug, Clone)]
#[auto_add_message(plugin = crate::NetContractPlugin)]
pub struct ItemRemoved {
    pub index: u32,
    pub amount: u32,
    pub reason: u32,
}

/// An inventory item's bound status changed.
///
/// Carries the authoritative bound type for the slot, using rAthena `BOUND_*`
/// codes: `0` = none, `1` = account, `2` = guild, `3` = party, `4` = character.
#[derive(Message, Debug, Clone)]
#[auto_add_message(plugin = crate::NetContractPlugin)]
pub struct ItemBound {
    pub index: u32,
    pub bound: i32,
}

/// Result of an equip request.
#[derive(Message, Debug, Clone)]
#[auto_add_message(plugin = crate::NetContractPlugin)]
pub struct ItemEquipped {
    pub index: u32,
    pub wear_location: u32,
    pub view_id: u32,
    pub result: u32,
}

/// Result of an unequip request.
#[derive(Message, Debug, Clone)]
#[auto_add_message(plugin = crate::NetContractPlugin)]
pub struct ItemUnequipped {
    pub index: u32,
    pub wear_location: u32,
    pub result: u32,
}

/// A use-item attempt was rejected; carries the server reason code.
#[derive(Message, Debug, Clone)]
#[auto_add_message(plugin = crate::NetContractPlugin)]
pub struct ItemUseFailed {
    pub index: u32,
    pub reason: u32,
}

/// Acknowledgment of a stat allocation, consumed by the Character tab.
/// `ok` may acknowledge a partial allocation. `value` is an absolute stat value
/// (potentially capped by the adapter's server); use `ParamChanged` for stat and
/// point-balance updates rather than applying this acknowledgment as a delta.
#[derive(Message, Debug, Clone)]
#[auto_add_message(plugin = crate::NetContractPlugin)]
pub struct StatRaised {
    pub stat_id: u32,
    pub ok: bool,
    pub value: u32,
}

/// An entity's sprite changed.
#[derive(Message, Debug, Clone)]
#[auto_add_message(plugin = crate::NetContractPlugin)]
pub struct UnitSpriteChanged {
    pub gid: u32,
    pub type_: u32,
    pub val: u32,
    pub val2: u32,
}

/// An entity was resurrected.
#[derive(Message, Debug, Clone)]
#[auto_add_message(plugin = crate::NetContractPlugin)]
pub struct UnitResurrected {
    pub gid: u32,
    pub type_: u32,
}

/// Self respawn / return to char select after death.
// NOTE: never emitted — respawn() is not wired into any drainer; game-engine reader is waiting on this.
#[derive(Message, Debug, Clone)]
#[auto_add_message(plugin = crate::NetContractPlugin)]
pub struct SelfRespawned {
    pub type_: u32,
}

/// The server's answer to a `RespawnRequested`. Only a refusal is answered; an allowed
/// request shows as a warp or as the session ending.
#[derive(Message, Debug, Clone)]
#[auto_add_message(plugin = crate::NetContractPlugin)]
pub struct RespawnResultReceived {
    /// The `type_` of the request.
    pub type_: u32,
    pub ok: bool,
}

/// The zone connection was lost or refused.
#[derive(Message, Debug, Clone)]
#[auto_add_message(plugin = crate::NetContractPlugin)]
pub struct ZoneDisconnected {
    pub reason: String,
}

/// One entity's authoritative position/state within a snapshot.
#[derive(Debug, Clone, Copy)]
pub struct ZoneSnapshotEntity {
    pub id: u32,
    pub x: u32,
    pub y: u32,
    pub dir: u32,
    pub move_state: u32,
    pub hp_pct: u32,
}

/// A periodic full-state position snapshot (unreliable channel).
#[derive(Message, Debug, Clone)]
#[auto_add_message(plugin = crate::NetContractPlugin)]
pub struct SnapshotReceived {
    pub server_tick: u64,
    pub entities: Vec<ZoneSnapshotEntity>,
}

/// Result of a `TimeSync` heartbeat round-trip. `offset_ms` is the RTT-corrected
/// estimate of `server_wall_clock_ms - client_real_time_ms` (Cristian's algorithm),
/// so `client_real_time_ms + offset_ms` places the client on the server timeline.
/// `rtt_ms` is the measured round-trip time for diagnostics.
#[derive(Message, Debug, Clone, Copy)]
#[auto_add_message(plugin = crate::NetContractPlugin)]
pub struct ServerClockSynced {
    pub offset_ms: i64,
    pub rtt_ms: u32,
}

/// Requests one player-local WAV sound effect from `data/wav`.
#[derive(Message, Debug, Clone)]
#[auto_add_message(plugin = crate::NetContractPlugin)]
pub struct PlaySoundEffect {
    pub name: String,
}
