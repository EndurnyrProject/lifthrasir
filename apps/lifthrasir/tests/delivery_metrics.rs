//! Generated native delivery trace. Timings are observations, never pass thresholds.
#[path = "../../../crates/lifthrasir-distribution/tests/common/mod.rs"]
mod common;
use lifthrasir_distribution::*;

#[derive(Default)]
struct Cost {
    objects: usize,
    payload: usize,
    installed: usize,
}

/// Count successful origin bodies for each fresh session, keeping storage between launches.
fn measure(hybrid: bool) -> Vec<Cost> {
    let tmp = tempfile::tempdir().unwrap();
    let http = MemoryFetch::default();
    let backend = Backend::new(http.clone(), MemoryStore::default()).with_install_root(tmp.path());
    let login = vec![1; 16 << 10];
    let map = vec![2; 64 << 10];
    let shared = vec![3; 128 << 10];
    let model = vec![4; 32 << 10];
    let new_city = vec![5; 64 << 10];
    let mut runs = Vec::new();
    for (phase, seq) in [("cold", 1), ("warm", 1), ("patch", 2), ("city", 3)] {
        let tile = vec![if seq == 1 { 6 } else { 7 }; 4096];
        let mut rows: Vec<(&str, &[u8])> = vec![
            ("ui/login", &login),
            ("maps/a", &map),
            ("tiles/a", &tile),
            ("ground/shared", &shared),
            ("models/tree", &model),
            ("ground/alias", &shared),
        ];
        if seq == 3 {
            rows.push(("maps/b", &new_city));
        }
        let trust = common::publish(&http, seq, &rows, Codec::Stored);
        http.requests.lock().unwrap().clear();
        let start = std::time::Instant::now();
        let session = bevy::tasks::block_on(async {
            if hybrid {
                prepare_hybrid(backend.clone(), &trust, &[], &())
                    .await
                    .unwrap()
            } else {
                let pinned = pin(&backend, &trust, 1).await.unwrap();
                prepare_remote(backend.clone(), pinned).await.unwrap()
            }
        });
        let ready = start.elapsed();
        for (path, expected) in &rows {
            assert_eq!(
                bevy::tasks::block_on(session.read(path))
                    .unwrap()
                    .as_slice(),
                *expected,
                "{path}"
            );
        }
        let elapsed = start.elapsed();
        let requests = http.requests.lock().unwrap();
        let files = http.responses.lock().unwrap();
        let mut cost = Cost::default();
        let mut bytes = 0;
        for req in requests.iter() {
            let len = files[&req.path].bytes.len();
            bytes += len;
            if req.path.starts_with("objects/") {
                cost.objects += 1;
                cost.payload += len;
            }
        }
        if hybrid {
            cost.installed = std::fs::read_dir(tmp.path().join("objects"))
                .unwrap()
                .count();
        }
        let mode = if hybrid { "Hybrid" } else { "Remote" };
        println!(
            "{mode} {phase}: requests={} bytes={bytes} objects={} payload={} ready_us={} all_us={} installed={}",
            requests.len(),
            cost.objects,
            cost.payload,
            ready.as_micros(),
            elapsed.as_micros(),
            cost.installed
        );
        runs.push(cost);
    }
    runs
}

#[test]
fn delivery_cost_matrix() {
    for hybrid in [false, true] {
        let runs = measure(hybrid);
        assert_eq!(runs.len(), 4);
        let [cold, warm, patch, city] = runs.as_slice() else {
            unreachable!()
        };
        assert_eq!(cold.objects, 5);
        assert_eq!((warm.objects, warm.payload), (0, 0));
        assert_eq!((patch.objects, patch.payload), (1, 4096));
        assert_eq!((city.objects, city.payload), (1, 65536));
        if hybrid {
            assert_eq!(
                (
                    cold.installed,
                    warm.installed,
                    patch.installed,
                    city.installed
                ),
                (5, 5, 6, 6)
            );
        }
    }
}
