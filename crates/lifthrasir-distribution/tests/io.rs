//! Portable backend contracts.
mod common;
use common::{assert_rejected, check_store};
use futures_lite::future::block_on;
use lifthrasir_distribution::*;
use std::{
    collections::VecDeque,
    sync::{Arc, Mutex},
    time::Duration,
};

/// What the scripted origin does with one request.
enum Reply {
    Timeout,
    Cancel,
    /// Answer with this status and a one-byte body.
    Status(u16),
}
use Reply::*;

/// Replies in order and records every backoff delay.
#[derive(Default, Clone)]
struct Script {
    replies: Arc<Mutex<VecDeque<Reply>>>,
    sleeps: Arc<Mutex<Vec<Duration>>>,
}
impl Fetch for Script {
    fn sleep(&self, d: Duration) -> IoFuture<'_, ()> {
        Box::pin(async move { self.sleeps.lock().unwrap().push(d) })
    }
    fn get(&self, _: Request) -> IoFuture<'_, Result<Response, DistributionError>> {
        Box::pin(async move {
            match self.replies.lock().unwrap().pop_front().unwrap() {
                Timeout => Err(DistributionError::Transient("timeout".into())),
                Cancel => Err(DistributionError::Cancelled),
                Status(status) => Ok(Response {
                    status,
                    bytes: vec![42],
                    etag: None,
                }),
            }
        })
    }
}

/// Fetch `latest.json` with a byte limit against the scripted replies.
fn get(
    replies: impl IntoIterator<Item = Reply>,
    limit: u64,
) -> (Result<Response, DistributionError>, Script) {
    let script = Script::default();
    script.replies.lock().unwrap().extend(replies);
    let backend = Backend::new(script.clone(), MemoryStore::default());
    let result = block_on(backend.get(Request::new("latest.json", limit)));
    assert!(script.replies.lock().unwrap().is_empty());
    (result, script)
}

fn sleeps(script: &Script) -> Vec<u128> {
    let sleeps = script.sleeps.lock().unwrap();
    sleeps.iter().map(Duration::as_millis).collect()
}

#[test]
fn rejects_paths_outside_the_origin() {
    let http = MemoryFetch::default();
    let backend = Backend::new(http.clone(), MemoryStore::default());
    for path in [
        "https://other.invalid",
        "//host",
        "../escape",
        "objects/x/..",
        "%2e%2e/a",
        "a\\b",
        "a?b",
    ] {
        assert!(matches!(
            block_on(backend.get(Request::new(path, 1))),
            Err(DistributionError::InvalidPath(p)) if p == path
        ));
    }
    assert!(http.requests.lock().unwrap().is_empty());
}

#[test]
fn retries_transient_failures_with_backoff() {
    let (result, script) = get([Timeout, Status(503), Status(200)], 1);
    assert_eq!(result.unwrap().bytes, [42]);
    assert_eq!(sleeps(&script), [100, 200]);
}

#[test]
fn gives_up_after_two_retries() {
    let (result, script) = get([Status(429), Status(502), Status(504)], 1);
    assert!(matches!(
        result,
        Err(DistributionError::Transient(e)) if e == "latest.json: HTTP 504"
    ));
    assert_eq!(sleeps(&script), [100, 200]);
}

#[test]
fn never_retries_permanent_failures() {
    for status in [404, 302] {
        let (result, script) = get([Status(status)], 1);
        assert_rejected(result, &format!("latest.json: HTTP {status}"));
        assert!(sleeps(&script).is_empty());
    }
    let (result, script) = get([Cancel], 1);
    assert!(matches!(result, Err(DistributionError::Cancelled)));
    assert!(sleeps(&script).is_empty());
}

#[test]
fn rejects_body_over_the_limit() {
    let (result, _) = get([Status(200)], 0);
    assert_rejected(result, "latest.json exceeds byte limit");
}

#[test]
fn memory_store_conformance() {
    check_store(Backend::new(MemoryFetch::default(), MemoryStore::default()));
}
