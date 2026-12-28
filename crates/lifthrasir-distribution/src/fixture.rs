//! Signed releases built in memory for tests and local examples.
use crate::{
    Codec, DistributionError as Error, Manifest, MemoryFetch, Publication, Response, SigningKey,
    Trust, encode_object, partition, sign_release, verify_pointer,
};

/// One signed release. Set the public fields to shape a case.
pub struct Fixture<'a> {
    pub key: SigningKey,
    pub channel: &'a str,
    /// Also used as the manifest content version.
    pub sequence: u64,
    pub issued: u64,
    pub expires: u64,
    pub codec: Codec,
    /// Logical path and decoded bytes.
    pub rows: &'a [(&'a str, &'a [u8])],
    /// Sorted logical paths, each present in `rows`.
    pub bootstrap: Vec<String>,
}

impl<'a> Fixture<'a> {
    /// Sequence 1 on `stable`, stored objects, valid from second 1 onward, bootstrapping the
    /// first row. The key is fixed public test material, never a publishing key.
    pub fn new(rows: &'a [(&'a str, &'a [u8])]) -> Self {
        Self {
            key: SigningKey::from_bytes(&[23; 32]),
            channel: "stable",
            sequence: 1,
            issued: 1,
            expires: u64::MAX,
            codec: Codec::Stored,
            rows,
            bootstrap: rows.first().map(|row| row.0.into()).into_iter().collect(),
        }
    }

    /// What an installation of this publisher and channel trusts.
    pub fn trust(&self) -> Trust {
        Trust {
            channel: self.channel.into(),
            key: self.key.verifying_key(),
        }
    }

    /// Every file under the publication root, as relative path and bytes.
    pub fn files(&self) -> Result<Vec<(String, Vec<u8>)>, Error> {
        let mut files = vec![];
        let mut entries = vec![];
        for (path, raw) in self.rows {
            let (entry, data) = encode_object(raw, self.codec)?;
            files.push((entry.object_path(), data));
            entries.push((path.to_string(), entry));
        }
        let mut ranges = vec![];
        for index in partition(entries)? {
            files.push((index.range.index_path(), index.bytes));
            ranges.push(index.range);
        }
        let manifest = Manifest {
            schema: 1,
            channel: self.channel.into(),
            content_version: self.sequence,
            reader: 1,
            bootstrap: self.bootstrap.clone(),
            ranges,
        };
        let signed = sign_release(
            &Publication {
                manifest,
                sequence: self.sequence,
                issued: self.issued,
                expires: self.expires,
            },
            &self.key,
        )?;
        let pointer = verify_pointer(&signed.pointer, &self.trust(), self.issued)?;
        files.push((pointer.manifest_path(), signed.manifest));
        files.push(("latest.json".into(), signed.pointer));
        Ok(files)
    }
}

impl MemoryFetch {
    /// Serve the release, replacing `latest.json` and keeping older files.
    pub fn publish(&self, fixture: &Fixture) -> Trust {
        let mut responses = self.responses.lock().unwrap();
        for (path, bytes) in fixture.files().expect("valid fixture") {
            responses.insert(
                path,
                Response {
                    status: 200,
                    bytes,
                    etag: None,
                },
            );
        }
        fixture.trust()
    }
}
