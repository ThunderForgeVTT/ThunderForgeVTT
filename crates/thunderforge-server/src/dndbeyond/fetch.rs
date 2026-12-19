//! The one request this feature makes (spec 118 FR-012 to FR-016, research R6,
//! ADR-125 section 6): a sheet PDF from `https://www.dndbeyond.com`, and
//! nothing else.
//!
//! - The host is fixed and the path must be a sheet's (`link::is_sheet_path`).
//! - The name is resolved here, every address is checked, and the request is
//!   pinned to the checked addresses, so DNS cannot swap in a private one.
//! - Redirects are followed by hand, at most [`MAX_REDIRECTS`], and only to a
//!   sheet path on the same origin.
//! - The body is read in chunks and abandoned past the size bound.
//! - Connect and total time are bounded.
//! - The optional session travels only as a cookie on these requests, marked
//!   sensitive, never in a URL, never in an error.

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};
use std::time::Duration;

use reqwest::header::{CONTENT_TYPE, COOKIE, HeaderValue, LOCATION, USER_AGENT};
use secrecy::{ExposeSecret as _, SecretString};
use url::Url;

use super::link::{self, HOST};

/// Redirects followed before giving up.
pub const MAX_REDIRECTS: usize = 3;

/// Said to D&D Beyond on every request: who is asking (research R3).
pub const AGENT: &str = "ThunderForgeVTT sheet import";

/// The name of D&D Beyond's sign-in cookie (FR-112).
pub const SESSION_COOKIE: &str = "CobaltSession";

/// Bounds on one fetch.
#[derive(Debug, Clone, Copy)]
pub struct Limits {
    pub max_bytes: usize,
    pub connect: Duration,
    pub total: Duration,
}

impl Limits {
    /// Spec 048's 10 MB, a 10 s connect and a 20 s whole (research R6).
    pub const fn standard() -> Self {
        Self {
            max_bytes: 10 * 1024 * 1024,
            connect: Duration::from_secs(10),
            total: Duration::from_secs(20),
        }
    }
}

/// Where sheets are fetched from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Origin {
    pub scheme: String,
    pub host: String,
    pub port: u16,
    /// Only the debug-build test origin sets this, and only loopback passes.
    pub allow_loopback: bool,
}

/// The environment variable that points a debug build at the e2e stand-in.
pub const TEST_ORIGIN_ENV: &str = "THUNDERFORGE_DNDBEYOND_TEST_ORIGIN";

impl Origin {
    pub fn production() -> Self {
        Self {
            scheme: "https".into(),
            host: HOST.into(),
            port: 443,
            allow_loopback: false,
        }
    }

    /// The production origin, or, in a debug build only, a loopback stand-in
    /// named by [`TEST_ORIGIN_ENV`]. A release build ignores the variable.
    pub fn from_env() -> Self {
        #[cfg(debug_assertions)]
        if let Some(origin) = std::env::var(TEST_ORIGIN_ENV)
            .ok()
            .and_then(|v| Self::test_origin(&v))
        {
            return origin;
        }
        Self::production()
    }

    /// A loopback `http://127.0.0.1:<port>` origin, for tests and the stand-in.
    pub fn test_origin(text: &str) -> Option<Self> {
        let url = Url::parse(text).ok()?;
        let host = url.host_str()?.to_string();
        let ip: IpAddr = host.parse().ok()?;
        if !ip.is_loopback() {
            return None;
        }
        Some(Self {
            scheme: url.scheme().to_string(),
            host,
            port: url.port_or_known_default()?,
            allow_loopback: true,
        })
    }

    fn url(&self, path: &str) -> Result<Url, FetchError> {
        Url::parse(&format!(
            "{}://{}:{}{}",
            self.scheme, self.host, self.port, path
        ))
        .map_err(|_| FetchError::Blocked)
    }

    fn same(&self, url: &Url) -> bool {
        url.scheme() == self.scheme
            && url.host_str() == Some(self.host.as_str())
            && url.port_or_known_default() == Some(self.port)
            && url.username().is_empty()
            && url.password().is_none()
            && url.query().is_none()
    }
}

/// Why a fetch ended without a sheet. Never carries a URL, header or session.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FetchError {
    /// D&D Beyond has no sheet there (403 or 404 without a session): its PDF
    /// was never exported, or the character is private.
    NotFound,
    /// The session was sent and refused (401 or 403 with it, FR-123).
    SessionRefused,
    /// D&D Beyond asked us to slow down.
    Busy,
    /// D&D Beyond answered with an error.
    Unavailable,
    /// The answer was not a PDF.
    NotAPdf,
    /// The answer was larger than the bound.
    TooLarge,
    /// Connecting or reading took too long.
    TimedOut,
    /// The request would have gone somewhere it must not: a private address,
    /// a redirect off the sheet path, too many redirects.
    Blocked,
}

impl FetchError {
    /// The reason code the job records (contracts/graphql.md).
    pub fn code(&self) -> &'static str {
        match self {
            FetchError::NotFound => "NOT_FOUND",
            FetchError::SessionRefused => "SESSION_EXPIRED",
            FetchError::Busy => "BUSY",
            FetchError::Unavailable => "UNAVAILABLE",
            FetchError::NotAPdf => "NOT_A_PDF",
            FetchError::TooLarge => "TOO_LARGE",
            FetchError::TimedOut => "TIMED_OUT",
            FetchError::Blocked => "BLOCKED",
        }
    }
}

