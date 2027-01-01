//! The files visitors ask for most, answered from memory (research R5).
//!
//! Reading a file takes several trips to the thread pool, which made every
//! file about twice as slow as nginx's. An answer is kept as the routes below
//! gave it, headers and all, so no serving rule is repeated here.
//!
//! The site's folder does not change while the server runs: it is part of the
//! image.

use std::collections::HashMap;
use std::fs;
use std::path::Path;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use axum::body::{Body, Bytes, to_bytes};
use axum::extract::{Request, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::middleware::Next;
use axum::response::{IntoResponse as _, Response};

/// All kept answers together. With the GitHub cache's 20 MB it stays well
/// inside the 64 MB the server may use.
const ALL: u64 = 20 * 1024 * 1024;

/// One answer: the compressed engine fits, the plain one does not.
const ONE: u64 = 8 * 1024 * 1024;

/// What gzip may add to a file it cannot make smaller.
const GZIP_EXTRA: u64 = 1024;

/// A request with one of these may get something other than the whole file.
const NOT_THE_WHOLE_FILE: [header::HeaderName; 4] = [
    header::RANGE,
    header::IF_RANGE,
    header::IF_MATCH,
    header::IF_UNMODIFIED_SINCE,
];

/// What describes a body, and so is not in an answer without one.
const OF_THE_BODY: [header::HeaderName; 4] = [
    header::CONTENT_TYPE,
    header::CONTENT_ENCODING,
    header::CONTENT_LENGTH,
    header::ACCEPT_RANGES,
];

/// The copy a returning visitor has.
enum TheirCopy {
    None,
    Tagged(String),
    /// By its date or as one of several: the routes decide.
    Other,
}

impl TheirCopy {
    /// A tag goes before a date, which browsers send beside it.
    fn read(headers: &HeaderMap) -> Self {
        let Some(tag) = headers.get(header::IF_NONE_MATCH) else {
            return if headers.contains_key(header::IF_MODIFIED_SINCE) {
                Self::Other
            } else {
                Self::None
            };
        };
        match tag.to_str() {
            Ok(tag) if tag.ends_with('"') && !tag.contains(',') => {
                Self::Tagged(strong(tag).to_owned())
            }
            _ => Self::Other,
        }
    }

    fn is(&self, headers: &HeaderMap) -> bool {
        let Self::Tagged(tag) = self else {
            return false;
        };
        headers
            .get(header::ETAG)
            .and_then(|v| v.to_str().ok())
            .is_some_and(|current| strong(current) == tag)
    }
}

/// A tag as compared for a whole file, where weak and strong are the same.
fn strong(tag: &str) -> &str {
    tag.strip_prefix("W/").unwrap_or(tag)
}

/// The encodings we send that the browser takes. Files differ by nothing else.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
struct Takes {
    brotli: bool,
    gzip: bool,
}

impl Takes {
    /// None for a header that weighs its encodings or names one we do not
    /// know: the routes decide those.
    fn read(headers: &HeaderMap) -> Option<Self> {
        let mut takes = Self::default();
        for value in headers.get_all(header::ACCEPT_ENCODING) {
            for name in value.to_str().ok()?.split(',') {
                match name.trim() {
                    "br" => takes.brotli = true,
                    "gzip" => takes.gzip = true,
                    "deflate" | "zstd" | "identity" | "" => {}
                    _ => return None,
                }
            }
        }
        Some(takes)
    }
}

type Key = (Arc<str>, Takes);

#[derive(Debug)]
struct Kept {
    /// None while the first request for it reads it.
    answer: Option<(HeaderMap, Bytes)>,
    size: u64,
    asked: u64,
}

#[derive(Debug, Default)]
struct Shelf {
    kept: HashMap<Key, Kept>,
    size: u64,
    /// Counts the requests, to tell which answer was asked for longest ago.
    now: u64,
}

impl Shelf {
    /// Room for `size` more, from the answers asked for longest ago. False if
    /// what is being read right now leaves too little.
    fn make_room(&mut self, size: u64) -> bool {
        while self.size + size > ALL {
            let oldest = self
                .kept
                .iter()
                .filter(|(_, kept)| kept.answer.is_some())
                .min_by_key(|(_, kept)| kept.asked)
                .map(|(key, _)| key.clone());
            let Some(oldest) = oldest else { return false };
            self.remove(&oldest);
        }
        true
    }

    fn remove(&mut self, key: &Key) {
        if let Some(kept) = self.kept.remove(key) {
            self.size -= kept.size;
        }
    }
}

#[derive(Clone, Debug)]
pub struct Memory {
    /// Every address that is a file, and its size. Nothing else is kept, so
    /// made-up addresses take no room.
    files: Arc<HashMap<Arc<str>, u64>>,
    shelf: Arc<Mutex<Shelf>>,
}

impl Memory {
    pub fn of(folder: &Path) -> Self {
        let mut files = HashMap::new();
        find(folder, "/", &mut files);
        Self {
            files: Arc::new(files),
            shelf: Arc::default(),
        }
    }

    fn shelf(&self) -> MutexGuard<'_, Shelf> {
        self.shelf.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn recall(&self, key: &Key, copy: &TheirCopy) -> Option<Response> {
        let (mut headers, body) = {
            let mut shelf = self.shelf();
            shelf.now += 1;
            let now = shelf.now;
            let kept = shelf.kept.get_mut(key)?;
            kept.asked = now;
            kept.answer.clone()?
        };
        let mut response = if copy.is(&headers) {
            for name in OF_THE_BODY {
                headers.remove(name);
            }
            StatusCode::NOT_MODIFIED.into_response()
        } else {
            Response::new(Body::from(body))
        };
        *response.headers_mut() = headers;
        Some(response)
    }

    /// The right to read and keep the answer for `key`, for one request at a
    /// time: a crowd asking for the engine must not each hold a copy.
    fn claim(&self, key: &Key, size: u64) -> Option<Claim> {
        let mut shelf = self.shelf();
        if size > ONE || shelf.kept.contains_key(key) || !shelf.make_room(size) {
            return None;
        }
        shelf.size += size;
        let asked = shelf.now;
        shelf.kept.insert(
            key.clone(),
            Kept {
                answer: None,
                size,
                asked,
            },
        );
        Some(Claim {
            memory: self.clone(),
            key: key.clone(),
            read: false,
        })
    }
}

/// Dropped before the answer was read, as when the visitor leaves, it gives
/// the room back.
struct Claim {
    memory: Memory,
    key: Key,
    read: bool,
}

impl Claim {
    fn keep(mut self, headers: HeaderMap, body: Bytes) {
        let mut shelf = self.memory.shelf();
        if let Some(kept) = shelf.kept.get_mut(&self.key) {
            let (claimed, size) = (kept.size, body.len() as u64);
            kept.size = size;
            kept.answer = Some((headers, body));
            shelf.size = shelf.size - claimed + size;
        }
        drop(shelf);
        self.read = true;
    }
}

impl Drop for Claim {
    fn drop(&mut self) {
        if !self.read {
            self.memory.shelf().remove(&self.key);
        }
    }
}

/// The files under `folder`, by the address they are served at.
fn find(folder: &Path, address: &str, files: &mut HashMap<Arc<str>, u64>) {
    for entry in fs::read_dir(folder).into_iter().flatten().flatten() {
        let (Ok(kind), Some(name)) = (
            entry.file_type(),
            entry.file_name().to_str().map(String::from),
        ) else {
            continue;
        };
        if kind.is_dir() {
            find(&entry.path(), &format!("{address}{name}/"), files);
        } else if let Ok(about) = entry.metadata()
            && kind.is_file()
        {
            if name == "index.html" {
                files.insert(address.into(), about.len());
            }
            files.insert(format!("{address}{name}").into(), about.len());
        }
    }
}

pub async fn from_memory(State(memory): State<Memory>, request: Request, next: Next) -> Response {
    let headers = request.headers();
    let whole = !NOT_THE_WHOLE_FILE.iter().any(|h| headers.contains_key(h));
    let copy = TheirCopy::read(headers);
    let (Some((address, size)), Some(takes), true) = (
        memory.files.get_key_value(request.uri().path()),
        Takes::read(headers),
        whole && !matches!(copy, TheirCopy::Other),
    ) else {
        return next.run(request).await;
    };
    let key = (address.clone(), takes);
    if let Some(answer) = memory.recall(&key, &copy) {
        return answer;
    }

    let response = next.run(request).await;
    if response.status() != StatusCode::OK {
        return response;
    }
    // An answer compressed on its way out does not say how long it is.
    let size = response
        .headers()
        .get(header::CONTENT_LENGTH)
        .and_then(|v| v.to_str().ok()?.parse().ok())
        .unwrap_or(size + GZIP_EXTRA);
    let Some(claim) = memory.claim(&key, size) else {
        return response;
    };
    let (mut parts, body) = response.into_parts();
    match to_bytes(body, usize::try_from(size).unwrap_or(usize::MAX)).await {
        Ok(body) => {
            parts
                .headers
                .insert(header::CONTENT_LENGTH, body.len().into());
            claim.keep(parts.headers.clone(), body.clone());
            Response::from_parts(parts, Body::from(body))
        }
        Err(error) => {
            tracing::error!(%error, address = &*key.0, "a file could not be read");
            StatusCode::INTERNAL_SERVER_ERROR.into_response()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::Router;
    use axum::middleware::from_fn_with_state;
    use axum::routing::get;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use tower::ServiceExt as _;

    /// A site whose every answer is `size` bytes, and how often it was asked.
    fn site(files: &[&str], size: usize) -> (Router, Memory, Arc<AtomicUsize>) {
        let asked = Arc::new(AtomicUsize::new(0));
        let memory = Memory {
            files: Arc::new(files.iter().map(|f| ((*f).into(), size as u64)).collect()),
            shelf: Arc::default(),
        };
        let count = asked.clone();
        let answer = move || {
            count.fetch_add(1, Ordering::Relaxed);
            async move { ([("x-rule", "kept")], vec![b'a'; size]) }
        };
        let app = Router::new()
            .fallback(get(answer))
            .layer(from_fn_with_state(memory.clone(), from_memory));
        (app, memory, asked)
    }

    async fn ask(app: &Router, path: &str, headers: &[(&str, &str)]) -> (HeaderMap, usize) {
        let mut request = Request::get(path);
        for (name, value) in headers {
            request = request.header(*name, *value);
        }
        let request = request.body(Body::empty()).unwrap();
        let (parts, body) = app.clone().oneshot(request).await.unwrap().into_parts();
        (
            parts.headers,
            to_bytes(body, usize::MAX).await.unwrap().len(),
        )
    }

    #[tokio::test]
    async fn a_file_is_read_once_and_answered_the_same_again() {
        let (app, _, asked) = site(&["/a.js"], 10);
        let first = ask(&app, "/a.js", &[]).await;
        assert_eq!(first, ask(&app, "/a.js?again", &[]).await);
        assert_eq!(first.0["x-rule"], "kept");
        assert_eq!(first.0["content-length"], "10");
        assert_eq!(asked.load(Ordering::Relaxed), 1);
    }

    #[tokio::test]
    async fn each_set_of_encodings_is_an_answer_of_its_own() {
        let (app, memory, _) = site(&["/a.js"], 10);
        for takes in [
            "br",
            "gzip",
            "gzip, br",
            "gzip, deflate, br, zstd",
            "identity",
        ] {
            ask(&app, "/a.js", &[("accept-encoding", takes)]).await;
        }
        assert_eq!(memory.shelf().kept.len(), 4);
    }

    #[tokio::test]
    async fn what_may_differ_from_the_whole_file_is_not_kept() {
        let (app, memory, asked) = site(&["/a.js"], 10);
        for header in [
            ("range", "bytes=0-1"),
            ("if-none-match", "\"1\", \"2\""),
            ("if-none-match", "*"),
            ("if-modified-since", "Thu, 01 Jan 2026 00:00:00 GMT"),
            ("accept-encoding", "br;q=0, gzip"),
            ("accept-encoding", "*"),
        ] {
            ask(&app, "/a.js", &[header]).await;
        }
        ask(&app, "/made-up", &[]).await;
        assert_eq!(asked.load(Ordering::Relaxed), 7);
        assert!(memory.shelf().kept.is_empty());
    }

    #[tokio::test]
    async fn the_one_asked_for_longest_ago_makes_room() {
        let size = usize::try_from(ALL / 3).unwrap();
        let (app, memory, asked) = site(&["/a", "/b", "/c", "/d"], size);
        for path in ["/a", "/b", "/c", "/a", "/d", "/a"] {
            assert_eq!(ask(&app, path, &[]).await.1, size);
        }
        assert_eq!(asked.load(Ordering::Relaxed), 4, "/a stayed");
        assert!(memory.shelf().size <= ALL);
        ask(&app, "/b", &[]).await;
        assert_eq!(asked.load(Ordering::Relaxed), 5, "/b had gone");
    }

    #[tokio::test]
    async fn a_file_too_large_is_sent_and_not_kept() {
        let size = usize::try_from(ONE).unwrap() + 1;
        let (app, memory, _) = site(&["/engine"], size);
        assert_eq!(ask(&app, "/engine", &[]).await.1, size);
        assert!(memory.shelf().kept.is_empty());
    }

    #[test]
    fn one_request_reads_at_a_time_and_gives_the_room_back() {
        let (_, memory, _) = site(&["/a"], 10);
        let key = ("/a".into(), Takes::default());
        let claim = memory.claim(&key, 10).unwrap();
        assert!(memory.claim(&key, 10).is_none());
        assert!(memory.recall(&key, &TheirCopy::None).is_none());
        drop(claim);
        assert_eq!(memory.shelf().size, 0);
        assert!(memory.claim(&key, 10).is_some());
    }

    #[test]
    fn a_page_is_found_at_its_folder_too() {
        let folder = tempfile::tempdir().unwrap();
        fs::create_dir(folder.path().join("demo")).unwrap();
        fs::write(folder.path().join("demo/index.html"), "demo").unwrap();
        let memory = Memory::of(folder.path());
        let mut found: Vec<_> = memory.files.iter().map(|(a, s)| (&**a, *s)).collect();
        found.sort_unstable();
        assert_eq!(found, [("/demo/", 4), ("/demo/index.html", 4)]);
    }
}
