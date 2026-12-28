//! Helpers shared by the distribution tests.
#![allow(dead_code)]
use futures_lite::future::block_on;
use lifthrasir_distribution::*;

/// Publish `rows` as one sequence of the fixture channel.
#[cfg(not(target_arch = "wasm32"))]
pub fn publish(http: &MemoryFetch, sequence: u64, rows: &[(&str, &[u8])], codec: Codec) -> Trust {
    http.publish(&Fixture {
        sequence,
        codec,
        ..Fixture::new(rows)
    })
}

/// Fail unless the error names `reason`, so an earlier check cannot satisfy the test.
#[track_caller]
pub fn assert_rejected<T>(result: Result<T, DistributionError>, reason: &str) {
    let Err(error) = result else {
        panic!("expected failure: {reason}");
    };
    let error = error.to_string();
    assert!(error.contains(reason), "expected {reason:?}, got {error:?}");
}

/// Contract every store adapter must satisfy.
pub fn check_store(backend: Backend) {
    use StoreOp::*;
    let id = identify(b"blob");
    let apply = |op| block_on(backend.apply(op));
    let read = || apply(Read(id, 4)).unwrap();
    assert_eq!(read(), StoreReply::Blob(None));
    assert_rejected(
        apply(Promote(id, b"fake".to_vec())),
        "cache identity mismatch",
    );
    apply(Promote(id, b"blob".to_vec())).unwrap();
    apply(Pin(id)).unwrap();
    assert_eq!(apply(Evict(id)).unwrap(), StoreReply::Pinned);
    assert_eq!(read(), StoreReply::Blob(Some(b"blob".to_vec())));
    apply(Unpin(id)).unwrap();
    apply(Evict(id)).unwrap();
    assert_eq!(read(), StoreReply::Blob(None));
    apply(Promote(id, b"blob".to_vec())).unwrap();
    apply(Invalidate(id)).unwrap();
    assert_eq!(read(), StoreReply::Blob(None));
    let head = lifthrasir_distribution::Head {
        sequence: 2,
        payload_hash: id.0,
        pointer: vec![1],
        etag: None,
    };
    apply(Accept(id, head.clone())).unwrap();
    apply(Accept(id, head.clone())).unwrap();
    for (sequence, payload_hash) in [(1, id.0), (2, [0; 32])] {
        let stale = lifthrasir_distribution::Head {
            sequence,
            payload_hash,
            ..head.clone()
        };
        assert_rejected(
            apply(Accept(id, stale)),
            "replayed or conflicting publication sequence",
        );
    }
    assert_eq!(apply(Head(id)).unwrap(), StoreReply::Head(Some(head)));
    #[cfg(not(target_arch = "wasm32"))]
    {
        fn send(_: impl Send + 'static) {}
        send(async move {
            backend.apply(Read(id, 4)).await?;
            backend.get(Request::new("latest.json", 1)).await
        });
    }
}
