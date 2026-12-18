//! Test a sign-in provider's entered values before they are saved (spec 115
//! FR-020, R6).
//!
//! An issuer-derived provider (Keycloak) is asked for its discovery document,
//! which must name the same issuer. Any other provider's authorization
//! endpoint is asked whether anything is there. Nothing is stored, no secret
//! is sent anywhere, and every address goes through the same outbound guard a
//! save does, so a test cannot reach an address a save would refuse.

use std::time::Duration;

use thunderforge_axum_oauth::provider_kind::ProviderKind;
use thunderforge_axum_oidc::url_guard::check_outbound_url;

use super::providers::{OAuthProviderUpdate, load_oauth_providers};
use crate::state::AppState;

/// What the test found. `reason` is set whenever `reachable` is false.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProviderTest {
    pub reachable: bool,
    pub reason: Option<String>,
}

impl ProviderTest {
    fn ok() -> Self {
        ProviderTest {
            reachable: true,
            reason: None,
        }
    }

    fn failed(reason: impl Into<String>) -> Self {
        ProviderTest {
            reachable: false,
            reason: Some(reason.into()),
        }
    }
}

/// What to ask, worked out from the saved row and the entered values.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Probe {
    /// `{issuer}/.well-known/openid-configuration`, expecting `issuer`.
    Discovery { url: String, issuer: String },
    /// The authorization endpoint: anything answering there counts.
    Authorization { url: String },
}

fn probe_for(
    provider_key: &str,
    saved_issuer: Option<&str>,
    saved_authorization_url: &str,
    update: &OAuthProviderUpdate,
) -> Probe {
    let kind = ProviderKind::from_provider_key(provider_key);
    let derives = kind.is_some_and(|k| k.required_issuer_field().is_some());
    let issuer = update
        .issuer_url
        .as_deref()
        .map(str::trim)
        .filter(|url| !url.is_empty())
        .or(saved_issuer)
        .map(|issuer| issuer.trim_end_matches('/').to_string());
    match (derives, issuer) {
        (true, Some(issuer)) => Probe::Discovery {
            url: format!("{issuer}/.well-known/openid-configuration"),
            issuer,
        },
        _ => Probe::Authorization {
            url: saved_authorization_url.to_string(),
        },
    }
}

/// The sentence for an HTTP answer from the probe's address.
fn judge(probe: &Probe, status: u16, body: Option<&str>) -> ProviderTest {
    match probe {
        Probe::Discovery { url, issuer } => {
            if status == 404 {
                return ProviderTest::failed(format!(
                    "Nothing is published at {url}. Check the issuer URL: for Keycloak it \
                     ends in /realms/<realm>."
                ));
            }
            if !(200..300).contains(&status) {
                return ProviderTest::failed(format!(
                    "The provider answered {url} with status {status}, not its discovery \
                     document."
                ));
            }
            let named = body
                .and_then(|text| serde_json::from_str::<serde_json::Value>(text).ok())
                .and_then(|doc| {
                    doc.get("issuer")
                        .and_then(|v| v.as_str())
                        .map(str::to_string)
                });
            match named {
                Some(named) if named.trim_end_matches('/') == issuer => ProviderTest::ok(),
                Some(named) => ProviderTest::failed(format!(
                    "The provider calls itself {named}, not {issuer}. Use the issuer URL it \
                     publishes, or sign-in will refuse its tokens."
                )),
                None => ProviderTest::failed(format!(
                    "Something answered at {url}, but not with a discovery document."
                )),
            }
        }
        Probe::Authorization { url } => match status {
            404 => ProviderTest::failed(format!(
                "Nothing is at the provider's sign-in address, {url}."
            )),
            500.. => ProviderTest::failed(format!(
                "The provider's sign-in address answered with an error (status {status})."
            )),
            _ => ProviderTest::ok(),
        },
    }
}

