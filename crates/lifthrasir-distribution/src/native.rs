//! Native delivery: bounded HTTP and a publisher-scoped Remote cache.
#[cfg(test)]
use crate::MemoryStore;
use crate::{
    Backend, ContentId, DistributionError as Error, Fetch, Head, IoFuture, Request, Response,
    Store, StoreOp, StoreReply, identify,
};
use rusqlite::{Connection, OptionalExtension, TransactionBehavior, params};
use std::{
    io::Read,
    path::PathBuf,
    sync::{Arc, Mutex},
    time::Duration,
};

/// The scope is Trust::scope(). Budget limits retained blob bytes, excluding metadata.
#[derive(Clone)]
pub struct NativeOptions {
    pub root: String,
    pub directory: PathBuf,
    pub scope: ContentId,
    pub budget: u64,
}

/// Open on an I/O worker. Only the private test fixture bypasses HTTPS validation.
pub fn native_backend(options: NativeOptions) -> Result<Backend, Error> {
    let url = url::Url::parse(&options.root).map_err(|e| Error::Delivery(e.to_string()))?;
    if url.scheme() != "https"
        || url.host().is_none()
        || !url.username().is_empty()
        || url.password().is_some()
        || url.query().is_some()
        || url.fragment().is_some()
    {
        return Err(Error::InvalidData(
            "expected HTTPS distribution root without credentials, query or fragment",
        ));
    }
    let root = format!("{}/", url.as_str().trim_end_matches('/'));
    let dir = options
        .directory
        .join(blake3::Hash::from(options.scope.0).to_hex().as_str());
    std::fs::create_dir_all(&dir).map_err(|e| Error::Storage(format!("{}: {e}", dir.display())))?;
    let db = Connection::open(dir.join("remote.sqlite3")).map_err(storage)?;
    db.execute_batch("PRAGMA synchronous=FULL;
        CREATE TABLE IF NOT EXISTS heads (scope BLOB PRIMARY KEY, value BLOB NOT NULL);
        CREATE TABLE IF NOT EXISTS blobs (id BLOB PRIMARY KEY, data BLOB NOT NULL, used INTEGER NOT NULL);
        CREATE INDEX IF NOT EXISTS lru ON blobs(used);
        CREATE TEMP TABLE pins (id BLOB PRIMARY KEY, refs INTEGER NOT NULL);
        CREATE TABLE IF NOT EXISTS usage (singleton INTEGER PRIMARY KEY, bytes INTEGER NOT NULL);
        INSERT OR IGNORE INTO usage VALUES(1,0);
        CREATE TRIGGER IF NOT EXISTS added AFTER INSERT ON blobs BEGIN UPDATE usage SET bytes=bytes+length(new.data); END;
        CREATE TRIGGER IF NOT EXISTS removed AFTER DELETE ON blobs BEGIN UPDATE usage SET bytes=bytes-length(old.data); END;").map_err(storage)?;
    Ok(Backend::new(
        Http::new(root),
        Disk {
            db: Arc::new(Mutex::new(db)),
            budget: options.budget,
        },
    )
    .with_install_root(dir))
}

#[derive(Clone)]
struct Http {
    root: String,
    agent: ureq::Agent,
}
impl Http {
    /// Reject redirects, disable transparent decoding and bound the whole attempt.
    fn new(root: String) -> Self {
        let config = ureq::Agent::config_builder()
            .max_redirects(0)
            .http_status_as_error(false)
            .proxy(None)
            .timeout_global(Some(Duration::from_secs(60)))
            .build();
        Self {
            root,
            agent: config.into(),
        }
    }
    /// Read one byte past the ceiling to catch chunked transfers without a length.
    fn attempt(
        &self,
        request: Request,
        range: Option<(u64, u64)>,
    ) -> Result<(Response, Option<String>), Error> {
        let mut get = self
            .agent
            .get(format!("{}{}", self.root, request.path))
            .header("Accept-Encoding", "identity");
        if let Some((start, end)) = range {
            get = get.header("Range", format!("bytes={start}-{end}"));
        }
        if request.path == "latest.json" {
            get = get.header("Cache-Control", "no-cache");
        }
        if let Some(tag) = request.etag {
            get = get.header("If-None-Match", tag);
        }
        let mut r = get.call().map_err(|e| match e {
            ureq::Error::Io(_)
            | ureq::Error::Timeout(_)
            | ureq::Error::HostNotFound
            | ureq::Error::ConnectionFailed => Error::Transient(e.to_string()),
            _ => Error::Delivery(format!("{}: {e}", request.path)),
        })?;
        let status = r.status().as_u16();
        let etag = r
            .headers()
            .get("etag")
            .and_then(|v| v.to_str().ok())
            .map(str::to_owned);
        let mut bytes = Vec::new();
        let content_range = r
            .headers()
            .get("content-range")
            .and_then(|v| v.to_str().ok())
            .map(str::to_owned);
        if status == 200 || status == 206 && range.is_some() {
            if r.headers()
                .get_all("content-encoding")
                .iter()
                .any(|v| !v.as_bytes().eq_ignore_ascii_case(b"identity"))
            {
                return Err(Error::Delivery(format!(
                    "{}: transformed response",
                    request.path
                )));
            }
            r.body_mut()
                .as_reader()
                .take(request.limit.saturating_add(1))
                .read_to_end(&mut bytes)
                .map_err(|e| Error::Transient(e.to_string()))?;
        }
        Ok((
            Response {
                status,
                bytes,
                etag,
            },
            content_range,
        ))
    }
}
impl Fetch for Http {
    fn root(&self) -> &str {
        &self.root
    }
    fn get(&self, request: Request) -> IoFuture<'_, Result<Response, Error>> {
        let http = self.clone();
        Box::pin(blocking::unblock(move || {
            http.attempt(request, None).map(|p| p.0)
        }))
    }
    fn range(
        &self,
        request: Request,
        start: u64,
        end: u64,
    ) -> IoFuture<'_, Result<(Response, Option<String>), Error>> {
        let http = self.clone();
        Box::pin(blocking::unblock(move || {
            http.attempt(request, Some((start, end)))
        }))
    }
    fn sleep(&self, delay: Duration) -> IoFuture<'_, ()> {
        Box::pin(blocking::unblock(move || std::thread::sleep(delay)))
    }
}

