//! Desktop adapter conformance on an isolated writable cache.
#![cfg(not(target_arch = "wasm32"))]
mod common;
use common::{assert_rejected, check_store};
use futures_lite::future::{block_on, poll_once};
use lifthrasir_distribution::*;
use std::path::Path;

fn open(directory: &Path, budget: u64) -> Backend {
    native_backend(options(directory, budget)).unwrap()
}

fn options(directory: &Path, budget: u64) -> NativeOptions {
    NativeOptions {
        root: "https://example.invalid/dist/".into(),
        directory: directory.into(),
        scope: identify(b"publisher"),
        budget,
    }
}

fn apply(backend: &Backend, op: StoreOp) -> StoreReply {
    block_on(backend.apply(op)).unwrap()
}

fn put(backend: &Backend, bytes: &[u8]) {
    apply(backend, StoreOp::Promote(identify(bytes), bytes.into()));
}

fn read(backend: &Backend, bytes: &[u8]) -> StoreReply {
    apply(backend, StoreOp::Read(identify(bytes), bytes.len() as u64))
}

const MISS: StoreReply = StoreReply::Blob(None);

#[test]
fn rejects_plain_http_root() {
    let tmp = tempfile::tempdir().unwrap();
    let plain = NativeOptions {
        root: "http://127.0.0.1/".into(),
        ..options(tmp.path(), 8)
    };
    assert_rejected(native_backend(plain), "expected HTTPS distribution root");
}

#[test]
fn native_store_conformance() {
    let tmp = tempfile::tempdir().unwrap();
    check_store(open(tmp.path(), 8));
}

#[test]
fn history_and_blobs_survive_restart() {
    let tmp = tempfile::tempdir().unwrap();
    let scope = identify(b"publisher");
    let head = Head {
        sequence: 2,
        payload_hash: [7; 32],
        pointer: vec![1],
        etag: None,
    };
    let first = open(tmp.path(), 8);
    apply(&first, StoreOp::Accept(scope, head.clone()));
    put(&first, b"blob");
    drop(first);
    let second = open(tmp.path(), 8);
    assert_eq!(
        apply(&second, StoreOp::Head(scope)),
        StoreReply::Head(Some(head))
    );
    assert_eq!(
        read(&second, b"blob"),
        StoreReply::Blob(Some(b"blob".into()))
    );
}

#[test]
fn budget_evicts_least_recently_used_unpinned_blob() {
    let tmp = tempfile::tempdir().unwrap();
    // Room for exactly two four-byte blobs.
    let b = open(tmp.path(), 8);
    put(&b, b"blob");
    apply(&b, StoreOp::Pin(identify(b"blob")));
    put(&b, b"old!");
    put(&b, b"new!");
    assert_eq!(read(&b, b"old!"), MISS, "the pinned blob is older but kept");
    apply(&b, StoreOp::Unpin(identify(b"blob")));
    assert_eq!(read(&b, b"blob"), StoreReply::Blob(Some(b"blob".into())));
    put(&b, b"next");
    assert_eq!(
        read(&b, b"new!"),
        MISS,
        "reading `blob` made it most recent"
    );
}

#[test]
fn cancelled_promote_leaves_no_partial_blob() {
    let tmp = tempfile::tempdir().unwrap();
    let b = open(tmp.path(), 1 << 22);
    let large = vec![7; 1 << 21];
    let id = identify(&large);
    drop(block_on(poll_once(
        b.apply(StoreOp::Promote(id, large.clone())),
    )));
    // The write may or may not have finished before the drop. Both are fine;
    // a truncated or corrupt blob is not.
    match apply(&b, StoreOp::Read(id, 1 << 21)) {
        StoreReply::Blob(None) => {}
        StoreReply::Blob(Some(data)) => assert!(data == large),
        other => panic!("{other:?}"),
    }
}
