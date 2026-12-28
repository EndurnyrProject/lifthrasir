#![cfg(all(feature = "publisher", feature = "native", not(target_arch = "wasm32")))]
mod common;
use common::publish;
use futures_lite::future::block_on;
use lifthrasir_distribution::*;
use std::{
    sync::{Arc, Mutex},
    time::Duration,
};

#[test]
fn sync_new_city_and_rename() {
    block_on(async {
        let tmp = tempfile::tempdir().unwrap();
        let http = MemoryFetch::default();
        let backend =
            Backend::new(http.clone(), MemoryStore::default()).with_install_root(tmp.path());
        let trust = publish(
            &http,
            1,
            &[("old", b"map"), ("alias", b"map")],
            Codec::Stored,
        );
        let first = pin(&backend, &trust, 1).await.unwrap();
        assert_eq!(
            stage_hybrid(&backend, &first, &[], &())
                .await
                .unwrap()
                .transfer_bytes,
            3
        );
        publish(
            &http,
            2,
            &[("renamed", b"map"), ("city", b"new")],
            Codec::Zstd,
        );
        let second = pin(&backend, &trust, 1).await.unwrap();
        assert!(second.lookup("old").await.unwrap().is_none());
        let city = second.lookup("city").await.unwrap().unwrap();
        http.requests.lock().unwrap().clear();
        assert_eq!(
            stage_hybrid(&backend, &second, &[], &())
                .await
                .unwrap()
                .transfer_bytes,
            city.transfer_size
        );
        assert_eq!(
            stage_hybrid(&backend, &second, &[], &())
                .await
                .unwrap()
                .transfer_bytes,
            0
        );
        let objects: Vec<_> = http
            .requests
            .lock()
            .unwrap()
            .iter()
            .filter(|r| r.path.starts_with("objects/"))
            .map(|r| r.path.clone())
            .collect();
        assert_eq!(objects, [city.object_path()]);
        let blocked = tmp.path().join("file");
        std::fs::write(&blocked, b"not a directory").unwrap();
        let error = stage_hybrid(
            &backend.clone().with_install_root(blocked),
            &second,
            &[],
            &(),
        )
        .await
        .unwrap_err();
        assert!(error.to_string().contains("file"));
    })
}

#[test]
fn retry_reuses_only_complete_promotions() {
    struct StopAfterOne;
    impl ProgressSink for StopAfterOne {
        fn report(&self, _: &str, done: u64, _: u64) -> Result<(), DistributionError> {
            if done > 0 {
                Err(DistributionError::Cancelled)
            } else {
                Ok(())
            }
        }
    }
    block_on(async {
        let tmp = tempfile::tempdir().unwrap();
        let http = MemoryFetch::default();
        let trust = publish(&http, 1, &[("a", b"one"), ("b", b"two")], Codec::Stored);
        let b = Backend::new(http, MemoryStore::default()).with_install_root(tmp.path());
        let target = pin(&b, &trust, 1).await.unwrap();
        assert!(matches!(
            stage_hybrid(&b, &target, &[], &StopAfterOne).await,
            Err(DistributionError::Cancelled)
        ));
        let promoted = std::fs::read_dir(tmp.path().join("objects"))
            .unwrap()
            .next()
            .unwrap()
            .unwrap()
            .path();
        assert_eq!(
            stage_hybrid(&b, &target, &[], &())
                .await
                .unwrap()
                .transfer_bytes,
            3
        );
        std::fs::write(&promoted, b"x").unwrap();
        assert_eq!(
            stage_hybrid(&b, &target, &[], &())
                .await
                .unwrap()
                .transfer_bytes,
            3
        );
        assert_eq!(std::fs::metadata(promoted).unwrap().len(), 3);
    });
}

/// First range succeeds, the next lies about the offset, then the server ignores Range.
struct Interrupted {
    origin: MemoryFetch,
    offsets: Arc<Mutex<Vec<u64>>>,
}
impl Fetch for Interrupted {
    fn get(&self, req: Request) -> IoFuture<'_, Result<Response, DistributionError>> {
        self.origin.get(req)
    }
    fn sleep(&self, _: Duration) -> IoFuture<'_, ()> {
        Box::pin(async {})
    }
    fn range(
        &self,
        req: Request,
        start: u64,
        end: u64,
    ) -> IoFuture<'_, Result<(Response, Option<String>), DistributionError>> {
        Box::pin(async move {
            let mut r = self.origin.get(req).await?;
            let mut offsets = self.offsets.lock().unwrap();
            offsets.push(start);
            let size = r.bytes.len();
            if offsets.len() > 2 {
                return Ok((r, None));
            }
            r.status = 206;
            r.bytes = r.bytes[start as usize..=end as usize].to_vec();
            let reported = if offsets.len() == 2 { start + 1 } else { start };
            Ok((r, Some(format!("bytes {reported}-{end}/{size}"))))
        })
    }
}
struct Cancel;
impl ProgressSink for Cancel {
    fn report(&self, _: &str, _: u64, _: u64) -> Result<(), DistributionError> {
        Err(DistributionError::Cancelled)
    }
}
#[test]
fn range_restart_is_safe() {
    block_on(async {
        let tmp = tempfile::tempdir().unwrap();
        let origin = MemoryFetch::default();
        let data = vec![42; 5 << 20];
        let trust = publish(&origin, 1, &[("maps/huge", &data)], Codec::Stored);
        let offsets = Arc::new(Mutex::new(Vec::new()));
        let b = Backend::new(
            Interrupted {
                origin,
                offsets: offsets.clone(),
            },
            MemoryStore::default(),
        )
        .with_install_root(tmp.path());
        let target = pin(&b, &trust, 1).await.unwrap();
        assert!(matches!(
            stage_hybrid(&b, &target, &[], &Cancel).await,
            Err(DistributionError::Cancelled)
        ));
        let error = stage_hybrid(&b, &target, &[], &()).await.unwrap_err();
        assert!(error.to_string().contains("maps/huge"));
        assert_eq!(
            stage_hybrid(&b, &target, &[], &())
                .await
                .unwrap()
                .transfer_bytes,
            data.len() as u64
        );
        let calls = offsets.lock().unwrap();
        assert_eq!(calls.len(), 3);
        assert!(calls[1] > 0);
        assert_eq!(calls[1], calls[2]);
    })
}
