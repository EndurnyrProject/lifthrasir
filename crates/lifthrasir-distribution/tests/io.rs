//! Portable backend contracts.
use futures_lite::future::block_on;
use lifthrasir_distribution::*;
use std::{
    sync::{Arc, Mutex},
    time::Duration,
};

#[derive(Default, Clone)]
struct Clock(Arc<Mutex<Vec<Duration>>>, Arc<Mutex<Vec<u16>>>);
impl Fetch for Clock {
    fn sleep(&self, d: Duration) -> IoFuture<'_, ()> {
        Box::pin(async move { self.0.lock().unwrap().push(d) })
    }
    fn get(&self, _: Request) -> IoFuture<'_, Result<Response, DistributionError>> {
        Box::pin(async move {
            let status = self.1.lock().unwrap().remove(0);
            match status {
                0 => Err(DistributionError::Transient("timeout".into())),
                1 => Err(DistributionError::Cancelled),
                _ => Ok(Response {
                    status,
                    bytes: vec![42],
                    etag: None,
                }),
            }
        })
    }
}

#[test]
fn bounded_get_retries_transient_only() {
    let clock = Clock::default();
    let backend = Backend::new(clock.clone(), MemoryStore::default());
    let get = |path: &str, n| block_on(backend.get(Request::new(path, n)));
    for path in [
        "https://other.invalid",
        "//host",
        "../escape",
        "objects/x/..",
        "%2e%2e/a",
        "a\\b",
        "a?b",
    ] {
        assert!(get(path, 1).is_err());
    }
    let latest = "latest.json";
    clock
        .1
        .lock()
        .unwrap()
        .extend([0, 503, 200, 429, 502, 504, 404, 302, 1, 200]);
    assert_eq!(get(latest, 1).unwrap().bytes, [42]);
    assert!(get(latest, 1).is_err());
    for _ in 0..4 {
        assert!(get(latest, 0).is_err());
    }
    assert!(clock.1.lock().unwrap().is_empty());
    assert_eq!(
        *clock.0.lock().unwrap(),
        [100, 200, 100, 200].map(Duration::from_millis)
    );
}

#[test]
fn store_conformance() {
    check_store(memory_backend());
}

pub fn check_store(backend: Backend) {
    use StoreOp::*;
    let id = identify(b"blob");
    let apply = |op| block_on(backend.apply(op));
    let read = || apply(Read(id, 4)).unwrap();
    assert_eq!(read(), StoreReply::Blob(None));
    assert!(apply(Promote(id, b"fake".to_vec())).is_err());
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
        assert!(
            apply(Accept(
                id,
                lifthrasir_distribution::Head {
                    sequence,
                    payload_hash,
                    ..head.clone()
                }
            ))
            .is_err()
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
