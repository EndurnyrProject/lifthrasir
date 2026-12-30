use crate::core::state::GameState;
use bevy::prelude::*;
use bevy_auto_plugin::prelude::*;
use iyes_progress::prelude::CheckProgressSet;

// =============================================================================
// INPUT PROCESSING SYSTEMS
// =============================================================================

#[derive(SystemSet, Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[auto_configure_system_set(
    plugin = crate::InputPlugin,
    schedule = Update,
    chain,
    config(run_if = in_state(GameState::InGame))
)]
pub enum InputSystems {
    Raycast,
    Cursor,
    Click,
}

// =============================================================================
// ENTITY LIFECYCLE SYSTEMS
// =============================================================================

#[derive(SystemSet, Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[auto_configure_system_set(
    plugin = crate::EntitySpawningPlugin,
    schedule = Update,
    chain,
    config(run_if = in_state(GameState::InGame))
)]
pub enum EntityLifecycleSystems {
    Vanishing,
    Spawning,
    Despawning,
}

// =============================================================================
// MOVEMENT SYSTEMS
// =============================================================================

#[derive(SystemSet, Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[auto_configure_system_set(
    plugin = crate::MovementPlugin,
    schedule = Update,
    chain,
    config(run_if = in_state(GameState::InGame))
)]
pub enum MovementSystems {
    Confirm,
    Interpolate,
    Stop,
    TerrainAlignment,
}

// =============================================================================
// SPRITE RENDERING SYSTEMS (CRITICAL)
// =============================================================================

/// Client adapters publish presentation inputs before the shared animation readers.
#[derive(SystemSet, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct ClientPresentationSystems;

// =============================================================================
// ENTITY INTERACTION SYSTEMS
// =============================================================================

#[derive(SystemSet, Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[auto_configure_system_set(
    plugin = crate::EntityHoverPlugin,
    schedule = Update,
    chain,
    config(run_if = in_state(GameState::InGame))
)]
pub enum EntityInteractionSystems {
    Hover,
    Naming,
}

// =============================================================================
// COMBAT SYSTEMS
// =============================================================================

#[derive(SystemSet, Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[auto_configure_system_set(
    plugin = crate::domain::combat::plugin::CombatDomainPlugin,
    schedule = Update,
    chain,
    config(run_if = in_state(GameState::InGame))
)]
pub enum CombatSystems {
    ProcessActions,
    HandleReactions,
    UpdateTimers,
    HandleDeath,
}

// =============================================================================
// CAMERA SYSTEMS
// =============================================================================

#[derive(SystemSet, Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[auto_configure_system_set(
    plugin = crate::LifthrasirPlugin,
    schedule = Update,
    chain,
    config(run_if = in_state(GameState::InGame))
)]
pub enum CameraSystems {
    TargetUpdate,
    Follow,
}

// =============================================================================
// CHARACTER FLOW SYSTEMS
// =============================================================================

/// Character flow systems (login → character selection → zone entry)
/// Chained so messages can advance through the flow in the same frame.
#[derive(SystemSet, Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[auto_configure_system_set(
    plugin = crate::CharacterDomainPlugin,
    schedule = Update,
    chain
)]
pub enum CharacterFlowSystems {
    CharServerConnection,
    CharacterList,
    CharacterSelection,
    CharacterCreation,
    CharacterDeletion,
    ZoneEntry,
    MapLoadStart,
    MapLoadTimeout,
    MapLoadDetect,
}

/// Zone moves in the order a connection sends them: its entry, its warps, then the
/// redirect that ends it. They run after every adapter write and after the loading
/// progress check, so the last move of a frame wins over the load it replaces, and only
/// then is a loaded map reported.
#[derive(SystemSet, Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[auto_configure_system_set(
    plugin = crate::domain::character::plugin::CharacterDomainAutoPlugin,
    schedule = Last,
    chain,
    config(after = CheckProgressSet)
)]
pub enum ZoneMoveSystems {
    Entry,
    Warp,
    Redirect,
    MapReport,
}

// =============================================================================
// WORLD LOADING SYSTEMS
// =============================================================================

#[derive(SystemSet, Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[auto_configure_system_set(
    plugin = crate::domain::world::WorldDomainPlugin,
    schedule = Update,
    chain,
    config(run_if = in_state(GameState::Loading))
)]
pub enum WorldLoadingSystems {
    LoaderSetup,
    AssetExtraction,
    AssetFailureDetection,
    TerrainMeshGeneration,
    TerrainTextureApplication,
}

// =============================================================================
// AUTHENTICATION SYSTEMS
// =============================================================================

#[derive(SystemSet, Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[auto_configure_system_set(
    plugin = crate::AuthenticationPlugin,
    schedule = Update,
    chain
)]
pub enum AuthenticationSystems {
    ConfigLoading,
    LoginAttempt,
    LoginResponse,
    ServerSelection,
}

// =============================================================================
// RENDERING SYSTEMS
// =============================================================================
