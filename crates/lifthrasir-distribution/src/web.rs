//! Browser I/O. JS handles stay on the browser thread, never inside a Bevy resource.
use crate::{
    Backend, ContentId, DistributionError as Error, Fetch, IoFuture, Request, Response, Store,
    StoreOp, StoreReply, identify,
};
use js_sys::{Array, Uint8Array};
use std::time::Duration;
use wasm_bindgen::prelude::*;

#[wasm_bindgen(module = "/src/web.js")]
extern "C" {
    #[wasm_bindgen(catch)]
    fn base(root: &str) -> Result<String, JsValue>;
    #[wasm_bindgen(catch)]
    async fn download(
        url: String,
        pointer: bool,
        limit: f64,
        tag: Option<String>,
    ) -> Result<Array, JsValue>;
    async fn delay(ms: u32);
    #[wasm_bindgen(catch)]
    async fn open(name: String, budget: u32, memory: u32) -> Result<u32, JsValue>;
    fn close(handle: u32);
    #[wasm_bindgen(catch)]
    async fn apply(handle: u32, op: &str, key: String, value: JsValue) -> Result<JsValue, JsValue>;
}

/// Use a build-provisioned HTTPS URL and Trust::scope(). Both capacities are bytes.
pub struct WebOptions {
    pub root: String,
    pub scope: ContentId,
    pub budget: u32,
    pub memory: u32,
}
struct Browser(String);
struct Cache(u32);
impl Drop for Cache {
    fn drop(&mut self) {
        close(self.0)
    }
}

/// Opening durable sequence history is mandatory even if objects fit in memory.
pub async fn web_backend(options: WebOptions) -> Result<Backend, Error> {
    let root =
        base(&options.root).map_err(|_| Error::InvalidData("expected HTTPS distribution root"))?;
    let handle = open(
        format!("lifthrasir-{}", hex(options.scope)),
        options.budget,
        options.memory,
    )
    .await
    .map_err(storage)?;
    Ok(Backend::new(Browser(root), Cache(handle)))
}

impl Fetch for Browser {
    fn root(&self) -> &str {
        &self.0
    }
    fn get(&self, req: Request) -> IoFuture<'_, Result<Response, Error>> {
        Box::pin(async move {
            let result = download(
                format!("{}{}", self.0, req.path),
                req.path == "latest.json",
                req.limit as f64,
                req.etag,
            )
            .await
            .map_err(|e| {
                let msg = format!("{}: {e:?}", req.path);
                if e.is_string() {
                    Error::Delivery(msg)
                } else {
                    Error::Transient(msg)
                }
            })?;
            Ok(Response {
                status: result.get(0).as_f64().unwrap() as u16,
                etag: result.get(1).as_string(),
                bytes: result.get(2).unchecked_into::<Uint8Array>().to_vec(),
            })
        })
    }
    fn sleep(&self, d: Duration) -> IoFuture<'_, ()> {
        Box::pin(delay(d.as_millis() as u32))
    }
}

fn storage(e: impl std::fmt::Debug) -> Error {
    Error::Storage(format!("{e:?}"))
}
fn hex(id: ContentId) -> String {
    blake3::Hash::from(id.0).to_hex().to_string()
}

impl Store for Cache {
    fn apply(&self, op: StoreOp) -> IoFuture<'_, Result<StoreReply, Error>> {
        Box::pin(async move {
            use StoreOp::*;
            let call = |op, id, v| apply(self.0, op, hex(id), v);
            let none = JsValue::UNDEFINED;
            let result = match op {
                Head(id) => {
                    let text = call("head", id, none).await.map_err(storage)?.as_string();
                    return Ok(StoreReply::Head(
                        text.as_deref()
                            .map(serde_json::from_str)
                            .transpose()
                            .map_err(storage)?,
                    ));
                }
                Accept(id, head) => {
                    // Keep u64 fields in Rust. Retry if another tab changed the row after comparison.
                    loop {
                        let old = call("head", id, JsValue::UNDEFINED)
                            .await
                            .map_err(storage)?;
                        let prior = old
                            .as_string()
                            .as_deref()
                            .map(serde_json::from_str)
                            .transpose()
                            .map_err(storage)?;
                        head.check(prior.as_ref())?;
                        let pair = Array::of2(
                            &old,
                            &serde_json::to_string(&head).map_err(storage)?.into(),
                        );
                        if call("accept", id, pair.into())
                            .await
                            .map_err(storage)?
                            .is_truthy()
                        {
                            return Ok(StoreReply::Done);
                        }
                    }
                }
                Read(id, limit) => {
                    let data = call("read", id, (limit as f64).into())
                        .await
                        .map_err(storage)?;
                    if !data.is_undefined() {
                        let bytes = data.unchecked_into::<Uint8Array>().to_vec();
                        if identify(&bytes) == id {
                            return Ok(StoreReply::Blob(Some(bytes)));
                        }
                        call("invalidate", id, none).await.map_err(storage)?;
                    }
                    return Ok(StoreReply::Blob(None));
                }
                Promote(id, bytes) => {
                    if identify(&bytes) != id {
                        return Err(Error::InvalidData("cache identity mismatch"));
                    }
                    call("put", id, Uint8Array::from(bytes.as_slice()).into()).await
                }
                Invalidate(id) => call("invalidate", id, none).await,
                Pin(id) => call("pin", id, none).await,
                Unpin(id) => call("unpin", id, none).await,
                Evict(id) => call("evict", id, none).await,
            }
            .map_err(storage)?;
            Ok(if result.as_bool() == Some(false) {
                StoreReply::Pinned
            } else {
                StoreReply::Done
            })
        })
    }
}
