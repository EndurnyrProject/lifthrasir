//! Portable contracts for publishing and resolving Lifthrasir content.

mod content;

pub use content::{ContentId, identify, normalize};

/// Errors validating or retrieving distributed content.
#[derive(Debug, thiserror::Error)]
pub enum DistributionError {
    #[error("invalid logical asset path: {0:?}")]
    InvalidPath(String),
}
