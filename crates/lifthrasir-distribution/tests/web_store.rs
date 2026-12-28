//! Browser-only test entry point. Run with web_store.mjs in a fresh context.
fn main() {}

#[cfg(target_arch = "wasm32")]
mod browser {
    use lifthrasir_distribution::*;
    use wasm_bindgen::prelude::*;

    thread_local! {static HELD:std::cell::RefCell<Option<Backend>>=const{std::cell::RefCell::new(None)};}

    /// Run one phase in the selected tab. Reload between the last two phases.
    #[wasm_bindgen]
    pub async fn quota_does_not_fake_readiness(phase: String) -> Result<(), JsValue> {
        run(&phase)
            .await
            .map_err(|e| JsValue::from_str(&e.to_string()))
    }

    async fn run(phase: &str) -> Result<(), DistributionError> {
        let scope = identify(b"fixture");
        let backend = web_backend(WebOptions {
            root: "https://example.invalid/".into(),
            scope,
            budget: 8,
            memory: 4,
        })
        .await?;
        let pin = identify(b"keep");
        let old = identify(b"old!");
        let new = identify(b"new!");
        let head = Head {
            sequence: u64::MAX,
            payload_hash: scope.0,
            pointer: vec![0],
            etag: None,
        };
        let put = |bytes: &[u8]| backend.apply(StoreOp::Promote(identify(bytes), bytes.into()));
        let read = |id| backend.apply(StoreOp::Read(id, 4));
        match phase {
            "pin" => {
                backend.apply(StoreOp::Accept(scope, head)).await?;
                put(b"keep").await?;
                backend.apply(StoreOp::Pin(pin)).await?;
                put(b"old!").await?;
                HELD.with(|cell| cell.replace(Some(backend)));
            }
            "contend" => {
                assert_eq!(
                    backend.apply(StoreOp::Evict(pin)).await?,
                    StoreReply::Pinned
                );
                assert!(
                    backend
                        .apply(StoreOp::Accept(
                            scope,
                            Head {
                                sequence: u64::MAX - 1,
                                ..head
                            }
                        ))
                        .await
                        .is_err()
                );
                put(b"new!").await?;
                assert_eq!(read(old).await?, StoreReply::Blob(None));
                assert_eq!(read(pin).await?, StoreReply::Blob(Some(b"keep".into())));
                backend.apply(StoreOp::Pin(new)).await?;
                put(b"temp").await?;
                assert_eq!(
                    read(identify(b"temp")).await?,
                    StoreReply::Blob(Some(b"temp".into()))
                );
                assert!(put(b"too big").await.is_err());
                assert!(
                    backend
                        .apply(StoreOp::Promote(pin, b"fake".into()))
                        .await
                        .is_err()
                );
            }
            "reload" => {
                assert_eq!(read(identify(b"temp")).await?, StoreReply::Blob(None));
                assert_eq!(read(new).await?, StoreReply::Blob(Some(b"new!".into())));
                assert_eq!(backend.apply(StoreOp::Evict(pin)).await?, StoreReply::Done);
                assert_eq!(read(pin).await?, StoreReply::Blob(None));
                assert_eq!(
                    backend.apply(StoreOp::Head(scope)).await?,
                    StoreReply::Head(Some(head))
                );
            }
            _ => panic!("unexpected phase"),
        }
        Ok(())
    }
}