fn v4_forbidden(ip: Ipv4Addr) -> bool {
    let o = ip.octets();
    ip.is_private()
        || ip.is_loopback()
        || ip.is_link_local()
        || ip.is_unspecified()
        || ip.is_broadcast()
        || ip.is_multicast()
        || ip.is_documentation()
        || o[0] == 0
        || (o[0] == 100 && (64..128).contains(&o[1])) // shared address space
        || (o[0] == 192 && o[1] == 0 && o[2] == 0) // IETF protocol assignments
        || (o[0] == 198 && (18..20).contains(&o[1])) // benchmarking
        || o[0] >= 240 // reserved
}

fn v6_forbidden(ip: Ipv6Addr) -> bool {
    if let Some(v4) = ip.to_ipv4_mapped() {
        return v4_forbidden(v4);
    }
    let s = ip.segments();
    ip.is_loopback()
        || ip.is_unspecified()
        || ip.is_multicast()
        || (s[0] & 0xfe00) == 0xfc00 // unique local
        || (s[0] & 0xffc0) == 0xfe80 // link-local
        || (s[0] == 0x2001 && s[1] == 0x0db8) // documentation
        || (s[0] == 0x0064 && s[1] == 0xff9b) // NAT64 to anywhere
        || (s[0] == 0x2002) // 6to4 to anywhere
}

/// Whether an address is one the server must never be sent to.
pub fn forbidden(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => v4_forbidden(v4),
        IpAddr::V6(v6) => v6_forbidden(v6),
    }
}

async fn checked_addrs(origin: &Origin) -> Result<Vec<SocketAddr>, FetchError> {
    let found: Vec<SocketAddr> = tokio::net::lookup_host((origin.host.as_str(), origin.port))
        .await
        .map_err(|_| FetchError::Unavailable)?
        .collect();
    let ok: Vec<SocketAddr> = found
        .into_iter()
        .filter(|a| {
            if origin.allow_loopback {
                a.ip().is_loopback()
            } else {
                !forbidden(a.ip())
            }
        })
        .collect();
    if ok.is_empty() {
        return Err(FetchError::Blocked);
    }
    Ok(ok)
}

/// Fetch the sheet at `path` on `origin`. `session` is sent as D&D Beyond's
/// sign-in cookie when given.
pub async fn fetch_sheet(
    origin: &Origin,
    path: &str,
    session: Option<&SecretString>,
    limits: Limits,
) -> Result<Vec<u8>, FetchError> {
    match tokio::time::timeout(limits.total, fetch_inner(origin, path, session, limits)).await {
        Ok(result) => result,
        Err(_) => Err(FetchError::TimedOut),
    }
}

async fn fetch_inner(
    origin: &Origin,
    path: &str,
    session: Option<&SecretString>,
    limits: Limits,
) -> Result<Vec<u8>, FetchError> {
    if !link::is_sheet_path(path) {
        return Err(FetchError::Blocked);
    }
    let addrs = checked_addrs(origin).await?;
    let client = reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .no_proxy()
        .https_only(origin.scheme == "https")
        .connect_timeout(limits.connect)
        .timeout(limits.total)
        .resolve_to_addrs(&origin.host, &addrs)
        .build()
        .map_err(|_| FetchError::Unavailable)?;
    let cookie = match session {
        Some(s) => {
            let mut v = HeaderValue::from_str(&format!("{SESSION_COOKIE}={}", s.expose_secret()))
                .map_err(|_| FetchError::SessionRefused)?;
            v.set_sensitive(true);
            Some(v)
        }
        None => None,
    };

    let mut url = origin.url(path)?;
    for _ in 0..=MAX_REDIRECTS {
        let mut req = client.get(url.clone()).header(USER_AGENT, AGENT);
        if let Some(c) = &cookie {
            req = req.header(COOKIE, c.clone());
        }
        let mut resp = req.send().await.map_err(|e| {
            if e.is_timeout() {
                FetchError::TimedOut
            } else {
                FetchError::Unavailable
            }
        })?;
        let status = resp.status();
        if status.is_redirection() {
            let next = resp
                .headers()
                .get(LOCATION)
                .and_then(|v| v.to_str().ok())
                .and_then(|loc| url.join(loc).ok())
                .ok_or(FetchError::Blocked)?;
            if !origin.same(&next) || !link::is_sheet_path(next.path()) {
                return Err(FetchError::Blocked);
            }
            url = next;
            continue;
        }
        match status.as_u16() {
            200 => {}
            401 | 403 if session.is_some() => return Err(FetchError::SessionRefused),
            403 | 404 | 410 => return Err(FetchError::NotFound),
            429 => return Err(FetchError::Busy),
            _ => return Err(FetchError::Unavailable),
        }
        let kind = resp
            .headers()
            .get(CONTENT_TYPE)
            .and_then(|v| v.to_str().ok())
            .unwrap_or("")
            .to_ascii_lowercase();
        if !(kind.starts_with("application/pdf") || kind.starts_with("application/octet-stream")) {
            return Err(FetchError::NotAPdf);
        }
        if resp
            .content_length()
            .is_some_and(|n| n > limits.max_bytes as u64)
        {
            return Err(FetchError::TooLarge);
        }
        let mut body = Vec::new();
        while let Some(chunk) = resp.chunk().await.map_err(|e| {
            if e.is_timeout() {
                FetchError::TimedOut
            } else {
                FetchError::Unavailable
            }
        })? {
            if body.len() + chunk.len() > limits.max_bytes {
                return Err(FetchError::TooLarge);
            }
            body.extend_from_slice(&chunk);
        }
        if !body.starts_with(b"%PDF-") {
            return Err(FetchError::NotAPdf);
        }
        return Ok(body);
    }
    Err(FetchError::Blocked)
}

#[cfg(test)]
#[path = "fetch_tests.rs"]
mod tests;
