//! Real signed fixtures over a replaceable test origin.
#![cfg(not(target_arch = "wasm32"))]
mod common;
use common::assert_rejected;
use futures_lite::future::block_on;
use lifthrasir_distribution::*;
use std::{
    sync::atomic::{AtomicUsize, Ordering},
    time::Duration,
};

/// Publish one byte under two paths. Only the pointer is revalidated, so only it has an ETag.
fn serve(http: &MemoryFetch, sequence: u64, version: u8) -> Trust {
    let bytes = [version];
    let trust = http.publish(&Fixture {
        sequence,
        expires: 5,
        ..Fixture::new(&[("ui/login", &bytes), ("maps/a", &bytes)])
    });
    let mut responses = http.responses.lock().unwrap();
    responses.get_mut("latest.json").unwrap().etag = Some(format!("\"{sequence}\""));
    trust
}

struct Orphan(MemoryFetch, AtomicUsize);
impl Fetch for Orphan {
    fn get(&self, req: Request) -> IoFuture<'_, Result<Response, DistributionError>> {
        if req.path == "latest.json" && self.1.fetch_add(1, Ordering::Relaxed) == 0 {
            return Box::pin(async {
                Ok(Response {
                    status: 304,
                    bytes: vec![],
                    etag: None,
                })
            });
        }
        self.0.get(req)
    }
    fn sleep(&self, _: Duration) -> IoFuture<'_, ()> {
        Box::pin(async {})
    }
}

#[test]
fn orphan_304_refetches_once() {
    block_on(async {
        let http = MemoryFetch::default();
        let trust = serve(&http, 1, 1);
        let backend = Backend::new(
            Orphan(http.clone(), AtomicUsize::new(0)),
            MemoryStore::default(),
        );
        let r = pin(&backend, &trust, 1).await.unwrap();
        assert_eq!(http.requests.lock().unwrap()[0].etag, None);
        assert_eq!(r.entries("").await.unwrap().len(), 2);
        http.responses.lock().unwrap().insert(
            "latest.json".into(),
            Response {
                status: 304,
                bytes: vec![],
                etag: Some("\"1\"".into()),
            },
        );
        pin(&backend, &trust, 2).await.unwrap();
        http.requests.lock().unwrap().clear();
        // The cached pointer has expired, and the origin still answers 304 without a validator.
        assert_rejected(
            pin(&backend, &trust, 5).await,
            "unconditional request returned 304",
        );
        let validators = http
            .requests
            .lock()
            .unwrap()
            .iter()
            .map(|r| r.etag.clone())
            .collect::<Vec<_>>();
        assert_eq!(validators, [Some("\"1\"".into()), None]);
        http.responses.lock().unwrap().clear();
        assert_rejected(pin(&backend, &trust, 2).await, "latest.json: HTTP 404");
    });
}

#[test]
fn pinned_release_survives_publish() {
    block_on(async {
        let http = MemoryFetch::default();
        let trust = serve(&http, 2, 1);
        let backend = Backend::new(http.clone(), MemoryStore::default());
        let original = pin(&backend, &trust, 1).await.unwrap();
        assert_eq!(http.requests.lock().unwrap().len(), 2);
        serve(&http, 3, 2);
        assert_eq!(
            original.lookup("UI/Login").await.unwrap().unwrap().id,
            identify(&[1])
        );
        assert_eq!(original.entries("ui/").await.unwrap().len(), 1);
        assert!(original.lookup("ui/missing").await.unwrap().is_none());
        assert_eq!(http.requests.lock().unwrap().len(), 3);
        let new = pin(&backend, &trust, 1).await.unwrap();
        assert_eq!(
            new.lookup("ui/login").await.unwrap().unwrap().id,
            identify(&[2])
        );
        for seq in [3, 2] {
            serve(&http, seq, 1);
            assert_rejected(
                pin(&backend, &trust, 1).await,
                "replayed or conflicting publication sequence",
            );
        }
        serve(&http, 4, 1);
        let restored = pin(&backend, &trust, 1).await.unwrap();
        assert_rejected(
            pin(&backend, &trust, 5).await,
            "pointer expired or not yet valid",
        );
        http.responses.lock().unwrap().clear();
        assert_rejected(restored.lookup("maps/a").await, "HTTP 404");
        assert_eq!(
            restored.lookup("ui/login").await.unwrap().unwrap().id,
            identify(&[1])
        );
    });
}
