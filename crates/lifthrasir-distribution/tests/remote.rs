//! Signed Remote fixtures with deliberately suspended object requests.
#![cfg(not(target_arch = "wasm32"))]
use futures_lite::future::{block_on, poll_once, yield_now, zip};
use lifthrasir_distribution::*;
use std::time::Duration;

const LOGIN: (&str, &[u8]) = ("ui/login", b"login");
const MAP: (&str, &[u8]) = ("maps/a", b"world");
const ALIAS: (&str, &[u8]) = ("maps/alias", b"world");

struct Slow(MemoryFetch);
impl Fetch for Slow {
    fn get(&self, req: Request) -> IoFuture<'_, Result<Response, DistributionError>> {
        Box::pin(async move {
            let object = req.path.starts_with("objects/");
            let response = self.0.get(req).await?;
            if object {
                yield_now().await;
            }
            Ok(response)
        })
    }
    fn sleep(&self, _: Duration) -> IoFuture<'_, ()> {
        Box::pin(async {})
    }
}

/// Publish the rows and return the login and map object descriptors.
fn serve(
    http: &MemoryFetch,
    sequence: u64,
    rows: &[(&str, &[u8])],
    codec: Codec,
) -> (Trust, Entry, Entry) {
    let trust = http.publish(&Fixture {
        sequence,
        codec,
        ..Fixture::new(rows)
    });
    let entry = |raw| encode_object(raw, codec).unwrap().0;
    (trust, entry(LOGIN.1), entry(MAP.1))
}
async fn prepare(b: &Backend, t: &Trust) -> Result<Session, DistributionError> {
    prepare_remote(b.clone(), pin(b, t, 1).await?).await
}
fn count(http: &MemoryFetch, prefix: &str) -> usize {
    http.requests
        .lock()
        .unwrap()
        .iter()
        .filter(|r| r.path.starts_with(prefix))
        .count()
}

#[test]
fn two_aliases_one_download() {
    block_on(async {
        let http = MemoryFetch::default();
        let (trust, _, map) = serve(&http, 1, &[LOGIN, MAP, ALIAS], Codec::Zstd);
        let b = Backend::new(Slow(http.clone()), MemoryStore::default());
        let s = prepare(&b, &trust).await.unwrap();
        let (a, alias) = zip(s.read("maps/a"), s.read("MAPS/Alias")).await;
        assert_eq!(a.unwrap(), b"world");
        assert_eq!(alias.unwrap(), b"world");
        assert_eq!(count(&http, &map.object_path()), 1);
        b.apply(StoreOp::Invalidate(map.id)).await.unwrap();
        let mut first = Box::pin(s.read("maps/a"));
        let mut waiter = Box::pin(s.read("maps/alias"));
        assert!(poll_once(&mut first).await.is_none());
        assert!(poll_once(&mut waiter).await.is_none());
        drop(first);
        assert_eq!(waiter.await.unwrap(), b"world");
        assert_eq!(count(&http, &map.object_path()), 3);
        serve(&http, 2, &[LOGIN, MAP], Codec::Stored);
        let new = prepare(&b, &trust).await.unwrap();
        assert!(matches!(
            new.read("maps/alias").await,
            Err(DistributionError::NotFound(path)) if path == "maps/alias"
        ));
        assert_eq!(new.list("maps/").await.unwrap(), ["maps/a"]);
        assert_eq!(new.read("maps/a").await.unwrap(), b"world");
        assert_eq!(count(&http, "objects/"), 4);
    });
}

struct Damaged(MemoryStore, ContentId);
impl Store for Damaged {
    fn apply(&self, op: StoreOp) -> IoFuture<'_, Result<StoreReply, DistributionError>> {
        if matches!(op,StoreOp::Read(id,_) if id==self.1) {
            return Box::pin(async { Ok(StoreReply::Blob(Some(b"wrong".to_vec()))) });
        }
        self.0.apply(op)
    }
}
#[test]
fn cold_bootstrap_only() {
    block_on(async {
        let http = MemoryFetch::default();
        let (trust, login, map) = serve(&http, 1, &[LOGIN, MAP, ALIAS], Codec::Stored);
        let b = Backend::new(http.clone(), Damaged(MemoryStore::default(), login.id));
        let s = prepare(&b, &trust).await.unwrap();
        assert_eq!(count(&http, ""), 4);
        assert_eq!(count(&http, "indexes/"), 1);
        assert_eq!(s.read("ui/login").await.unwrap(), b"login");
        assert_eq!(count(&http, "objects/"), 1);
        http.responses.lock().unwrap().remove(&map.object_path());
        assert!(
            s.read("maps/a")
                .await
                .unwrap_err()
                .to_string()
                .contains("maps/a")
        );
        assert_eq!(count(&http, "indexes/"), 2);
        http.responses
            .lock()
            .unwrap()
            .get_mut(&login.object_path())
            .unwrap()
            .bytes[0] ^= 1;
        assert!(
            prepare(&b, &trust)
                .await
                .err()
                .unwrap()
                .to_string()
                .contains("ui/login")
        );
        assert_eq!(count(&http, &login.object_path()), 3);
    });
}
