//! Signed publication metadata. Trust comes only from the installation.
use crate::{
    DistributionError as Error, DistributionError::InvalidData, IndexRange, identify, normalize,
};
use base64::{Engine as _, engine::general_purpose::STANDARD};
use ed25519_dalek::Signature;

pub const MAX_POINTER: usize = 16 << 10;
pub const MAX_MANIFEST: usize = 4 << 20;
/// Server settings come from the installation, never from a release bootstrap.
pub const CLIENT_CONFIG: &str = "config/clientinfo.toml";
const POINTER: &[u8] = b"lifthrasir/pointer/v1\0";
const MANIFEST: &[u8] = b"lifthrasir/manifest/v1\0";
#[cfg(feature = "publisher")]
pub use ed25519_dalek::SigningKey;
pub use ed25519_dalek::VerifyingKey;
use serde::{Deserialize, Serialize};

#[derive(Clone)]
pub struct Trust {
    pub channel: String,
    pub key: VerifyingKey,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Pointer {
    pub schema: u32,
    pub channel: String,
    pub sequence: u64,
    pub issued: u64,
    pub expires: u64,
    #[serde(with = "hex")]
    pub manifest_hash: [u8; 32],
    pub manifest_size: u64,
    #[serde(skip)]
    pub payload_hash: [u8; 32],
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Manifest {
    pub schema: u32,
    pub channel: String,
    pub content_version: u64,
    pub reader: u32,
    pub bootstrap: Vec<String>,
    pub ranges: Vec<IndexRange>,
}

#[cfg(feature = "publisher")]
#[derive(Clone)]
pub struct Publication {
    pub manifest: Manifest,
    pub sequence: u64,
    pub issued: u64,
    pub expires: u64,
}

#[cfg(feature = "publisher")]
pub struct SignedRelease {
    pub pointer: Vec<u8>,
    pub manifest: Vec<u8>,
}

pub(crate) mod hex {
    use serde::{Deserialize, Deserializer, Serializer, de::Error};
    pub fn serialize<S: Serializer>(bytes: &[u8; 32], s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(&blake3::Hash::from(*bytes).to_hex())
    }
    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<[u8; 32], D::Error> {
        let text = String::deserialize(d)?;
        if text.bytes().any(|b| b.is_ascii_uppercase()) {
            return Err(D::Error::custom("expected lowercase hex"));
        }
        blake3::Hash::from_hex(text)
            .map(Into::into)
            .map_err(D::Error::custom)
    }
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Envelope {
    payload: String,
    signature: String,
    version: u32,
}

/// Bind signatures to both the type and the unmodified payload bytes.
fn open(bytes: &[u8], limit: usize, context: &[u8], trust: &Trust) -> Result<Vec<u8>, Error> {
    if bytes.len() > limit {
        return Err(InvalidData("oversized metadata"));
    }
    let envelope: Envelope =
        serde_json::from_slice(bytes).map_err(|_| InvalidData("malformed envelope"))?;
    if envelope.version != 1 {
        return Err(InvalidData("unsupported envelope"));
    }
    let payload = STANDARD
        .decode(envelope.payload)
        .map_err(|_| InvalidData("invalid base64 payload"))?;
    let signature = STANDARD
        .decode(envelope.signature)
        .ok()
        .and_then(|b| Signature::from_slice(&b).ok())
        .ok_or(InvalidData("malformed signature"))?;
    trust
        .key
        .verify_strict(&[context, &payload].concat(), &signature)
        .map_err(|_| InvalidData("untrusted signature"))?;
    Ok(payload)
}

impl Pointer {
    /// Immutable release URL relative to the publication root.
    pub fn manifest_path(&self) -> String {
        format!("releases/{}.json", blake3::Hash::from(self.manifest_hash))
    }
}

/// Validate the pointer at startup. Sequence history belongs to the channel store.
pub fn verify_pointer(bytes: &[u8], trust: &Trust, now: u64) -> Result<Pointer, Error> {
    let p = authenticate_pointer(bytes, trust)?;
    if !(p.issued..p.expires).contains(&now) {
        return Err(InvalidData("pointer expired or not yet valid"));
    }
    Ok(p)
}

/// Publishers must advance even an expired pointer's sequence.
#[cfg(feature = "publisher")]
pub fn published_sequence(bytes: &[u8], trust: &Trust) -> Result<u64, Error> {
    Ok(authenticate_pointer(bytes, trust)?.sequence)
}

fn authenticate_pointer(bytes: &[u8], trust: &Trust) -> Result<Pointer, Error> {
    let payload = open(bytes, MAX_POINTER, POINTER, trust)?;
    let mut p: Pointer =
        serde_json::from_slice(&payload).map_err(|_| InvalidData("malformed pointer"))?;
    if p.schema != 1
        || p.channel != trust.channel
        || p.channel.is_empty()
        || p.channel.len() > 128
        || p.sequence == 0
        || !(1..=MAX_MANIFEST as u64).contains(&p.manifest_size)
    {
        return Err(InvalidData(
            "invalid pointer schema, channel, sequence or length",
        ));
    }
    p.payload_hash = identify(&payload).0;
    Ok(p)
}

/// Verify the exact file referenced by a previously authenticated pointer.
pub fn verify_manifest(bytes: &[u8], pointer: &Pointer, trust: &Trust) -> Result<Manifest, Error> {
    if pointer.channel != trust.channel
        || bytes.len() > MAX_MANIFEST
        || bytes.len() as u64 != pointer.manifest_size
        || identify(bytes).0 != pointer.manifest_hash
    {
        return Err(InvalidData("manifest identity mismatch"));
    }
    let payload = open(bytes, MAX_MANIFEST, MANIFEST, trust)?;
    let m: Manifest =
        serde_json::from_slice(&payload).map_err(|_| InvalidData("malformed manifest"))?;
    if m.channel != trust.channel || m.schema != 1 || m.reader != 1 {
        return Err(InvalidData("incompatible manifest or channel"));
    }
    if !(1..=8192).contains(&m.ranges.len()) || m.ranges.windows(2).any(|p| p[0].end > p[1].start) {
        return Err(InvalidData("invalid or overlapping index ranges"));
    }
    for range in &m.ranges {
        range.validate()?;
    }
    if !(1..=8192).contains(&m.bootstrap.len()) || m.bootstrap.windows(2).any(|p| p[0] >= p[1]) {
        return Err(InvalidData("invalid bootstrap list"));
    }
    for path in &m.bootstrap {
        let i = m.ranges.partition_point(|r| r.end <= *path);
        if path.len() > 4096
            || normalize(path)? != *path
            || path == CLIENT_CONFIG
            || !m.ranges.get(i).is_some_and(|r| r.contains(path))
        {
            return Err(Error::InvalidPath(path.clone()));
        }
    }
    Ok(m)
}

/// Generate a deterministic compact JSON envelope for offline publication.
#[cfg(feature = "publisher")]
fn seal(value: &impl Serialize, context: &[u8], key: &SigningKey) -> Result<Vec<u8>, Error> {
    use ed25519_dalek::Signer;
    let payload =
        serde_json::to_vec(value).map_err(|_| InvalidData("cannot serialize metadata"))?;
    let signature = key.sign(&[context, &payload].concat());
    let envelope = Envelope {
        version: 1,
        payload: STANDARD.encode(payload),
        signature: STANDARD.encode(signature.to_bytes()),
    };
    serde_json::to_vec(&envelope).map_err(|_| InvalidData("cannot serialize envelope"))
}

/// Sign the manifest first, then sign a renewable pointer to its exact file.
#[cfg(feature = "publisher")]
pub fn sign_release(input: &Publication, key: &SigningKey) -> Result<SignedRelease, Error> {
    let manifest = seal(&input.manifest, MANIFEST, key)?;
    let trust = Trust {
        channel: input.manifest.channel.clone(),
        key: key.verifying_key(),
    };
    let p = Pointer {
        schema: 1,
        channel: trust.channel.clone(),
        sequence: input.sequence,
        issued: input.issued,
        expires: input.expires,
        manifest_hash: identify(&manifest).0,
        manifest_size: manifest.len() as u64,
        payload_hash: [0; 32],
    };
    let pointer = seal(&p, POINTER, key)?;
    let verified = verify_pointer(&pointer, &trust, input.issued)?;
    verify_manifest(&manifest, &verified, &trust)?;
    Ok(SignedRelease { pointer, manifest })
}
