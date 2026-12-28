//! Signed in-memory origin shared by native installation tests.
use lifthrasir_distribution::*;

pub fn publish(http: &MemoryFetch, sequence: u64, rows: &[(&str, &[u8])], codec: Codec) -> Trust {
    let key = SigningKey::from_bytes(&[37; 32]);
    let trust = Trust {
        channel: "stable".into(),
        key: key.verifying_key(),
    };
    let mut files = http.responses.lock().unwrap();
    let mut put = |path: String, bytes| {
        files.insert(
            path,
            Response {
                status: 200,
                bytes,
                etag: None,
            },
        );
    };
    let mut entries = vec![];
    for (path, raw) in rows {
        let (entry, data) = encode_object(raw, codec).unwrap();
        put(entry.object_path(), data);
        entries.push((path.to_string(), entry));
    }
    let mut ranges = vec![];
    for index in partition(entries).unwrap() {
        put(index.range.index_path(), index.bytes);
        ranges.push(index.range);
    }
    let manifest = Manifest {
        schema: 1,
        reader: 1,
        channel: trust.channel.clone(),
        content_version: sequence,
        ranges,
        bootstrap: vec![rows[0].0.into()],
    };
    let signed = sign_release(
        &Publication {
            manifest,
            sequence,
            issued: 1,
            expires: u64::MAX,
        },
        &key,
    )
    .unwrap();
    put(
        verify_pointer(&signed.pointer, &trust, 1)
            .unwrap()
            .manifest_path(),
        signed.manifest,
    );
    put("latest.json".into(), signed.pointer);
    trust
}
