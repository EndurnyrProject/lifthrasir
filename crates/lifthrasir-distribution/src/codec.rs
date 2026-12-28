//! Object representations and integrity checks.
use crate::{ContentId, DistributionError as Error, DistributionError::InvalidData, identify};
use std::io::Read;

const MAX_OBJECT: u64 = 256 << 20;
const MAX_WINDOW: u64 = 8 << 20;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum Codec {
    Stored = 0,
    Zstd = 1,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Entry {
    pub id: ContentId,
    pub size: u64,
    pub transfer_size: u64,
    pub codec: Codec,
    pub encoded_hash: [u8; 32],
}

impl Entry {
    /// Immutable URL relative to the publication root.
    pub fn object_path(&self) -> String {
        let hex = blake3::Hash::from(self.encoded_hash).to_hex();
        format!("objects/{}/{hex}", &hex[..2])
    }

    /// Check the descriptor before scheduling a download.
    pub(crate) fn validate(&self) -> Result<(), Error> {
        if self.size > MAX_OBJECT
            || self.transfer_size > MAX_OBJECT
            || match self.codec {
                Codec::Stored => self.size != self.transfer_size || self.id.0 != self.encoded_hash,
                Codec::Zstd => self.transfer_size == 0,
            }
        {
            return Err(InvalidData("invalid object descriptor"));
        }
        Ok(())
    }
}

/// Produce one immutable representation, without changing decoded identity.
#[cfg(feature = "publisher")]
pub fn encode_object(raw: &[u8], codec: Codec) -> Result<(Entry, Vec<u8>), Error> {
    if raw.len() as u64 > MAX_OBJECT {
        return Err(InvalidData("oversized object"));
    }
    let bytes = match codec {
        Codec::Stored => raw.to_vec(),
        Codec::Zstd => {
            zstd::bulk::compress(raw, 3).map_err(|_| InvalidData("zstd compression failed"))?
        }
    };
    let entry = Entry {
        id: identify(raw),
        size: raw.len() as u64,
        transfer_size: bytes.len() as u64,
        codec,
        encoded_hash: identify(&bytes).0,
    };
    entry.validate()?;
    Ok((entry, bytes))
}

/// Verify the transfer before decompressing, then verify the decoded content.
pub fn decode_object(entry: &Entry, bytes: &[u8]) -> Result<Vec<u8>, Error> {
    entry.validate()?;
    if bytes.len() as u64 != entry.transfer_size || identify(bytes).0 != entry.encoded_hash {
        return Err(InvalidData("object transfer mismatch"));
    }
    if entry.codec == Codec::Stored {
        return Ok(bytes.to_vec());
    }
    let raw = decompress(bytes, entry.size)?;
    if identify(&raw) != entry.id {
        return Err(InvalidData("decoded identity mismatch"));
    }
    Ok(raw)
}

/// Require exactly one frame with the previously bounded output length.
pub(crate) fn decompress(bytes: &[u8], size: u64) -> Result<Vec<u8>, Error> {
    let mut decoder =
        ruzstd::decoding::StreamingDecoder::new_with_max_window_size(bytes, MAX_WINDOW)
            .map_err(|_| InvalidData("invalid zstd header"))?;
    let mut raw = Vec::new();
    decoder
        .by_ref()
        .take(size + 1)
        .read_to_end(&mut raw)
        .map_err(|_| InvalidData("invalid zstd frame"))?;
    if raw.len() as u64 != size || !decoder.into_inner().is_empty() {
        return Err(InvalidData("zstd length mismatch or trailing bytes"));
    }
    Ok(raw)
}