struct Disk {
    db: Arc<Mutex<Connection>>,
    budget: u64,
}
fn storage(e: impl std::fmt::Display) -> Error {
    Error::Storage(e.to_string())
}
impl Store for Disk {
    fn apply(&self, op: StoreOp) -> IoFuture<'_, Result<StoreReply, Error>> {
        let db = self.db.clone();
        let budget = self.budget;
        Box::pin(blocking::unblock(move || {
            let mut db = db.lock().map_err(storage)?;
            let tx = db
                .transaction_with_behavior(TransactionBehavior::Immediate)
                .map_err(storage)?;
            let result = operation(&tx, op, budget)?;
            tx.commit().map_err(storage)?;
            Ok(result)
        }))
    }
}

/// Keep the replay check in the same write transaction as replacement.
fn head(db: &Connection, key: ContentId) -> Result<Option<Head>, Error> {
    let data: Option<Vec<u8>> = db
        .query_row("SELECT value FROM heads WHERE scope=?", [key.0], |r| {
            r.get(0)
        })
        .optional()
        .map_err(storage)?;
    data.map(|bytes| serde_json::from_slice(&bytes).map_err(storage))
        .transpose()
}

/// Evict only Remote bytes. TEMP pin counts expire when the backend closes.
fn trim(db: &Connection, budget: u64) -> Result<(), Error> {
    while db
        .query_row("SELECT bytes FROM usage", [], |r| r.get::<_, i64>(0))
        .map_err(storage)?
        > i64::try_from(budget).unwrap_or(i64::MAX)
    {
        let removed = db
            .execute(
                "DELETE FROM blobs WHERE id=(SELECT id FROM blobs
            WHERE id NOT IN (SELECT id FROM pins) ORDER BY used LIMIT 1)",
                [],
            )
            .map_err(storage)?;
        if removed == 0 {
            break;
        }
    }
    Ok(())
}

