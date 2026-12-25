//! Pet ingress, scoped to the current zone connection.

use bevy::prelude::*;
use bevy_auto_plugin::prelude::auto_add_message;

use crate::{
    dto::{PetChange, PetEgg, PetError, PetSnapshot},
    state::ZoneSessionGeneration,
};

#[derive(Message, Debug, Clone, PartialEq, Eq)]
#[auto_add_message(plugin = crate::NetContractPlugin)]
pub struct PetIngress {
    pub generation: ZoneSessionGeneration,
    /// Orders messages of different channels against each other.
    pub sequence: u32,
    pub payload: PetIngressPayload,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PetIngressPayload {
    State(PetSnapshot),
    Changed {
        gid: u32,
        change: PetChange,
    },
    Talked {
        gid: u32,
        data: u32,
    },
    /// The pet ate, by hand or by itself, or there was no food to eat.
    Fed {
        success: bool,
        food_item_id: u32,
    },
    /// A taming item is in hand: the owner picks the monster to catch.
    CatchStarted,
    CatchFinished {
        success: bool,
    },
    /// The egg list opened. `eggs` holds only the `indexes` whose pet is known.
    EggsOffered {
        indexes: Vec<u32>,
        eggs: Vec<PetEgg>,
    },
    Result {
        request_id: u64,
        success: bool,
        error: PetError,
    },
}

/// A local rejection, not an authoritative server result.
#[derive(Message, Debug, Clone, PartialEq, Eq)]
#[auto_add_message(plugin = crate::NetContractPlugin)]
pub struct PetSendFailed {
    pub generation: ZoneSessionGeneration,
    pub request_id: u64,
    pub reason: String,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::commands::PetCommand;

    #[test]
    fn pet_messages_are_registered() {
        let mut app = App::new();
        app.add_plugins(crate::NetContractPlugin);
        let world = app.world();
        assert!(world.contains_resource::<Messages<PetCommand>>());
        assert!(world.contains_resource::<Messages<PetIngress>>());
        assert!(world.contains_resource::<Messages<PetSendFailed>>());
    }
}
