//! Client ID metadata documents: a `client_id` that is an `https` URL names
//! its own registration, fetched from it (contracts/oauth.md).
//!
//! TODO(shared): mcp-oauth-authorization-server.
//!
//! Fetched once and kept a day: https only, no redirects, 10 seconds, 1 MiB,
//! and never from a loopback or private address, since the server is the
//! one making the request. The document's `client_id` must be its own URL.

use std::net::IpAddr;
use std::time::Duration;

use chrono::{DateTime, Utc};
use diesel::prelude::*;

use super::store::{check_redirect, client_name, find_client, insert_client};
use crate::mcp::models::AssistantClient;
use crate::schema::assistant_clients;

pub const KEEP_FOR: chrono::Duration = chrono::Duration::hours(24);
pub const MAX_BYTES: usize = 1024 * 1024;
pub const TIMEOUT: Duration = Duration::from_secs(10);

/// Whether `client_id` names a metadata document rather than a registration.
pub fn is_document_url(client_id: &str) -> bool {
    client_id.starts_with("https://")
}

/// The HTTP client the fetch uses.
pub fn http_client() -> reqwest::Client {
    reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(TIMEOUT)
        .build()
        .expect("a client with no custom TLS builds")
}

/// Why a host is never fetched from.
pub fn refuse_host(url: &url::Url) -> Option<String> {
    let host = url.host_str()?;
    if host.eq_ignore_ascii_case("localhost") {
        return Some("a metadata document is never fetched from localhost".to_owned());
    }
    let bare = host.trim_start_matches('[').trim_end_matches(']');
    if let Ok(ip) = bare.parse::<IpAddr>() {
        let private = match ip {
            IpAddr::V4(v4) => {
                v4.is_loopback() || v4.is_private() || v4.is_link_local() || v4.is_unspecified()
            }
            IpAddr::V6(v6) => {
                v6.is_loopback() || v6.is_unspecified() || (v6.segments()[0] & 0xfe00) == 0xfc00
            }
        };
        if private {
            return Some("a metadata document is never fetched from a private address".to_owned());
        }
    }
    None
}

#[derive(serde::Deserialize)]
struct Document {
    client_id: String,
    client_name: Option<String>,
    #[serde(default)]
    redirect_uris: Vec<String>,
    token_endpoint_auth_method: Option<String>,
}

/// Checks a fetched document against the URL it came from.
pub fn read_document(url: &str, body: &[u8]) -> Result<(String, Vec<String>), String> {
    if body.len() > MAX_BYTES {
        return Err("the metadata document is larger than 1 MiB".to_owned());
    }
    let document: Document = serde_json::from_slice(body)
        .map_err(|e| format!("the metadata document is not valid: {e}"))?;
    if document.client_id != url {
        return Err("the metadata document's client_id is not its own URL".to_owned());
    }
    if document
        .token_endpoint_auth_method
        .as_deref()
        .is_some_and(|m| m != "none")
    {
        return Err("only public clients connect here".to_owned());
    }
    if document.redirect_uris.is_empty() {
        return Err("the metadata document names no redirect URI".to_owned());
    }
    for uri in &document.redirect_uris {
        check_redirect(uri)?;
    }
    Ok((
        client_name(document.client_name.as_deref()),
        document.redirect_uris,
    ))
}

async fn fetch(http: &reqwest::Client, url: &str) -> Result<(String, Vec<String>), String> {
    let parsed = url::Url::parse(url).map_err(|_| "the client_id is not a URL".to_owned())?;
    if let Some(why) = refuse_host(&parsed) {
        return Err(why);
    }
    let mut response = http
        .get(url)
        .header("Accept", "application/json")
        .send()
        .await
        .map_err(|e| format!("the metadata document could not be fetched: {e}"))?;
    if !response.status().is_success() {
        return Err(format!(
            "the metadata document answered {}",
            response.status()
        ));
    }
    let mut body = Vec::new();
    while let Some(chunk) = response
        .chunk()
        .await
        .map_err(|e| format!("the metadata document could not be read: {e}"))?
    {
        body.extend_from_slice(&chunk);
        if body.len() > MAX_BYTES {
            return Err("the metadata document is larger than 1 MiB".to_owned());
        }
    }
    read_document(url, &body)
}

/// The client a metadata document names, from the copy kept within a day or
/// fetched now.
pub async fn resolve(
    state: &crate::state::AppState,
    http: &reqwest::Client,
    url: &str,
    now: DateTime<Utc>,
) -> Result<AssistantClient, String> {
    let mut conn = state
        .db_pool
        .get()
        .map_err(|_| "no database connection".to_owned())?;
    let kept = {
        let url = url.to_owned();
        tokio::task::spawn_blocking(move || find_client(&mut conn, &url).map(|c| (c, conn)))
            .await
            .map_err(|_| "task failed".to_owned())?
            .map_err(|e| e.to_string())?
    };
    let (kept, mut conn) = kept;
    if let Some(client) = kept
        && client.registration == "metadata_document"
        && client.created_at + KEEP_FOR > now
    {
        return Ok(client);
    }
    let (name, redirects) = fetch(http, url).await?;
    let url = url.to_owned();
    tokio::task::spawn_blocking(move || {
        conn.transaction(|conn| {
            let client = insert_client(conn, &url, &name, &redirects, "metadata_document")?;
            // Kept a day from this fetch.
            diesel::update(assistant_clients::table.find(client.id))
                .set((
                    assistant_clients::created_at.eq(now),
                    assistant_clients::registration.eq("metadata_document"),
                ))
                .execute(conn)?;
            Ok::<_, diesel::result::Error>(AssistantClient {
                created_at: now,
                ..client
            })
        })
    })
    .await
    .map_err(|_| "task failed".to_owned())?
    .map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    const URL: &str = "https://client.example/oauth/metadata.json";

    #[test]
    fn a_document_names_itself_and_registers_like_any_public_client() {
        let good = format!(
            r#"{{"client_id":"{URL}","client_name":"Claude","redirect_uris":["https://client.example/cb"]}}"#
        );
        assert_eq!(
            read_document(URL, good.as_bytes()).unwrap(),
            (
                "Claude".to_owned(),
                vec!["https://client.example/cb".to_owned()]
            )
        );
        let other = r#"{"client_id":"https://evil.example/m.json","redirect_uris":["https://client.example/cb"]}"#;
        assert!(
            read_document(URL, other.as_bytes()).is_err(),
            "client_id must match"
        );
        let secret = format!(
            r#"{{"client_id":"{URL}","redirect_uris":["https://client.example/cb"],"token_endpoint_auth_method":"client_secret_post"}}"#
        );
        assert!(read_document(URL, secret.as_bytes()).is_err());
        let wildcard =
            format!(r#"{{"client_id":"{URL}","redirect_uris":["https://*.example/cb"]}}"#);
        assert!(read_document(URL, wildcard.as_bytes()).is_err());
        assert!(
            read_document(URL, &vec![b' '; MAX_BYTES + 1]).is_err(),
            "too large"
        );
    }

    #[test]
    fn private_hosts_are_never_fetched() {
        for host in [
            "https://localhost/m.json",
            "https://127.0.0.1/m.json",
            "https://10.0.0.5/m.json",
            "https://192.168.1.2/m.json",
            "https://[::1]/m.json",
            "https://[fd00::1]/m.json",
        ] {
            assert!(
                refuse_host(&url::Url::parse(host).unwrap()).is_some(),
                "{host}"
            );
        }
        assert!(refuse_host(&url::Url::parse(URL).unwrap()).is_none());
    }
}
