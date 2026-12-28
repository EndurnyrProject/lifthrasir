#![cfg(all(feature = "native", feature = "publisher", not(target_arch = "wasm32")))]
mod common;
use common::publish;
use futures_lite::future::block_on;
use lifthrasir_distribution::*;
use std::fs;

struct Interrupt(&'static str);
impl ProgressSink for Interrupt {
    fn report(&self, path: &str, _: u64, _: u64) -> Result<(), DistributionError> {
        if path == self.0 {
            return Err(DistributionError::Cancelled);
        }
        Ok(())
    }
}

#[test]
fn crash_at_activation_boundaries() {
    block_on(async {
        for step in ["releases/inventory", "active.json", "committed"] {
            let tmp = tempfile::tempdir().unwrap();
            let http = MemoryFetch::default();
            let b =
                Backend::new(http.clone(), MemoryStore::default()).with_install_root(tmp.path());
            let trust = publish(&http, 1, &[("old", b"one")], Codec::Stored);
            let run = || prepare_hybrid(b.clone(), &trust, &[], &());
            drop(run().await.unwrap());
            let active = tmp.path().join("active.json");
            let old = fs::read(&active).unwrap();
            let lock = fs::File::open(tmp.path().join("writer.lock")).unwrap();
            lock.try_lock().unwrap();
            let before = http.requests.lock().unwrap().len();
            assert!(run().await.is_err());
            assert_eq!(http.requests.lock().unwrap().len(), before);
            drop(lock);
            publish(&http, 2, &[("new", b"two")], Codec::Stored);
            assert!(matches!(
                prepare_hybrid(b.clone(), &trust, &[], &Interrupt(step)).await,
                Err(DistributionError::Cancelled)
            ));
            assert_eq!(fs::read(&active).unwrap() == old, step != "committed");
            http.responses.lock().unwrap().clear();
            assert!(run().await.is_err());
            publish(&http, 1, &[("old", b"one")], Codec::Stored);
            assert!(run().await.is_err());
            publish(&http, 2, &[("new", b"two")], Codec::Stored);
            assert_eq!(run().await.unwrap().read("new").await.unwrap(), b"two");
        }
    })
}

#[test]
fn hybrid_has_no_network_after_commit() {
    block_on(async {
        let tmp = tempfile::tempdir().unwrap();
        let http = MemoryFetch::default();
        let b = Backend::new(http.clone(), MemoryStore::default()).with_install_root(tmp.path());
        let trust = publish(&http, 1, &[("maps/a", b"a")], Codec::Stored);
        let run = || prepare_hybrid(b.clone(), &trust, &[], &());
        let old = run().await.unwrap();
        publish(&http, 2, &[("maps/b", b"b")], Codec::Stored);
        drop(run().await.unwrap());
        publish(&http, 3, &[("maps/c", b"c")], Codec::Stored);
        let current = run().await.unwrap();
        http.responses.lock().unwrap().clear();
        http.requests.lock().unwrap().clear();
        assert_eq!(old.read("maps/a").await.unwrap(), b"a");
        assert_eq!(current.list("maps/").await.unwrap(), ["maps/c"]);
        assert!(matches!(
            current.read("maps/a").await,
            Err(DistributionError::NotFound(_))
        ));
        assert_eq!(current.read("maps/c").await.unwrap(), b"c");
        let object = |bytes: &[u8]| {
            tmp.path()
                .join("objects")
                .join(blake3::hash(bytes).to_hex().as_str())
        };
        fs::write(object(b"c"), b"x").unwrap();
        let err = current.read("maps/c").await.unwrap_err().to_string();
        assert!(err.contains("maps/c") && err.contains("repair"), "{err}");
        assert!(http.requests.lock().unwrap().is_empty());
        drop((old, current));
        publish(&http, 3, &[("maps/c", b"c")], Codec::Stored);
        assert_eq!(run().await.unwrap().read("maps/c").await.unwrap(), b"c");
        assert!(!object(b"a").exists());
        assert!(object(b"b").exists());
    })
}
