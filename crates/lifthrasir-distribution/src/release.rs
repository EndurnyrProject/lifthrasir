//! Online revalidation and immutable session membership.
use crate::{
    Backend, ContentId, DistributionError as Error, Entry, Head, Index, MAX_POINTER, Manifest,
    Pointer, Request, StoreOp, StoreReply, Trust, Validator, decode_index, identify, normalize,
    verify_manifest, verify_pointer,
};
use async_lock::OnceCell;

/// A session only consults ranges authenticated at startup.
pub struct Release {
    backend: Backend,
    pointer: Pointer,
    manifest: Manifest,
    indexes: Vec<OnceCell<Index>>,
}

impl Trust {
    /// Publisher history follows the key and channel, even across origin changes.
    pub fn scope(&self) -> ContentId {
        identify(&[self.key.as_bytes().as_slice(), self.channel.as_bytes()].concat())
    }
}

/// A 304 alone cannot authorize an expired, missing or different cached pointer.
async fn revalidate(backend: &Backend, trust: &Trust, now: u64) -> Result<Pointer, Error> {
    let scope = trust.scope();
    let StoreReply::Head(previous) = backend.apply(StoreOp::Head(scope)).await? else {
        return Err(Error::Storage("missing history response".into()));
    };
    let root = backend.fetch.root();
    let mut request = Request::new("latest.json", MAX_POINTER as u64);
    request.etag = previous
        .as_ref()
        .and_then(|h| h.etag.as_ref())
        .filter(|v| v.root == root)
        .map(|v| v.tag.clone());
    let mut response = backend.get(request.clone()).await?;
    if response.status == 304 {
        if let Some(head) = previous
            && request.etag.is_some()
            && (response.etag.is_none() || response.etag == request.etag)
            && let Ok(p) = verify_pointer(&head.pointer, trust, now)
            && p.sequence == head.sequence
            && p.payload_hash == head.payload_hash
        {
            backend.apply(StoreOp::Accept(scope, head)).await?;
            return Ok(p);
        }
        request.etag = None;
        response = backend.get(request).await?;
        if response.status != 200 {
            return Err(Error::InvalidData(
                "latest.json: unconditional request returned 304",
            ));
        }
    }
    let pointer = verify_pointer(&response.bytes, trust, now)?;
    let head = Head {
        sequence: pointer.sequence,
        payload_hash: pointer.payload_hash,
        pointer: response.bytes,
        etag: response.etag.map(|tag| Validator {
            root: root.into(),
            tag,
        }),
    };
    backend.apply(StoreOp::Accept(scope, head)).await?;
    Ok(pointer)
}

/// Treat cached metadata as untrusted. Corrupt copies are misses, not empty indexes.
async fn metadata<T>(
    backend: &Backend,
    path: String,
    hash: [u8; 32],
    size: u64,
    verify: impl Fn(&[u8]) -> Result<T, Error>,
) -> Result<T, Error> {
    let id = ContentId(hash);
    if let StoreReply::Blob(Some(bytes)) = backend.apply(StoreOp::Read(id, size)).await? {
        if let Ok(value) = verify(&bytes) {
            return Ok(value);
        }
        backend.apply(StoreOp::Invalidate(id)).await?;
    }
    let bytes = backend.get(Request::new(&path, size)).await?.bytes;
    let value = verify(&bytes).map_err(|e| Error::Delivery(format!("{path}: {e}")))?;
    backend.apply(StoreOp::Promote(id, bytes)).await?;
    Ok(value)
}

/// Revalidate online and record the sequence before fetching any release data.
pub async fn pin(backend: &Backend, trust: &Trust, now: u64) -> Result<Release, Error> {
    let pointer = revalidate(backend, trust, now)
        .await
        .map_err(|e| Error::Delivery(format!("{}/latest.json: {e}", trust.channel)))?;
    let manifest = metadata(
        backend,
        pointer.manifest_path(),
        pointer.manifest_hash,
        pointer.manifest_size,
        |bytes| verify_manifest(bytes, &pointer, trust),
    )
    .await?;
    let indexes = manifest.ranges.iter().map(|_| OnceCell::new()).collect();
    Ok(Release {
        backend: backend.clone(),
        pointer,
        manifest,
        indexes,
    })
}
impl Release {
    /// The authenticated target, independent of later publications.
    pub fn pointer(&self) -> &Pointer {
        &self.pointer
    }
    /// The complete range and bootstrap declarations.
    pub fn manifest(&self) -> &Manifest {
        &self.manifest
    }
    /// Initialize once per partition. Failed or cancelled attempts can be retried.
    async fn index(&self, i: usize) -> Result<&Index, Error> {
        let r = &self.manifest.ranges[i];
        self.indexes[i]
            .get_or_try_init(|| {
                metadata(
                    &self.backend,
                    r.index_path(),
                    r.hash,
                    r.transfer_size,
                    |bytes| decode_index(r, bytes),
                )
            })
            .await
    }
    /// A missing row is distinct from an unavailable partition.
    pub async fn lookup(&self, path: &str) -> Result<Option<Entry>, Error> {
        let path = normalize(path)?;
        let ranges = &self.manifest.ranges;
        let i = ranges.partition_point(|r| r.end <= path);
        if !ranges.get(i).is_some_and(|r| r.contains(&path)) {
            return Ok(None);
        }
        Ok(self.index(i).await?.get(&path).copied())
    }
    /// Enumerate a normalized prefix in order. An empty prefix selects every row.
    pub async fn entries(&self, prefix: &str) -> Result<Vec<(String, Entry)>, Error> {
        let prefix = match prefix {
            "" => String::new(),
            p if p.ends_with(['/', '\\']) => format!("{}/", normalize(&p[..p.len() - 1])?),
            p => normalize(p)?,
        };
        let mut rows = Vec::new();
        for (i, r) in self.manifest.ranges.iter().enumerate() {
            if r.end <= prefix {
                continue;
            }
            if r.start > prefix && !r.start.starts_with(&prefix) {
                break;
            }
            for (p, e) in self
                .index(i)
                .await?
                .range(prefix.clone()..)
                .take_while(|(p, _)| p.starts_with(&prefix))
            {
                rows.push((p.clone(), *e));
            }
        }
        Ok(rows)
    }
}
