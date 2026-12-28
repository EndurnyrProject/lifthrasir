//! Portable contracts for publishing and resolving Lifthrasir content.

#[cfg(all(feature = "native", not(target_arch = "wasm32")))]
mod activation;
#[cfg(all(feature = "native", not(target_arch = "wasm32")))]
pub use activation::{prepare_hybrid, prepare_hybrid_checked};
mod codec;
mod content;
mod index;
mod io;
mod manifest;
#[cfg(all(feature = "native", not(target_arch = "wasm32")))]
mod native;
#[cfg(all(feature = "native", not(target_arch = "wasm32")))]
pub use native::{NativeOptions, native_backend};
mod release;
mod resolver;
pub use resolver::{Session, prepare_remote, prepare_remote_with_progress};
#[cfg(all(feature = "native", not(target_arch = "wasm32")))]
mod seed;
#[cfg(all(feature = "native", not(target_arch = "wasm32")))]
pub use seed::{SeedInventory, discover_seed, index_seed};
mod storage;
#[cfg(all(feature = "native", not(target_arch = "wasm32")))]
mod sync;
#[cfg(all(feature = "native", not(target_arch = "wasm32")))]
pub use sync::{ProgressSink, StagedInstall, stage_hybrid};
#[cfg(target_arch = "wasm32")]
mod web;
#[cfg(target_arch = "wasm32")]
pub use web::{WebOptions, web_backend};

pub use release::{Release, pin};

pub use io::*;
pub use storage::*;

pub use manifest::*;

pub use codec::{Codec, Entry, decode_object};
pub use index::{Index, IndexRange, decode_index};
#[cfg(feature = "publisher")]
pub use {
    codec::encode_object,
    index::{EncodedIndex, partition},
};

pub use content::{ContentId, identify, normalize};

/// Errors validating or retrieving distributed content.
#[derive(Clone, Debug, thiserror::Error)]
pub enum DistributionError {
    #[error("invalid logical asset path: {0:?}")]
    InvalidPath(String),
    #[error("asset not found in pinned release: {0}")]
    NotFound(String),
    #[error("invalid distribution data: {0}")]
    InvalidData(&'static str),
    #[error("transient delivery failure: {0}")]
    Transient(String),
    #[error("delivery failed: {0}")]
    Delivery(String),
    #[error("delivery cancelled")]
    Cancelled,
    #[error("storage failure: {0}")]
    Storage(String),
}
