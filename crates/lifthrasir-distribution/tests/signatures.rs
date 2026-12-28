//! Public fixtures only. The test seed has no production authority.
use base64::{Engine as _, engine::general_purpose::STANDARD};
use ed25519_dalek::Signer;
use lifthrasir_distribution::*;
use serde_json::json;

/// Produce independently signed invalid payloads to exercise post-signature checks.
fn envelope(context: &[u8], payload: &impl serde::Serialize, key: &SigningKey) -> Vec<u8> {
    let body = serde_json::to_vec(payload).unwrap();
    let signature = key.sign(&[context, &body].concat());
    serde_json::to_vec(&json!({"version":1,"payload":STANDARD.encode(body),"signature":STANDARD.encode(signature.to_bytes())})).unwrap()
}

#[test]
fn signed_release_vectors() {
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
    let mut input = Publication {
        manifest: manifest.clone(),
        sequence: 2,
        issued: 10,
        expires: 20,
    };
    let release = sign_release(&input, &key).unwrap();
    let p = verify_pointer(&release.pointer, &trust, 10).unwrap();
    assert_eq!(
        verify_manifest(&release.manifest, &p, &trust).unwrap(),
        manifest
    );
    assert_eq!(
        release.manifest,
        envelope(b"lifthrasir/manifest/v1\0", &manifest, &key)
    );
    assert_eq!(
        release.pointer,
        envelope(b"lifthrasir/pointer/v1\0", &p, &key)
    );
    for now in [9, 20, u64::MAX] {
        assert!(verify_pointer(&release.pointer, &trust, now).is_err());
    }
    for bad in [
        Trust {
            channel: "beta".into(),
            ..trust.clone()
        },
        Trust {
            key: SigningKey::from_bytes(&[1; 32]).verifying_key(),
            ..trust.clone()
        },
    ] {
        assert!(verify_pointer(&release.pointer, &bad, 11).is_err());
        assert!(verify_manifest(&release.manifest, &p, &bad).is_err());
    }
    let swapped = envelope(b"lifthrasir/manifest/v1\0", &p, &key);
    assert!(verify_pointer(&swapped, &trust, 11).is_err());
    let mut changed = release.pointer.clone();
    let index = changed
        .windows(11)
        .position(|w| w == b"\"payload\":\"")
        .unwrap()
        + 11;
    changed[index] = b'A';
    assert!(verify_pointer(&changed, &trust, 11).is_err());
    changed = release.manifest.clone();
    changed[0] ^= 1;
    assert!(verify_manifest(&changed, &p, &trust).is_err());
    assert!(
        verify_pointer(
            &[release.pointer.clone(), vec![b' '; 16384]].concat(),
            &trust,
            11
        )
        .is_err()
    );
    for bad in [
        Pointer {
            schema: 2,
            ..p.clone()
        },
        Pointer {
            manifest_size: u64::MAX,
            ..p.clone()
        },
    ] {
        assert!(
            verify_pointer(
                &envelope(b"lifthrasir/pointer/v1\0", &bad, &key),
                &trust,
                11
            )
            .is_err()
        );
    }
    for bad in [
        Manifest {
            schema: 2,
            ..manifest.clone()
        },
        Manifest {
            reader: 2,
            ..manifest.clone()
        },
        Manifest {
            ranges: vec![manifest.ranges[0].clone(); 2],
            ..manifest.clone()
        },
        Manifest {
            bootstrap: vec!["../outside".into()],
            ..manifest.clone()
        },
    ] {
        let data = envelope(b"lifthrasir/manifest/v1\0", &bad, &key);
        let descriptor = Pointer {
            manifest_hash: identify(&data).0,
            manifest_size: data.len() as u64,
            ..p.clone()
        };
        assert!(verify_manifest(&data, &descriptor, &trust).is_err());
    }
    input.sequence += 1;
    let renewed = sign_release(&input, &key).unwrap();
    assert_eq!(renewed.manifest, release.manifest);
    assert_eq!(
        verify_pointer(&renewed.pointer, &trust, 11)
            .unwrap()
            .sequence,
        3
    );
}
