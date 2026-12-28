//! Public fixtures only. The test seed has no production authority.
#![cfg(not(target_arch = "wasm32"))]
mod common;
use base64::{Engine as _, engine::general_purpose::STANDARD};
use common::assert_rejected;
use ed25519_dalek::Signer;
use lifthrasir_distribution::*;
use serde_json::json;

const MANIFEST: &[u8] = b"lifthrasir/manifest/v1\0";
const POINTER: &[u8] = b"lifthrasir/pointer/v1\0";
const INVALID_POINTER: &str = "invalid pointer schema, channel, sequence or length";

/// Produce independently signed invalid payloads to exercise post-signature checks.
fn envelope(context: &[u8], payload: &impl serde::Serialize, key: &SigningKey) -> Vec<u8> {
    let body = serde_json::to_vec(payload).unwrap();
    let signature = key.sign(&[context, &body].concat());
    serde_json::to_vec(&json!({"version":1,"payload":STANDARD.encode(body),"signature":STANDARD.encode(signature.to_bytes())})).unwrap()
}

/// Sequence 2, valid for seconds 10 to 19.
struct Signed {
    key: SigningKey,
    trust: Trust,
    input: Publication,
    release: SignedRelease,
    pointer: Pointer,
}

fn signed() -> Signed {
    let key = SigningKey::from_bytes(&[7; 32]);
    let trust = Trust {
        channel: "stable".into(),
        key: key.verifying_key(),
    };
    let manifest = Manifest {
        schema: 1,
        channel: trust.channel.clone(),
        content_version: 42,
        reader: 1,
        bootstrap: vec!["ui/button".into()],
        ranges: vec![IndexRange {
            start: "ui/button".into(),
            end: "ui/button\0".into(),
            size: 100,
            hash: [1; 32],
            transfer_size: 80,
        }],
    };
    let input = Publication {
        manifest,
        sequence: 2,
        issued: 10,
        expires: 20,
    };
    let release = sign_release(&input, &key).unwrap();
    let pointer = verify_pointer(&release.pointer, &trust, 10).unwrap();
    Signed {
        key,
        trust,
        input,
        release,
        pointer,
    }
}

#[test]
fn signs_deterministic_envelopes() {
    let s = signed();
    assert_eq!(
        verify_manifest(&s.release.manifest, &s.pointer, &s.trust).unwrap(),
        s.input.manifest
    );
    assert_eq!(
        s.release.manifest,
        envelope(MANIFEST, &s.input.manifest, &s.key)
    );
    assert_eq!(s.release.pointer, envelope(POINTER, &s.pointer, &s.key));
}

#[test]
fn pointer_is_valid_only_inside_its_window() {
    let s = signed();
    for now in [9, 20, u64::MAX] {
        assert_rejected(
            verify_pointer(&s.release.pointer, &s.trust, now),
            "pointer expired or not yet valid",
        );
    }
}

#[test]
fn rejects_another_channel() {
    let s = signed();
    let beta = Trust {
        channel: "beta".into(),
        ..s.trust.clone()
    };
    assert_rejected(
        verify_pointer(&s.release.pointer, &beta, 11),
        INVALID_POINTER,
    );
    assert_rejected(
        verify_manifest(&s.release.manifest, &s.pointer, &beta),
        "manifest identity mismatch",
    );
}

#[test]
fn rejects_another_key() {
    let s = signed();
    let other = Trust {
        key: SigningKey::from_bytes(&[1; 32]).verifying_key(),
        ..s.trust.clone()
    };
    assert_rejected(
        verify_pointer(&s.release.pointer, &other, 11),
        "untrusted signature",
    );
    assert_rejected(
        verify_manifest(&s.release.manifest, &s.pointer, &other),
        "untrusted signature",
    );
}

#[test]
fn signature_binds_the_document_type() {
    let s = signed();
    let as_manifest = envelope(MANIFEST, &s.pointer, &s.key);
    assert_rejected(
        verify_pointer(&as_manifest, &s.trust, 11),
        "untrusted signature",
    );
}

#[test]
fn rejects_edited_bytes() {
    let s = signed();
    let mut pointer = s.release.pointer.clone();
    let payload = pointer
        .windows(11)
        .position(|w| w == b"\"payload\":\"")
        .unwrap()
        + 11;
    assert_ne!(pointer[payload], b'A');
    pointer[payload] = b'A';
    assert_rejected(
        verify_pointer(&pointer, &s.trust, 11),
        "untrusted signature",
    );
    let mut manifest = s.release.manifest.clone();
    manifest[0] ^= 1;
    assert_rejected(
        verify_manifest(&manifest, &s.pointer, &s.trust),
        "manifest identity mismatch",
    );
}

#[test]
fn rejects_oversized_pointer() {
    let s = signed();
    let padded = [s.release.pointer.clone(), vec![b' '; MAX_POINTER]].concat();
    assert_rejected(verify_pointer(&padded, &s.trust, 11), "oversized metadata");
}

#[test]
fn rejects_signed_but_invalid_pointer() {
    let s = signed();
    for bad in [
        Pointer {
            schema: 2,
            ..s.pointer.clone()
        },
        Pointer {
            manifest_size: u64::MAX,
            ..s.pointer.clone()
        },
    ] {
        let data = envelope(POINTER, &bad, &s.key);
        assert_rejected(verify_pointer(&data, &s.trust, 11), INVALID_POINTER);
    }
}

#[test]
fn rejects_signed_but_invalid_manifest() {
    let s = signed();
    let manifest = &s.input.manifest;
    for (bad, reason) in [
        (
            Manifest {
                schema: 2,
                ..manifest.clone()
            },
            "incompatible manifest or channel",
        ),
        (
            Manifest {
                reader: 2,
                ..manifest.clone()
            },
            "incompatible manifest or channel",
        ),
        (
            Manifest {
                ranges: vec![manifest.ranges[0].clone(); 2],
                ..manifest.clone()
            },
            "invalid or overlapping index ranges",
        ),
        (
            Manifest {
                bootstrap: vec!["../outside".into()],
                ..manifest.clone()
            },
            "\"../outside\"",
        ),
    ] {
        let data = envelope(MANIFEST, &bad, &s.key);
        let descriptor = Pointer {
            manifest_hash: identify(&data).0,
            manifest_size: data.len() as u64,
            ..s.pointer.clone()
        };
        assert_rejected(verify_manifest(&data, &descriptor, &s.trust), reason);
    }
}

#[test]
fn renewal_resigns_the_same_manifest() {
    let mut s = signed();
    s.input.sequence += 1;
    let renewed = sign_release(&s.input, &s.key).unwrap();
    assert_eq!(renewed.manifest, s.release.manifest);
    assert_eq!(
        verify_pointer(&renewed.pointer, &s.trust, 11)
            .unwrap()
            .sequence,
        3
    );
}
