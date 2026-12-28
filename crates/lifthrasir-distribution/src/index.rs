//! Versioned, ordered path partitions.
use crate::{
    Codec, ContentId, DistributionError as Error, DistributionError::InvalidData, Entry, identify,
    normalize,
};

const MAX_ROWS: usize = 8192;
const MAX_PATH: usize = 4096;
const MAX_INDEX: u64 = 4 << 20;
const MAGIC: &[u8; 4] = b"LIX1";
const ROW_OVERHEAD: usize = 2 + 32 + 8 + 8 + 1 + 32;

pub type Index = std::collections::BTreeMap<String, Entry>;

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct IndexRange {
    pub start: String,
    pub end: String,
    #[serde(with = "crate::manifest::hex")]
    pub hash: [u8; 32],
    pub size: u64,
    pub transfer_size: u64,
}

impl IndexRange {
    /// Does this half-open interval cover the normalized file path?
    pub fn contains(&self, path: &str) -> bool {
        self.start.as_str() <= path && path < self.end.as_str()
    }

    /// Validate length limits before fetching the frame.
    pub fn validate(&self) -> Result<(), Error> {
        if self.start >= self.end
            || self.start.len() > MAX_PATH
            || self.end.len() > MAX_PATH + 1
            || self.size > MAX_INDEX
            || self.size < (8 + ROW_OVERHEAD + 1) as u64
            || !(1..=MAX_INDEX).contains(&self.transfer_size)
        {
            return Err(InvalidData("invalid index range"));
        }
        Ok(())
    }

    /// Immutable path beneath the publication root.
    pub fn index_path(&self) -> String {
        format!("indexes/{}.bin.zst", blake3::Hash::from(self.hash))
    }
}

/// Read one field without trusting its length.
fn field<const N: usize>(data: &mut &[u8]) -> Result<[u8; N], Error> {
    let (value, rest) = data
        .split_first_chunk()
        .ok_or(InvalidData("short record"))?;
    *data = rest;
    Ok(*value)
}

/// Verify and parse a single range without preallocating from the row count.
pub fn decode_index(range: &IndexRange, bytes: &[u8]) -> Result<Index, Error> {
    range.validate()?;
    if bytes.len() as u64 != range.transfer_size || identify(bytes).0 != range.hash {
        return Err(InvalidData("index transfer mismatch"));
    }
    let raw = crate::codec::decompress(bytes, range.size)?;
    let mut data = raw.as_slice();
    if &field(&mut data)? != MAGIC {
        return Err(InvalidData("unsupported index version"));
    }
    let count = u32::from_le_bytes(field(&mut data)?) as usize;
    if !(1..=MAX_ROWS).contains(&count) || count > data.len() / (ROW_OVERHEAD + 1) {
        return Err(InvalidData("invalid row count"));
    }
    let mut index = Index::new();
    for _ in 0..count {
        let len = u16::from_le_bytes(field(&mut data)?) as usize;
        if len > MAX_PATH {
            return Err(InvalidData("oversized path"));
        }
        let path = data
            .split_off(..len)
            .and_then(|b| str::from_utf8(b).ok())
            .ok_or(InvalidData("malformed path"))?;
        if !range.contains(path)
            || normalize(path)? != path
            || index
                .last_key_value()
                .is_some_and(|(last, _)| last.as_str() >= path)
        {
            return Err(Error::InvalidPath(path.into()));
        }
        let entry = Entry {
            id: ContentId(field(&mut data)?),
            size: u64::from_le_bytes(field(&mut data)?),
            transfer_size: u64::from_le_bytes(field(&mut data)?),
            codec: match field(&mut data)? {
                [0] => Codec::Stored,
                [1] => Codec::Zstd,
                _ => return Err(InvalidData("unknown codec")),
            },
            encoded_hash: field(&mut data)?,
        };
        entry.validate()?;
        index.insert(path.into(), entry);
    }
    if !data.is_empty() {
        return Err(InvalidData("trailing records"));
    }
    Ok(index)
}

#[cfg(feature = "publisher")]
#[derive(Debug, PartialEq, Eq)]
pub struct EncodedIndex {
    pub range: IndexRange,
    pub bytes: Vec<u8>,
}

/// Group by top-level directory, or the second directory under data/.
#[cfg(feature = "publisher")]
fn namespace(path: &str) -> &str {
    let offset = if path.starts_with("data/") { 5 } else { 0 };
    let len = path[offset..].find('/').map_or(0, |i| i + 1);
    &path[..offset + len]
}

/// Normalize once and partition independently of the input traversal order.
#[cfg(feature = "publisher")]
pub fn partition(mut rows: Vec<(String, Entry)>) -> Result<Vec<EncodedIndex>, Error> {
    for (path, entry) in &mut rows {
        *path = normalize(path)?;
        if path.len() > MAX_PATH {
            return Err(Error::InvalidPath(path.clone()));
        }
        entry.validate()?;
    }
    rows.sort_unstable_by(|a, b| a.0.cmp(&b.0));
    if let Some(pair) = rows.windows(2).find(|p| p[0].0 == p[1].0) {
        return Err(Error::InvalidPath(pair[0].0.clone()));
    }
    let mut output = Vec::new();
    for group in rows.chunk_by(|a, b| namespace(&a.0) == namespace(&b.0)) {
        encode_group(group, &mut output)?;
    }
    Ok(output)
}

/// Split oversized groups at the first differing byte, not by ordinal row number.
#[cfg(feature = "publisher")]
fn encode_group(rows: &[(String, Entry)], output: &mut Vec<EncodedIndex>) -> Result<(), Error> {
    let first = &rows[0].0;
    let last = &rows[rows.len() - 1].0;
    if rows.len() > MAX_ROWS
        || rows
            .iter()
            .map(|(p, _)| ROW_OVERHEAD + p.len())
            .sum::<usize>()
            + 8
            > 3 << 20
    {
        let pos = first
            .bytes()
            .zip(last.bytes())
            .take_while(|(a, b)| a == b)
            .count();
        for group in rows.chunk_by(|a, b| a.0.as_bytes().get(pos) == b.0.as_bytes().get(pos)) {
            encode_group(group, output)?;
        }
        return Ok(());
    }
    let mut raw = MAGIC.to_vec();
    raw.extend((rows.len() as u32).to_le_bytes());
    for (path, entry) in rows {
        raw.extend((path.len() as u16).to_le_bytes());
        raw.extend(path.as_bytes());
        raw.extend(entry.id.0);
        raw.extend(entry.size.to_le_bytes());
        raw.extend(entry.transfer_size.to_le_bytes());
        raw.push(entry.codec as u8);
        raw.extend(entry.encoded_hash);
    }
    let (entry, bytes) = crate::encode_object(&raw, Codec::Zstd)?;
    let range = IndexRange {
        start: first.clone(),
        end: format!("{last}\0"),
        hash: entry.encoded_hash,
        size: entry.size,
        transfer_size: entry.transfer_size,
    };
    range.validate()?;
    output.push(EncodedIndex { range, bytes });
    Ok(())
}