/// Test `update` laid over the saved provider `provider_id`.
pub async fn test_oauth_provider(
    state: &AppState,
    provider_id: uuid::Uuid,
    update: &OAuthProviderUpdate,
) -> Result<ProviderTest, String> {
    let providers = load_oauth_providers(state).await?;
    let saved = providers
        .into_iter()
        .find(|provider| provider.id == provider_id)
        .ok_or_else(|| "That sign-in provider no longer exists.".to_string())?;

    let client_id = update
        .oauth_client_id
        .as_deref()
        .map(str::trim)
        .filter(|id| !id.is_empty())
        .or(saved.oauth_client_id.as_deref());
    if client_id.is_none() {
        return Ok(ProviderTest::failed(
            "Give the client id the provider issued for this instance first.",
        ));
    }

    let probe = probe_for(
        &saved.provider_key,
        saved.issuer_url.as_deref(),
        &saved.authorization_url,
        update,
    );
    let url = match &probe {
        Probe::Discovery { url, .. } | Probe::Authorization { url } => url.clone(),
    };
    if let Err(refusal) = check_outbound_url(&url, cfg!(debug_assertions)) {
        return Ok(ProviderTest::failed(refusal.message()));
    }

    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(5))
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .map_err(|_| "The test could not be started.".to_string())?;
    let response = match client.get(&url).send().await {
        Ok(response) => response,
        Err(error) if error.is_timeout() => {
            return Ok(ProviderTest::failed(format!(
                "{url} did not answer within 5 seconds."
            )));
        }
        Err(_) => {
            return Ok(ProviderTest::failed(format!(
                "{url} could not be reached. Check the address, and that this server can \
                 reach it."
            )));
        }
    };
    let status = response.status().as_u16();
    let body = match probe {
        Probe::Discovery { .. } => response.text().await.ok(),
        Probe::Authorization { .. } => None,
    };
    Ok(judge(&probe, status, body.as_deref()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn with_issuer(issuer: &str) -> OAuthProviderUpdate {
        OAuthProviderUpdate {
            issuer_url: Some(issuer.to_string()),
            ..OAuthProviderUpdate::default()
        }
    }

    #[test]
    fn keycloak_is_asked_for_its_discovery_document() {
        let probe = probe_for(
            "keycloak",
            None,
            "",
            &with_issuer("https://id.example/realms/main/"),
        );
        assert_eq!(
            probe,
            Probe::Discovery {
                url: "https://id.example/realms/main/.well-known/openid-configuration".into(),
                issuer: "https://id.example/realms/main".into(),
            }
        );
    }

    #[test]
    fn a_fixed_provider_is_asked_at_its_authorization_endpoint() {
        let probe = probe_for(
            "discord",
            None,
            "https://discord.com/oauth2/authorize",
            &Default::default(),
        );
        assert_eq!(
            probe,
            Probe::Authorization {
                url: "https://discord.com/oauth2/authorize".into()
            }
        );
    }

    #[test]
    fn a_discovery_document_for_another_issuer_is_a_readable_failure() {
        let probe = Probe::Discovery {
            url: "https://id.example/realms/a/.well-known/openid-configuration".into(),
            issuer: "https://id.example/realms/a".into(),
        };
        let result = judge(
            &probe,
            200,
            Some(r#"{"issuer":"https://id.example/realms/b"}"#),
        );
        assert!(!result.reachable);
        assert!(result.reason.unwrap().contains("realms/b"));
        assert!(
            judge(
                &probe,
                200,
                Some(r#"{"issuer":"https://id.example/realms/a"}"#)
            )
            .reachable
        );
    }

    #[test]
    fn a_missing_realm_says_where_to_look() {
        let probe = Probe::Discovery {
            url: "https://id.example/realms/x/.well-known/openid-configuration".into(),
            issuer: "https://id.example/realms/x".into(),
        };
        let result = judge(&probe, 404, None);
        assert!(result.reason.unwrap().contains("/realms/<realm>"));
    }

    #[test]
    fn an_authorization_endpoint_refusing_a_bare_request_still_counts() {
        let probe = Probe::Authorization {
            url: "https://p.example/auth".into(),
        };
        assert!(judge(&probe, 400, None).reachable);
        assert!(!judge(&probe, 404, None).reachable);
        assert!(!judge(&probe, 502, None).reachable);
    }
}
