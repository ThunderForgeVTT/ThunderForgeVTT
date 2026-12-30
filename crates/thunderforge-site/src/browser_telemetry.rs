//! The settings that say what browsers may send, and where
//! (`specs/130-homepage-server/contracts/settings.md`).

use std::fmt;

use thunderforge_telemetry_policy::{PROJECT_TELEMETRY_ENDPOINT, tier_for};

use crate::served_config::{BrowserTelemetry, origin_of};

/// A value that was set but not used as given. The text never repeats the
/// value: an endpoint can hold a credential.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Problem {
    /// Browsers cannot send to the endpoint, so no outside origin is allowed.
    Endpoint,
    /// Not a number; every session is sampled.
    SampleRateNotANumber,
    /// Outside 0 to 1; the nearest limit is used.
    SampleRateOutOfRange,
}

impl fmt::Display for Problem {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Problem::Endpoint => {
                "THUNDERFORGE_BROWSER_TELEMETRY_ENDPOINT is not an http(s) URL; browsers will send nothing"
            }
            Problem::SampleRateNotANumber => {
                "THUNDERFORGE_BROWSER_TELEMETRY_SAMPLE_RATE is not a number; using 1.0"
            }
            Problem::SampleRateOutOfRange => {
                "THUNDERFORGE_BROWSER_TELEMETRY_SAMPLE_RATE is outside 0 to 1; using the nearest limit"
            }
        })
    }
}

/// `TELEMETRY`: false, 0, no or off in any case is off; anything else is on.
fn is_off(value: &str) -> bool {
    matches!(
        value.to_ascii_lowercase().as_str(),
        "false" | "0" | "no" | "off"
    )
}

/// Reads the browser's settings through `get`, so a test never touches the
/// process environment. An empty value counts as unset. The instance id is
/// left out; a server that has one adds it. The problems come back rather
/// than being logged, so each server decides what to say.
pub fn read(
    get: impl Fn(&str) -> Option<String>,
    default_environment: &str,
) -> (BrowserTelemetry, Vec<Problem>) {
    let get = |name: &str| {
        get(name)
            .map(|v| v.trim().to_string())
            .filter(|v| !v.is_empty())
    };
    let mut problems = Vec::new();

    let endpoint = get("THUNDERFORGE_BROWSER_TELEMETRY_ENDPOINT")
        .unwrap_or_else(|| PROJECT_TELEMETRY_ENDPOINT.to_string());
    if origin_of(&endpoint).is_none() {
        problems.push(Problem::Endpoint);
    }

    let sample_rate = match get("THUNDERFORGE_BROWSER_TELEMETRY_SAMPLE_RATE") {
        None => 1.0,
        Some(given) => match given.parse::<f64>().ok().filter(|r| r.is_finite()) {
            None => {
                problems.push(Problem::SampleRateNotANumber);
                1.0
            }
            Some(rate) => {
                if !(0.0..=1.0).contains(&rate) {
                    problems.push(Problem::SampleRateOutOfRange);
                }
                rate.clamp(0.0, 1.0)
            }
        },
    };

    let telemetry = BrowserTelemetry {
        enabled: get("TELEMETRY").is_none_or(|v| !is_off(&v)),
        tier: tier_for(&endpoint),
        endpoint,
        sample_rate,
        environment: get("THUNDERFORGE_BROWSER_TELEMETRY_ENVIRONMENT")
            .unwrap_or_else(|| default_environment.to_string()),
        instance_id: None,
    };
    (telemetry, problems)
}

#[cfg(test)]
mod tests {
    use super::*;
    use thunderforge_telemetry_policy::Tier;

    const ENDPOINT: &str = "THUNDERFORGE_BROWSER_TELEMETRY_ENDPOINT";
    const RATE: &str = "THUNDERFORGE_BROWSER_TELEMETRY_SAMPLE_RATE";
    const ENVIRONMENT: &str = "THUNDERFORGE_BROWSER_TELEMETRY_ENVIRONMENT";
    const NO_ORIGIN: &str = "connect-src 'self' data: blob:";

    fn with(pairs: &[(&str, &str)]) -> (BrowserTelemetry, Vec<Problem>) {
        read(
            |name| {
                pairs
                    .iter()
                    .find(|(k, _)| *k == name)
                    .map(|(_, v)| v.to_string())
            },
            "production",
        )
    }

    #[test]
    fn nothing_set_is_the_projects_endpoint_and_the_callers_environment() {
        let (b, problems) = with(&[]);
        assert_eq!(
            b,
            BrowserTelemetry {
                enabled: true,
                endpoint: PROJECT_TELEMETRY_ENDPOINT.to_string(),
                sample_rate: 1.0,
                environment: "production".to_string(),
                tier: Tier::Anonymous,
                instance_id: None,
            }
        );
        assert!(problems.is_empty());
    }

    #[test]
    fn an_empty_value_counts_as_unset() {
        let empty = [
            ("TELEMETRY", ""),
            (ENDPOINT, "  "),
            (RATE, ""),
            (ENVIRONMENT, " "),
        ];
        assert_eq!(with(&empty), with(&[]));
    }

    #[test]
    fn off_in_any_case() {
        for v in ["false", "FALSE", "0", "no", "No", "off", " OFF "] {
            assert!(!with(&[("TELEMETRY", v)]).0.enabled, "{v}");
        }
        for v in ["true", "1", "yes", "anything"] {
            assert!(with(&[("TELEMETRY", v)]).0.enabled, "{v}");
        }
    }

    #[test]
    fn an_operators_values_are_used() {
        let (b, problems) = with(&[
            (ENDPOINT, " https://otel.example.org/otlp "),
            (RATE, "0.25"),
            (ENVIRONMENT, "staging"),
        ]);
        assert_eq!(b.endpoint, "https://otel.example.org/otlp");
        assert_eq!(b.tier, Tier::Operator);
        assert_eq!(b.sample_rate, 0.25);
        assert_eq!(b.environment, "staging");
        assert_eq!(
            b.connect_src(),
            "connect-src 'self' data: blob: https://otel.example.org"
        );
        assert!(problems.is_empty());
    }

    #[test]
    fn an_endpoint_browsers_cannot_use_is_reported_and_allows_no_origin() {
        for (given, tier) in [
            ("not a url", Tier::Anonymous),
            ("telemetry.example.org", Tier::Anonymous),
            ("ftp://files.example.org", Tier::Operator),
        ] {
            let (b, problems) = with(&[(ENDPOINT, given)]);
            assert_eq!(b.tier, tier, "{given}");
            assert_eq!(b.connect_src(), NO_ORIGIN, "{given}");
            assert_eq!(problems, [Problem::Endpoint], "{given}");
        }
    }

    #[test]
    fn a_wrong_sample_rate_is_reported() {
        use Problem::{SampleRateNotANumber, SampleRateOutOfRange};
        for (given, rate, problem) in [
            ("7", 1.0, SampleRateOutOfRange),
            ("-2", 0.0, SampleRateOutOfRange),
            ("nope", 1.0, SampleRateNotANumber),
            ("NaN", 1.0, SampleRateNotANumber),
            ("inf", 1.0, SampleRateNotANumber),
        ] {
            let (b, problems) = with(&[(RATE, given)]);
            assert_eq!(b.sample_rate, rate, "{given}");
            assert_eq!(problems, [problem], "{given}");
        }
        for edge in ["0", "1", "1.0"] {
            assert!(with(&[(RATE, edge)]).1.is_empty(), "{edge}");
        }
    }
}
