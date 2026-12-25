use crate::{
    channels::{BULK, GAMEPLAY, WORLD},
    dispatch::IncomingMessage,
    envelope::Body,
    proto::aesir::net,
};
use net_contract::{dto as d, events::PetIngressPayload as Ingress};

pub(in crate::zone) fn ingress(message: &IncomingMessage) -> Option<Ingress> {
    match (&message.body, message.channel) {
        (Body::PetPrivateState(state), BULK) => Some(Ingress::State(snapshot(state.clone()))),
        (Body::PetStateChange(change), WORLD) => Some(Ingress::Changed {
            gid: change.gid,
            change: pet_change(change)?,
        }),
        (Body::PetEmotion(emotion), WORLD) => Some(Ingress::Talked {
            gid: emotion.gid,
            data: emotion.data,
        }),
        (Body::PetFoodResult(food), GAMEPLAY) => Some(Ingress::Fed {
            success: food.success,
            food_item_id: food.food_item_id,
        }),
        (Body::PetCatchStart(_), GAMEPLAY) => Some(Ingress::CatchStarted),
        (Body::PetCatchResult(result), GAMEPLAY) => Some(Ingress::CatchFinished {
            success: result.success,
        }),
        (Body::PetEggList(list), GAMEPLAY) => Some(Ingress::EggsOffered {
            indexes: list.indexes.clone(),
            eggs: list.eggs.iter().cloned().map(egg).collect(),
        }),
        (Body::PetResult(result), GAMEPLAY) => Some(Ingress::Result {
            request_id: result.request_id,
            success: result.success,
            error: error(result.error),
        }),
        _ => None,
    }
}

fn snapshot(p: net::PetPrivateState) -> d::PetSnapshot {
    d::PetSnapshot {
        gid: p.gid,
        name: p.name,
        renamed: p.renamed,
        level: p.level,
        hunger: p.hunger,
        intimacy: p.intimacy,
        accessory_item_id: p.accessory_item_id,
        class_id: p.class_id,
        autofeed_enabled: p.autofeed_enabled,
        autofeed_available: p.autofeed_available,
        food_item_id: p.food_item_id,
        wearable_item_id: p.wearable_item_id,
        evolutions: p
            .evolutions
            .into_iter()
            .map(|evolution| d::PetEvolution {
                egg_item_id: evolution.egg_item_id,
                materials: evolution
                    .materials
                    .into_iter()
                    .map(|material| d::PetMaterial {
                        item_id: material.item_id,
                        amount: material.amount,
                    })
                    .collect(),
            })
            .collect(),
    }
}

fn egg(egg: net::PetEgg) -> d::PetEgg {
    d::PetEgg {
        index: egg.index,
        name: egg.name,
        level: egg.level,
        class_id: egg.class_id,
    }
}

/// `None` for a change this client does not know.
fn pet_change(change: &net::PetStateChange) -> Option<d::PetChange> {
    use net::PetStateChangeType as Type;
    let value = change.value.max(0) as u32;
    Some(match Type::try_from(change.r#type).ok()? {
        Type::PetStateInit => d::PetChange::Appeared,
        Type::PetStateIntimacy => d::PetChange::Intimacy(value),
        Type::PetStateHunger => d::PetChange::Hunger(value),
        Type::PetStateAccessory => d::PetChange::Accessory(value),
        Type::PetStatePerformance => d::PetChange::Performed(value),
        Type::PetStateUpdateEgg => d::PetChange::Egg,
    })
}

fn error(raw: i32) -> d::PetError {
    use net::PetError as Wire;
    let Ok(wire) = Wire::try_from(raw) else {
        return d::PetError::Unknown(raw);
    };
    match wire {
        Wire::None | Wire::EvolutionSuccess => d::PetError::None,
        Wire::WrongChannel => d::PetError::WrongChannel,
        Wire::NoPet => d::PetError::NoPet,
        Wire::InvalidRequest => d::PetError::InvalidRequest,
        Wire::EvolutionFailUnknown => d::PetError::EvolutionFailed,
        Wire::EvolutionFailNotexistCallpet => d::PetError::EvolutionNoPet,
        Wire::EvolutionFailNotPetegg => d::PetError::EvolutionNoEgg,
        Wire::EvolutionFailRecipe => d::PetError::EvolutionNoRecipe,
        Wire::EvolutionFailMaterial => d::PetError::EvolutionMissingMaterials,
        Wire::EvolutionFailRgFamiliar => d::PetError::EvolutionNotLoyal,
    }
}
