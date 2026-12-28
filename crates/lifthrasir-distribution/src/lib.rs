//! Portable contracts for publishing and resolving Lifthrasir content.

mod codec;
mod content;
mod index;
mod manifest;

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
#[derive(Debug, thiserror::Error)]
pub enum DistributionError {
    #[error("invalid logical asset path: {0:?}")]
    InvalidPath(String),
    #[error("invalid distribution data: {0}")]
    InvalidData(&'static str),
}
