//! V1 interoperability and malformed input vectors.
use lifthrasir_distribution::*;

#[test]
fn wire_v1_golden() {
    for raw in [&b"abc"[..], b""] {
        let (stored, bytes) = encode_object(raw, Codec::Stored).unwrap();
        let (compressed, frame) = encode_object(raw, Codec::Zstd).unwrap();
        assert_eq!(decode_object(&stored, &bytes).unwrap(), raw);
        assert_eq!(decode_object(&compressed, &frame).unwrap(), raw);
        assert_eq!(stored.id, compressed.id);
        assert_ne!(stored.object_path(), compressed.object_path());
    }
    let (entry, _) = encode_object(b"abc", Codec::Stored).unwrap();
    let hex = "6437b3ac38465133ffb63b75273a8db548c558465d79db03fd359c6cd5bd9d85";
    assert_eq!(entry.object_path(), format!("objects/64/{hex}"));
    let index = partition(vec![("A".into(), entry)]).unwrap().pop().unwrap();
    let raw = zstd::bulk::decompress(&index.bytes, 92).unwrap();
    let actual: String = raw.iter().map(|b| format!("{b:02x}")).collect();
    assert_eq!(
        actual,
        format!("4c49583101000000010061{hex}0300000000000000030000000000000000{hex}")
    );
    assert!(index.range.contains("a"));
    assert!(!index.range.contains(&index.range.end));
    assert_eq!(
        decode_index(&index.range, &index.bytes).unwrap()["a"],
        entry
    );
    let rows = (0..9000)
        .map(|i| (format!("data/sprite/{i:04}"), entry))
        .collect();
    let shards = partition(rows).unwrap();
    assert!(shards.len() > 1);
    assert!(
        shards
            .windows(2)
            .all(|s| s[0].range.end <= s[1].range.start)
    );
    assert!(shards.last().unwrap().range.contains("data/sprite/8999"));
}

#[test]
fn rejects_oversized_index_before_allocation() {
    let (entry, frame) = encode_object(&[42; 8192], Codec::Zstd).unwrap();
    assert!(decode_object(&Entry { size: 1, ..entry }, &frame).is_err());
    assert!(
        decode_object(
            &Entry {
                size: u64::MAX,
                ..entry
            },
            &frame
        )
        .is_err()
    );
    assert!(
        decode_object(
            &Entry {
                id: identify(b""),
                ..entry
            },
            &frame
        )
        .is_err()
    );
    assert!(
        decode_object(
            &Entry {
                encoded_hash: [0; 32],
                ..entry
            },
            &frame
        )
        .is_err()
    );
    for bytes in [
        &frame[..frame.len() - 1],
        &[frame.clone(), frame.clone()].concat()[..],
    ] {
        let invalid = Entry {
            transfer_size: bytes.len() as u64,
            encoded_hash: identify(bytes).0,
            ..entry
        };
        assert!(decode_object(&invalid, bytes).is_err());
    }
    assert!(partition(vec![("a".into(), entry), ("A".into(), entry)]).is_err());
    let EncodedIndex { range, bytes } =
        partition(vec![("x/a".into(), entry), ("x/b".into(), entry)])
            .unwrap()
            .pop()
            .unwrap();
    assert!(
        decode_index(
            &IndexRange {
                size: u64::MAX,
                ..range.clone()
            },
            &bytes
        )
        .is_err()
    );
    assert!(
        decode_index(
            &IndexRange {
                size: 10,
                ..range.clone()
            },
            &bytes
        )
        .is_err()
    );
    assert!(
        decode_index(
            &IndexRange {
                hash: [0; 32],
                ..range.clone()
            },
            &bytes
        )
        .is_err()
    );
    assert!(
        decode_index(
            &IndexRange {
                end: "x/b".into(),
                ..range.clone()
            },
            &bytes
        )
        .is_err()
    );
    let raw = zstd::bulk::decompress(&bytes, 1024).unwrap();
    for (offset, value) in [
        (4, &[255; 4][..]),
        (8, &[255; 2]),
        (0, b"LIX2"),
        (45, &[255; 8]),
        (61, &[2]),
    ] {
        let mut bad = raw.clone();
        bad[offset..offset + value.len()].copy_from_slice(value);
        reject(&range, &bad);
    }
    let mut reversed = raw.clone();
    reversed[8..].rotate_left(86);
    reject(&range, &reversed);
    reject(&range, &raw[..raw.len() - 1]);
}

fn reject(range: &IndexRange, raw: &[u8]) {
    let bytes = zstd::bulk::compress(raw, 3).unwrap();
    let changed = IndexRange {
        hash: identify(&bytes).0,
        size: raw.len() as u64,
        transfer_size: bytes.len() as u64,
        ..range.clone()
    };
    assert!(decode_index(&changed, &bytes).is_err());
}
