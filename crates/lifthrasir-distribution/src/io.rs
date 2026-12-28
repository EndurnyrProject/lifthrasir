//! Host adapters return boxed futures. Dropping the future cancels the caller's work.
use crate::{DistributionError as Error, MemoryStore, Store, StoreOp, StoreReply};
use std::{
    collections::HashMap,
    pin::Pin,
    sync::{Arc, Mutex},
    time::Duration,
};

/// Native tasks may migrate between threads. Browser futures can hold JS handles.
#[cfg(not(target_arch = "wasm32"))]
pub type IoFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;
#[cfg(target_arch = "wasm32")]
pub type IoFuture<'a, T> = Pin<Box<dyn Future<Output = T> + 'a>>;

#[derive(Clone, Debug)]
pub struct Request {
    pub path: String,
    pub limit: u64,
    pub etag: Option<String>,
}
impl Request {
    /// Fetch at most `limit` bytes relative to the configured publication root.
    pub fn new(path: impl Into<String>, limit: u64) -> Self {
        Self {
            path: path.into(),
            limit,
            etag: None,
        }
    }

    /// Only generated ASCII paths can be appended to the host's trusted base URL.
    fn validate(&self) -> Result<(), Error> {
        if self.path.split('/').any(|p| {
            matches!(p, "" | "." | "..")
                || !p
                    .bytes()
                    .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'.' | b'-' | b'_'))
        }) {
            return Err(Error::InvalidPath(self.path.clone()));
        }
        Ok(())
    }
}
#[derive(Clone, Debug)]
pub struct Response {
    pub status: u16,
    pub bytes: Vec<u8>,
    pub etag: Option<String>,
}

/// One attempt. Stream within the ceiling, reject transformations and never follow redirects.
pub trait Fetch: Send + Sync {
    /// Network adapters must supply the full configured publication root.
    fn root(&self) -> &str {
        "memory:"
    }
    fn get(&self, request: Request) -> IoFuture<'_, Result<Response, Error>>;
    fn sleep(&self, delay: Duration) -> IoFuture<'_, ()>;
}

/// Clones share both storage and the in-flight transfer limit.
#[derive(Clone)]
pub struct Backend {
    pub(crate) fetch: Arc<dyn Fetch>,
    store: Arc<dyn Store>,
    slots: Arc<async_lock::Semaphore>,
}
impl Backend {
    /// Limit transfers across all readers of the same session.
    pub fn new(fetch: impl Fetch + 'static, store: impl Store + 'static) -> Self {
        Self {
            fetch: Arc::new(fetch),
            store: Arc::new(store),
            slots: Arc::new(async_lock::Semaphore::new(4)),
        }
    }

    /// Retry temporary failures twice. Only pointer revalidation may interpret 304.
    pub async fn get(&self, request: Request) -> Result<Response, Error> {
        request.validate()?;
        let mut delays = [100, 200].into_iter();
        loop {
            let response = {
                let _permit = self.slots.acquire().await;
                self.fetch.get(request.clone()).await
            };
            let reason = match response {
                Ok(r) if r.bytes.len() as u64 > request.limit => {
                    return Err(Error::Delivery(format!(
                        "{} exceeds byte limit",
                        request.path
                    )));
                }
                Ok(r) if r.status == 200 || (r.status == 304 && request.path == "latest.json") => {
                    return Ok(r);
                }
                Ok(r) if matches!(r.status, 408 | 429 | 500 | 502 | 503 | 504) => {
                    format!("HTTP {}", r.status)
                }
                Ok(r) => {
                    return Err(Error::Delivery(format!(
                        "{}: HTTP {}",
                        request.path, r.status
                    )));
                }
                Err(Error::Transient(reason)) => reason,
                Err(e) => return Err(e),
            };
            let Some(ms) = delays.next() else {
                return Err(Error::Transient(format!("{}: {reason}", request.path)));
            };
            self.fetch.sleep(Duration::from_millis(ms)).await;
        }
    }
    /// Execute a single atomic operation, independent of the transfer permits.
    pub async fn apply(&self, op: StoreOp) -> Result<StoreReply, Error> {
        self.store.apply(op).await
    }
}

/// In-memory HTTP fixture. Replace responses between calls to simulate publication.
#[derive(Default, Clone)]
pub struct MemoryFetch {
    pub responses: Arc<Mutex<HashMap<String, Response>>>,
    pub requests: Arc<Mutex<Vec<Request>>>,
}
impl Fetch for MemoryFetch {
    fn get(&self, request: Request) -> IoFuture<'_, Result<Response, Error>> {
        Box::pin(async move {
            let r = self.responses.lock().unwrap().get(&request.path).cloned();
            self.requests.lock().unwrap().push(request);
            Ok(r.unwrap_or(Response {
                status: 404,
                bytes: vec![],
                etag: None,
            }))
        })
    }
    fn sleep(&self, _: Duration) -> IoFuture<'_, ()> {
        Box::pin(async {})
    }
}
/// Empty test origin and a private in-memory store.
pub fn memory_backend() -> Backend {
    Backend::new(MemoryFetch::default(), MemoryStore::default())
}
