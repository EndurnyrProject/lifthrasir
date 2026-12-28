//! Desktop adapter conformance on an isolated writable cache.
#![cfg(not(target_arch = "wasm32"))]
#[path = "io.rs"]
mod conformance;
use futures_lite::future::{block_on, poll_once};
use lifthrasir_distribution::*;

#[test]
fn native_cache_survives_restart() {
    let tmp = tempfile::tempdir().unwrap();
    let opts = NativeOptions {
        root: "https://example.invalid/dist/".into(),
        directory: tmp.path().into(),
        scope: identify(b"publisher"),
        budget: 8,
    };
    assert!(
        native_backend(NativeOptions {
            root: "http://127.0.0.1/".into(),
            ..opts.clone()
        })
        .is_err()
    );
    let open = || native_backend(opts.clone()).unwrap();
    conformance::check_store(open());
    let b = open();
    let op = |op| block_on(b.apply(op)).unwrap();
    let key = identify(b"blob");
    assert!(matches!(
        op(StoreOp::Head(key)),
        StoreReply::Head(Some(Head { sequence: 2, .. }))
    ));
    let put = |bytes: &[u8]| op(StoreOp::Promote(identify(bytes), bytes.into()));
    put(b"blob");
    op(StoreOp::Pin(key));
    put(b"old!");
    put(b"new!");
    assert_eq!(
        op(StoreOp::Read(identify(b"old!"), 4)),
        StoreReply::Blob(None)
    );
    op(StoreOp::Unpin(key));
    assert_eq!(
        op(StoreOp::Read(key, 4)),
        StoreReply::Blob(Some(b"blob".to_vec()))
    );
    put(b"next");
    assert_eq!(
        op(StoreOp::Read(identify(b"new!"), 4)),
        StoreReply::Blob(None)
    );
    drop(b);
    assert_eq!(
        block_on(open().apply(StoreOp::Read(key, 4))).unwrap(),
        StoreReply::Blob(Some(b"blob".to_vec()))
    );
    let b = native_backend(NativeOptions {
        budget: 1 << 22,
        ..opts
    })
    .unwrap();
    let large = vec![7; 1 << 21];
    let id = identify(&large);
    drop(block_on(poll_once(
        b.apply(StoreOp::Promote(id, large.clone())),
    )));
    if let StoreReply::Blob(Some(data)) = block_on(b.apply(StoreOp::Read(id, 1 << 21))).unwrap() {
        assert_eq!(data, large);
    }
}
