//! Signed Remote fixtures with deliberately suspended object requests.
#![cfg(feature = "publisher")]
use futures_lite::future::{block_on, poll_once, yield_now, zip};
use lifthrasir_distribution::*;
use std::time::Duration;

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

fn serve(http: &MemoryFetch, seq: u64, codec: Codec) -> (Trust, Entry, Entry) {
    let key = SigningKey::from_bytes(&[13; 32]);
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
                etag: None,
            },
        );
    };
    let (login, data) = encode_object(b"login", codec).unwrap();
    put(login.object_path(), data);
    let (map, data) = encode_object(b"world", codec).unwrap();
    put(map.object_path(), data);
    let mut rows = vec![("ui/login".into(), login), ("maps/a".into(), map)];
    if seq == 1 {
        rows.push(("maps/alias".into(), map));
    }
    let mut ranges = vec![];
    for index in partition(rows).unwrap() {
        put(index.range.index_path(), index.bytes);
        ranges.push(index.range);
    }
    let manifest = Manifest {
        schema: 1,
        channel: trust.channel.clone(),
        reader: 1,
        content_version: seq,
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
    (trust, login, map)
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
        let (trust, _, map) = serve(&http, 1, Codec::Zstd);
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
        serve(&http, 2, Codec::Stored);
        let new = prepare(&b, &trust).await.unwrap();
        assert!(new.read("maps/alias").await.is_err());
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
        let (trust, login, map) = serve(&http, 1, Codec::Stored);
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
