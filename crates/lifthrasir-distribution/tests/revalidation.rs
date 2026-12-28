//! Real signed fixtures over a replaceable test origin.
#![cfg(feature = "publisher")]
use futures_lite::future::block_on;
use lifthrasir_distribution::*;
use std::{
    sync::atomic::{AtomicUsize, Ordering},
    time::Duration,
};

fn serve(http: &MemoryFetch, seq: u64, version: u8) -> Trust {
    let key = SigningKey::from_bytes(&[8; 32]);
    let trust = Trust {
        channel: "stable".into(),
        key: key.verifying_key(),
    };
    let mut files = http.responses.lock().unwrap();
    let mut put = |name: String, bytes| {
        files.insert(
            name,
            Response {
                status: 200,
                bytes,
                etag: Some(format!("\"{seq}\"")),
            },
        );
    };
    let (entry, data) = encode_object(&[version], Codec::Stored).unwrap();
    put(entry.object_path(), data);
    let mut ranges = vec![];
    for index in partition(vec![("ui/login".into(), entry), ("maps/a".into(), entry)]).unwrap() {
        put(index.range.index_path(), index.bytes);
        ranges.push(index.range);
    }
    let manifest = Manifest {
        schema: 1,
        channel: trust.channel.clone(),
        reader: 1,
        content_version: version.into(),
        bootstrap: vec!["ui/login".into()],
        ranges,
    };
    let signed = sign_release(
        &Publication {
            manifest,
            sequence: seq,
            issued: 1,
            expires: 5,
        },
        &key,
    )
    .unwrap();
    put(
        verify_pointer(&signed.pointer, &trust, 1)
            .unwrap()
            .manifest_path(),
        signed.manifest,
    );
    put("latest.json".into(), signed.pointer);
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
        assert!(pin(&backend, &trust, 5).await.is_err());
        let validators = http
            .requests
            .lock()
            .unwrap()
            .iter()
            .map(|r| r.etag.clone())
            .collect::<Vec<_>>();
        assert_eq!(validators, [Some("\"1\"".into()), None]);
        http.responses.lock().unwrap().clear();
        assert!(pin(&backend, &trust, 2).await.is_err());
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
            assert!(pin(&backend, &trust, 1).await.is_err());
        }
        serve(&http, 4, 1);
        let restored = pin(&backend, &trust, 1).await.unwrap();
        assert!(pin(&backend, &trust, 5).await.is_err());
        http.responses.lock().unwrap().clear();
        assert!(restored.lookup("maps/a").await.is_err());
        assert_eq!(
            restored.lookup("ui/login").await.unwrap().unwrap().id,
            identify(&[1])
        );
    });
}
