//! V1 interoperability and malformed input vectors.
#![cfg(not(target_arch = "wasm32"))]
mod common;
use common::assert_rejected;
use lifthrasir_distribution::*;

/// Byte offsets in a decoded index whose first row is the three-byte path `x/a`.
const COUNT: usize = 4;
const FIRST_ROW: usize = 8;
const SIZE: usize = FIRST_ROW + 2 + 3 + 32;
const CODEC: usize = SIZE + 8 + 8;
const ROW: usize = CODEC + 1 + 32 - FIRST_ROW;

#[test]
fn objects_round_trip_in_both_codecs() {
    for raw in [&b"abc"[..], b""] {
        let (stored, bytes) = encode_object(raw, Codec::Stored).unwrap();
        let (compressed, frame) = encode_object(raw, Codec::Zstd).unwrap();
        assert_eq!(decode_object(&stored, &bytes).unwrap(), raw);
        assert_eq!(decode_object(&compressed, &frame).unwrap(), raw);
        assert_eq!(stored.id, compressed.id);
        assert_ne!(stored.object_path(), compressed.object_path());
    }
}

#[test]
fn index_v1_bytes_are_stable() {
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
}

#[test]
fn large_namespace_splits_into_ordered_ranges() {
    let (entry, _) = encode_object(b"abc", Codec::Stored).unwrap();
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
fn object_must_match_its_descriptor() {
    let (entry, frame) = encode_object(&[42; 8192], Codec::Zstd).unwrap();
    let decode = |entry: Entry| decode_object(&entry, &frame);
    assert_rejected(decode(Entry { size: 1, ..entry }), "zstd length mismatch");
    let size = u64::MAX;
    assert_rejected(decode(Entry { size, ..entry }), "invalid object descriptor");
    let id = identify(b"");
    assert_rejected(decode(Entry { id, ..entry }), "decoded identity mismatch");
    let encoded_hash = [0; 32];
    assert_rejected(
        decode(Entry {
            encoded_hash,
            ..entry
        }),
        "object transfer mismatch",
    );
}

#[test]
fn object_frame_must_be_exactly_one_frame() {
    let (entry, frame) = encode_object(&[42; 8192], Codec::Zstd).unwrap();
    let doubled = [frame.clone(), frame.clone()].concat();
    for (bytes, reason) in [
        (&frame[..frame.len() - 1], "zstd"),
        (&doubled[..], "trailing bytes"),
    ] {
        let relabelled = Entry {
            transfer_size: bytes.len() as u64,
            encoded_hash: identify(bytes).0,
            ..entry
        };
        assert_rejected(decode_object(&relabelled, bytes), reason);
    }
}

#[test]
fn partition_rejects_paths_equal_after_normalization() {
    let (entry, _) = encode_object(b"abc", Codec::Stored).unwrap();
    assert!(matches!(
        partition(vec![("a".into(), entry), ("A".into(), entry)]),
        Err(DistributionError::InvalidPath(path)) if path == "a"
    ));
}

/// One valid two-row index: `x/a` then `x/b`.
fn two_rows() -> EncodedIndex {
    let (entry, _) = encode_object(b"abc", Codec::Stored).unwrap();
    partition(vec![("x/a".into(), entry), ("x/b".into(), entry)])
        .unwrap()
        .pop()
        .unwrap()
}

#[test]
fn index_frame_must_match_its_range() {
    let EncodedIndex { range, bytes } = two_rows();
    let decode = |range: IndexRange| decode_index(&range, &bytes);
    // Rejected from the declared size alone, before any allocation.
    for size in [u64::MAX, 10] {
        assert_rejected(
            decode(IndexRange {
                size,
                ..range.clone()
            }),
            "invalid index range",
        );
    }
    assert_rejected(
        decode(IndexRange {
            hash: [0; 32],
            ..range.clone()
        }),
        "index transfer mismatch",
    );
    // The second row now falls outside the half-open range.
    assert_rejected(
        decode(IndexRange {
            end: "x/b".into(),
            ..range.clone()
        }),
        "\"x/b\"",
    );
}

/// Decode edited rows under a range relabelled to match them, so only row checks can fail.
fn decode_rows(range: &IndexRange, raw: &[u8]) -> Result<Index, DistributionError> {
    let bytes = zstd::bulk::compress(raw, 3).unwrap();
    let relabelled = IndexRange {
        hash: identify(&bytes).0,
        size: raw.len() as u64,
        transfer_size: bytes.len() as u64,
        ..range.clone()
    };
    decode_index(&relabelled, &bytes)
}

#[test]
fn malformed_index_rows_are_rejected() {
    let EncodedIndex { range, bytes } = two_rows();
    let raw = zstd::bulk::decompress(&bytes, 1024).unwrap();
    assert_eq!(raw.len(), FIRST_ROW + 2 * ROW);
    for (offset, value, reason) in [
        (0, &b"LIX2"[..], "unsupported index version"),
        (COUNT, &[255; 4], "invalid row count"),
        (FIRST_ROW, &[255; 2], "oversized path"),
        (SIZE, &[255; 8], "invalid object descriptor"),
        (CODEC, &[2], "unknown codec"),
    ] {
        let mut bad = raw.clone();
        bad[offset..offset + value.len()].copy_from_slice(value);
        assert_rejected(decode_rows(&range, &bad), reason);
    }
    let mut descending = raw.clone();
    descending[FIRST_ROW..].rotate_left(ROW);
    assert_rejected(decode_rows(&range, &descending), "\"x/a\"");
    assert_rejected(decode_rows(&range, &raw[..raw.len() - 1]), "short record");
}
