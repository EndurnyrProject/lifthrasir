//! Each operation is atomic. No storage lock may span a fetch.
use crate::{ContentId, DistributionError as Error, IoFuture, identify};
use std::{collections::HashMap, sync::Mutex};

/// Validators are only meaningful at the publication root which issued them.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Validator {
    pub root: String,
    pub tag: String,
}

/// Durable sequence history, separate from evictable data.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Head {
    pub sequence: u64,
    pub payload_hash: [u8; 32],
    pub pointer: Vec<u8>,
    pub etag: Option<Validator>,
}
impl Head {
    /// Compare authenticated payloads inside the same transaction that writes the new head.
    pub fn check(&self, prior: Option<&Self>) -> Result<(), Error> {
        if prior.is_some_and(|p| {
            self.sequence < p.sequence
                || (self.sequence == p.sequence && self.payload_hash != p.payload_hash)
        }) {
            return Err(Error::InvalidData(
                "replayed or conflicting publication sequence",
            ));
        }
        Ok(())
    }
}
/// Heads are scoped by publisher and channel. Blobs are keyed by hash of stored bytes.
#[derive(Debug)]
pub enum StoreOp {
    Head(ContentId),
    Accept(ContentId, Head),
    /// Read at most this many bytes, or return a miss.
    Read(ContentId, u64),
    Promote(ContentId, Vec<u8>),
    /// Corruption overrides eviction protection.
    Invalidate(ContentId),
    Pin(ContentId),
    Unpin(ContentId),
    Evict(ContentId),
}
#[derive(Debug, PartialEq, Eq)]
pub enum StoreReply {
    Done,
    Head(Option<Head>),
    Blob(Option<Vec<u8>>),
    Pinned,
}

/// A read miss is `Blob(None)`. Mutations return `Done`, except eviction of pinned data.
pub trait Store: Send + Sync {
    fn apply(&self, op: StoreOp) -> IoFuture<'_, Result<StoreReply, Error>>;
}
#[derive(Default)]
struct State {
    heads: HashMap<ContentId, Head>,
    data: HashMap<ContentId, Vec<u8>>,
    pins: HashMap<ContentId, usize>,
}
/// Reference implementation with no automatic eviction.
#[derive(Default)]
pub struct MemoryStore(Mutex<State>);
impl Store for MemoryStore {
    fn apply(&self, op: StoreOp) -> IoFuture<'_, Result<StoreReply, Error>> {
        Box::pin(async move {
            use StoreOp::*;
            let mut state = self.0.lock().unwrap();
            match op {
                Head(key) => return Ok(StoreReply::Head(state.heads.get(&key).cloned())),
                Accept(key, head) => {
                    head.check(state.heads.get(&key))?;
                    state.heads.insert(key, head);
                }
                Read(id, limit) => {
                    return Ok(StoreReply::Blob(
                        state
                            .data
                            .get(&id)
                            .filter(|v| v.len() as u64 <= limit)
                            .cloned(),
                    ));
                }
                Promote(id, data) => {
                    if identify(&data) != id {
                        return Err(Error::InvalidData("cache identity mismatch"));
                    }
                    state.data.insert(id, data);
                }
                Pin(id) => *state.pins.entry(id).or_default() += 1,
                Unpin(id) => {
                    if let Some(n) = state.pins.get_mut(&id) {
                        *n -= 1;
                        if *n == 0 {
                            state.pins.remove(&id);
                        }
                    }
                }
                Evict(id) if state.pins.contains_key(&id) => return Ok(StoreReply::Pinned),
                Evict(id) | Invalidate(id) => {
                    state.data.remove(&id);
                }
            }
            Ok(StoreReply::Done)
        })
    }
}