/// A dropped caller can observe either side of a commit, never a partial value.
fn operation(db: &Connection, op: StoreOp, budget: u64) -> Result<StoreReply, Error> {
    use StoreOp::*;
    match op {
        Head(key) => return Ok(StoreReply::Head(head(db, key)?)),
        Accept(key, value) => {
            value.check(head(db, key)?.as_ref())?;
            db.execute(
                "INSERT OR REPLACE INTO heads VALUES(?,?)",
                params![key.0, serde_json::to_vec(&value).map_err(storage)?],
            )
            .map_err(storage)?;
        }
        Read(id, limit) => {
            let data: Option<Vec<u8>> = db
                .query_row(
                    "SELECT data FROM blobs WHERE id=? AND length(data)<=?",
                    params![id.0, i64::try_from(limit).unwrap_or(i64::MAX)],
                    |r| r.get(0),
                )
                .optional()
                .map_err(storage)?;
            if let Some(bytes) = &data {
                if identify(bytes) != id {
                    db.execute("DELETE FROM blobs WHERE id=?", [id.0])
                        .map_err(storage)?;
                    return Ok(StoreReply::Blob(None));
                }
                db.execute(
                    "UPDATE blobs SET used=(SELECT max(used)+1 FROM blobs) WHERE id=?",
                    [id.0],
                )
                .map_err(storage)?;
            }
            return Ok(StoreReply::Blob(data));
        }
        Promote(id, bytes) => {
            if identify(&bytes) != id {
                return Err(Error::InvalidData("cache identity mismatch"));
            }
            if bytes.len() as u64 > budget {
                return Ok(StoreReply::Done);
            }
            db.execute("DELETE FROM blobs WHERE id=?", [id.0])
                .map_err(storage)?;
            db.execute(
                "INSERT INTO blobs VALUES(?,?,(SELECT coalesce(max(used),0)+1 FROM blobs))",
                params![id.0, bytes],
            )
            .map_err(storage)?;
            trim(db, budget)?;
        }
        Pin(id) => {
            db.execute(
                "INSERT INTO pins VALUES(?,1) ON CONFLICT(id) DO UPDATE SET refs=refs+1",
                [id.0],
            )
            .map_err(storage)?;
        }
        Unpin(id) => {
            db.execute("UPDATE pins SET refs=refs-1 WHERE id=?", [id.0])
                .map_err(storage)?;
            db.execute("DELETE FROM pins WHERE id=? AND refs=0", [id.0])
                .map_err(storage)?;
            trim(db, budget)?;
        }
        Evict(id)
            if db
                .query_row(
                    "SELECT EXISTS(SELECT 1 FROM pins WHERE id=?)",
                    [id.0],
                    |r| r.get::<_, bool>(0),
                )
                .map_err(storage)? =>
        {
            return Ok(StoreReply::Pinned);
        }
        Evict(id) | Invalidate(id) => {
            db.execute("DELETE FROM blobs WHERE id=?", [id.0])
                .map_err(storage)?;
        }
    }
    Ok(StoreReply::Done)
}

#[cfg(test)]
mod tests {
    use super::*;
    use futures_lite::future::block_on;
    use std::{
        io::{BufRead, BufReader, Write},
        net::TcpListener,
    };

    #[test]
    fn bounded_loopback_get() {
        let server = TcpListener::bind("127.0.0.1:0").unwrap();
        let root = format!("http://{}/stable/", server.local_addr().unwrap());
        let b = Backend::new(Http::new(root.clone()), MemoryStore::default());
        let worker = std::thread::spawn(move || {
            let mut count = 0;
            for headers in [
                "200 OK\r\nETag: \"v1\"".to_string(),
                format!("302 Found\r\nLocation: {root}other"),
                "200 OK\r\nContent-Encoding: gzip".into(),
                "200 OK".into(),
            ] {
                let (mut socket, _) = server.accept().unwrap();
                let lines = BufReader::new(&socket)
                    .lines()
                    .map(Result::unwrap)
                    .take_while(|line| !line.is_empty())
                    .collect::<Vec<_>>();
                assert_eq!(lines[0], "GET /stable/latest.json HTTP/1.1");
                assert!(
                    lines
                        .iter()
                        .any(|l| l.eq_ignore_ascii_case("If-None-Match: \"prior\""))
                );
                write!(
                    socket,
                    "HTTP/1.1 {headers}\r\nConnection: close\r\nContent-Length: 3\r\n\r\nabc"
                )
                .unwrap();
                count += 1;
            }
            count
        });
        let get = |limit| {
            block_on(b.get(Request {
                path: "latest.json".into(),
                limit,
                etag: Some("\"prior\"".into()),
            }))
        };
        let ok = get(3).unwrap();
        assert_eq!(ok.bytes, b"abc");
        assert_eq!(ok.etag.as_deref(), Some("\"v1\""));
        for (limit, reason) in [
            (3, "HTTP 302"),
            (3, "transformed response"),
            (2, "exceeds byte limit"),
        ] {
            let error = get(limit).unwrap_err().to_string();
            assert!(error.contains(reason), "{error}");
        }
        assert_eq!(worker.join().unwrap(), 4);
    }
}
