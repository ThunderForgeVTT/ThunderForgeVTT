//! The settings (`specs/130-homepage-server/contracts/settings.md`).
//!
//! A flag wins over its environment variable, and an empty value of either
//! counts as unset. Secrets come from the environment only, so they never show
//! in a process list, and they print redacted.

use std::fmt;
use std::net::SocketAddr;
use std::path::PathBuf;

use clap::Parser;
use thunderforge_site::browser_telemetry;
use thunderforge_site::served_config::BrowserTelemetry;
use url::{Host, Url};

const STATIC_DIR: &str = "/srv/site";
const LISTEN: &str = "0.0.0.0:8080";
const METRICS_LISTEN: &str = "0.0.0.0:9113";
const GITHUB_API: &str = "https://api.github.com";

/// The command line. Each flag has an environment variable of the name given
/// in its help.
#[derive(Clone, Debug, Default, Parser)]
#[command(
    name = "thunderforge-landing-server",
    version,
    about = "Serves thunderforge.dev: the homepage, the browser demo and the cached GitHub window"
)]
pub struct Flags {
    /// Folder with the built site [env: STATIC_DIR] [default: /srv/site]
    #[arg(long)]
    pub static_dir: Option<String>,
    /// Public address [env: LANDING_LISTEN] [default: 0.0.0.0:8080]
    #[arg(long)]
    pub listen: Option<String>,
    /// Private address for metrics [env: LANDING_METRICS_LISTEN] [default: 0.0.0.0:9113]
    #[arg(long)]
    pub metrics_listen: Option<String>,
    /// GitHub's API, https or loopback http [env: LANDING_GITHUB_API] [default: https://api.github.com]
    #[arg(long)]
    pub github_api: Option<String>,
    /// The environment browsers report [env: THUNDERFORGE_BROWSER_TELEMETRY_ENVIRONMENT] [default: production]
    #[arg(long)]
    pub telemetry_environment: Option<String>,
}

/// A value that never prints.
#[derive(Clone, PartialEq, Eq)]
pub struct Secret(String);

impl Secret {
    pub fn new(value: impl Into<String>) -> Self {
        Self(value.into())
    }

    /// The value itself, for the one place that uses it.
    pub fn expose(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for Secret {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("<redacted>")
    }
}

/// How the server signs in to GitHub.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum GithubLogin {
    App {
        client_id: String,
        private_key_base64: Secret,
    },
    Token(Secret),
    None,
}

#[derive(Clone, Debug)]
pub struct Config {
    pub static_dir: PathBuf,
    pub listen: SocketAddr,
    pub metrics_listen: SocketAddr,
    pub github_api: Url,
    pub github_login: GithubLogin,
    pub telemetry: BrowserTelemetry,
}

/// A setting the server cannot start with. The text names the setting and
/// never repeats its value.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Invalid {
    Listen,
    MetricsListen,
    GithubApi,
}

impl fmt::Display for Invalid {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Invalid::Listen => "LANDING_LISTEN is not an address and port",
            Invalid::MetricsListen => "LANDING_METRICS_LISTEN is not an address and port",
            Invalid::GithubApi => {
                "LANDING_GITHUB_API is neither an https URL nor an http URL on loopback"
            }
        })
    }
}

impl std::error::Error for Invalid {}

/// A setting the server starts without, and says so.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Warning {
    Telemetry(browser_telemetry::Problem),
    HalfAnApp,
}

impl fmt::Display for Warning {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Warning::Telemetry(problem) => problem.fmt(f),
            Warning::HalfAnApp => f.write_str(
                "only one of LANDING_GITHUB_APP_CLIENT_ID and LANDING_GITHUB_APP_PRIVATE_KEY_BASE64 is set; not signing in as the App",
            ),
        }
    }
}

impl Config {
    /// Reads the settings, the environment through `env`, so a test never
    /// touches the process's own.
    ///
    /// # Errors
    ///
    /// [`Invalid`], for a value the server cannot start with.
    pub fn read(
        flags: Flags,
        env: impl Fn(&str) -> Option<String>,
    ) -> Result<(Self, Vec<Warning>), Invalid> {
        let env = |name: &str| given(env(name));
        let setting = |flag: Option<String>, name: &str, default: &str| {
            given(flag)
                .or_else(|| env(name))
                .unwrap_or_else(|| default.to_string())
        };

        let listen = setting(flags.listen, "LANDING_LISTEN", LISTEN)
            .parse()
            .map_err(|_| Invalid::Listen)?;
        let metrics_listen = setting(
            flags.metrics_listen,
            "LANDING_METRICS_LISTEN",
            METRICS_LISTEN,
        )
        .parse()
        .map_err(|_| Invalid::MetricsListen)?;
        let github_api = github_api(&setting(flags.github_api, "LANDING_GITHUB_API", GITHUB_API))
            .ok_or(Invalid::GithubApi)?;

        let environment = given(flags.telemetry_environment);
        let (telemetry, problems) = browser_telemetry::read(
            |name| match (&environment, name) {
                (Some(flag), "THUNDERFORGE_BROWSER_TELEMETRY_ENVIRONMENT") => Some(flag.clone()),
                _ => env(name),
            },
            "production",
        );
        let mut warnings: Vec<_> = problems.into_iter().map(Warning::Telemetry).collect();

        let token = || {
            env("GITHUB_TOKEN").map_or(GithubLogin::None, |token| {
                GithubLogin::Token(Secret::new(token))
            })
        };
        let github_login = match (
            env("LANDING_GITHUB_APP_CLIENT_ID"),
            env("LANDING_GITHUB_APP_PRIVATE_KEY_BASE64"),
        ) {
            (Some(client_id), Some(key)) => GithubLogin::App {
                client_id,
                private_key_base64: Secret::new(key),
            },
            (None, None) => token(),
            _ => {
                warnings.push(Warning::HalfAnApp);
                token()
            }
        };

        let config = Self {
            static_dir: setting(flags.static_dir, "STATIC_DIR", STATIC_DIR).into(),
            listen,
            metrics_listen,
            github_api,
            github_login,
            telemetry,
        };
        Ok((config, warnings))
    }
}

fn given(value: Option<String>) -> Option<String> {
    value
        .map(|v| v.trim().to_string())
        .filter(|v| !v.is_empty())
}

/// The token goes to this address, so it must be `https`, or stay on this
/// machine.
fn github_api(value: &str) -> Option<Url> {
    let url = Url::parse(value).ok()?;
    let host = url.host()?;
    let loopback = match host {
        Host::Ipv4(ip) => ip.is_loopback(),
        Host::Ipv6(ip) => ip.is_loopback(),
        Host::Domain(name) => name == "localhost",
    };
    (url.scheme() == "https" || (url.scheme() == "http" && loopback)).then_some(url)
}

#[cfg(test)]
mod tests {
    use super::*;
    use thunderforge_site::browser_telemetry::Problem;

    const APP_ID: &str = "LANDING_GITHUB_APP_CLIENT_ID";
    const APP_KEY: &str = "LANDING_GITHUB_APP_PRIVATE_KEY_BASE64";

    fn read(flags: Flags, env: &[(&str, &str)]) -> Result<(Config, Vec<Warning>), Invalid> {
        Config::read(flags, |name| {
            env.iter()
                .find(|(k, _)| *k == name)
                .map(|(_, v)| v.to_string())
        })
    }

    fn with(env: &[(&str, &str)]) -> (Config, Vec<Warning>) {
        read(Flags::default(), env).unwrap()
    }

    fn assert_defaults((config, warnings): (Config, Vec<Warning>)) {
        assert_eq!(config.static_dir, PathBuf::from("/srv/site"));
        assert_eq!(config.listen, "0.0.0.0:8080".parse().unwrap());
        assert_eq!(config.metrics_listen, "0.0.0.0:9113".parse().unwrap());
        assert_eq!(config.github_api.as_str(), "https://api.github.com/");
        assert_eq!(config.github_login, GithubLogin::None);
        assert!(config.telemetry.enabled);
        assert_eq!(config.telemetry.environment, "production");
        assert_eq!(config.telemetry.instance_id, None);
        assert_eq!(warnings, []);
    }

    #[test]
    fn nothing_set_is_the_contracts_defaults() {
        assert_defaults(with(&[]));
    }

    #[test]
    fn an_empty_value_counts_as_unset() {
        let names = [
            "STATIC_DIR",
            "LANDING_LISTEN",
            "LANDING_METRICS_LISTEN",
            "LANDING_GITHUB_API",
            "THUNDERFORGE_BROWSER_TELEMETRY_ENVIRONMENT",
            "THUNDERFORGE_BROWSER_TELEMETRY_ENDPOINT",
            "THUNDERFORGE_BROWSER_TELEMETRY_SAMPLE_RATE",
            "TELEMETRY",
            APP_ID,
            APP_KEY,
            "GITHUB_TOKEN",
        ];
        for empty in ["", "  "] {
            assert_defaults(with(&names.map(|name| (name, empty))));
            let flags = Flags {
                static_dir: Some(empty.into()),
                listen: Some(empty.into()),
                metrics_listen: Some(empty.into()),
                github_api: Some(empty.into()),
                telemetry_environment: Some(empty.into()),
            };
            assert_defaults(read(flags, &[]).unwrap());
        }
    }

    #[test]
    fn each_variable_is_read() {
        let (config, warnings) = with(&[
            ("STATIC_DIR", "/tmp/site"),
            ("LANDING_LISTEN", "127.0.0.1:1"),
            ("LANDING_METRICS_LISTEN", "[::1]:2"),
            ("LANDING_GITHUB_API", "http://127.0.0.1:3"),
            ("THUNDERFORGE_BROWSER_TELEMETRY_ENVIRONMENT", "staging"),
            ("TELEMETRY", "Off"),
        ]);
        assert_eq!(config.static_dir, PathBuf::from("/tmp/site"));
        assert_eq!(config.listen, "127.0.0.1:1".parse().unwrap());
        assert_eq!(config.metrics_listen, "[::1]:2".parse().unwrap());
        assert_eq!(config.github_api.as_str(), "http://127.0.0.1:3/");
        assert_eq!(config.telemetry.environment, "staging");
        assert!(!config.telemetry.enabled);
        assert_eq!(warnings, []);
    }

    #[test]
    fn a_flag_wins_over_its_variable() {
        let flags = Flags::parse_from([
            "thunderforge-landing-server",
            "--static-dir=/flag",
            "--listen=127.0.0.1:10",
            "--metrics-listen=127.0.0.1:11",
            "--github-api=http://localhost:12",
            "--telemetry-environment=flag",
        ]);
        let (config, _) = read(
            flags,
            &[
                ("STATIC_DIR", "/env"),
                ("LANDING_LISTEN", "127.0.0.1:1"),
                ("LANDING_METRICS_LISTEN", "127.0.0.1:2"),
                ("LANDING_GITHUB_API", "https://example.org"),
                ("THUNDERFORGE_BROWSER_TELEMETRY_ENVIRONMENT", "env"),
            ],
        )
        .unwrap();
        assert_eq!(config.static_dir, PathBuf::from("/flag"));
        assert_eq!(config.listen.port(), 10);
        assert_eq!(config.metrics_listen.port(), 11);
        assert_eq!(config.github_api.as_str(), "http://localhost:12/");
        assert_eq!(config.telemetry.environment, "flag");
    }

    #[test]
    fn an_address_that_cannot_be_used_stops_the_start() {
        for (name, value, invalid) in [
            ("LANDING_LISTEN", "8080", Invalid::Listen),
            ("LANDING_LISTEN", "example.org:80", Invalid::Listen),
            (
                "LANDING_METRICS_LISTEN",
                "0.0.0.0:99999",
                Invalid::MetricsListen,
            ),
            ("LANDING_GITHUB_API", "not a url", Invalid::GithubApi),
            (
                "LANDING_GITHUB_API",
                "ftp://api.github.com",
                Invalid::GithubApi,
            ),
            (
                "LANDING_GITHUB_API",
                "http://api.github.com",
                Invalid::GithubApi,
            ),
            (
                "LANDING_GITHUB_API",
                "http://127.0.0.1.example.org",
                Invalid::GithubApi,
            ),
        ] {
            let error = read(Flags::default(), &[(name, value)]).unwrap_err();
            assert_eq!(error, invalid, "{name}={value}");
            assert!(error.to_string().starts_with(name));
            assert!(!error.to_string().contains(value));
        }
    }

    #[test]
    fn the_api_may_be_https_anywhere_or_http_on_loopback() {
        for value in [
            "https://github.example.org/api/v3",
            "http://localhost:1",
            "http://127.0.0.9:1",
            "http://[::1]:1",
        ] {
            with(&[("LANDING_GITHUB_API", value)]);
        }
    }

    #[test]
    fn a_telemetry_problem_is_a_warning_and_not_a_stop() {
        let (config, warnings) = with(&[
            ("THUNDERFORGE_BROWSER_TELEMETRY_ENDPOINT", "not a url"),
            ("THUNDERFORGE_BROWSER_TELEMETRY_SAMPLE_RATE", "lots"),
        ]);
        assert_eq!(config.telemetry.sample_rate, 1.0);
        assert_eq!(
            warnings,
            [
                Warning::Telemetry(Problem::Endpoint),
                Warning::Telemetry(Problem::SampleRateNotANumber),
            ]
        );
    }

    #[test]
    fn the_app_comes_before_the_token() {
        let token = ("GITHUB_TOKEN", "t0ken");
        let app = GithubLogin::App {
            client_id: "Iv1".into(),
            private_key_base64: Secret::new("a2V5"),
        };
        let by_token = GithubLogin::Token(Secret::new("t0ken"));

        let (config, warnings) = with(&[(APP_ID, "Iv1"), (APP_KEY, "a2V5"), token]);
        assert_eq!((config.github_login, warnings), (app, vec![]));
        let (config, warnings) = with(&[token]);
        assert_eq!((config.github_login, warnings), (by_token.clone(), vec![]));

        for half in [(APP_ID, "Iv1"), (APP_KEY, "a2V5")] {
            let (config, warnings) = with(&[half, token]);
            assert_eq!(config.github_login, by_token);
            assert_eq!(warnings, [Warning::HalfAnApp]);
            let (config, warnings) = with(&[half]);
            assert_eq!(config.github_login, GithubLogin::None);
            assert_eq!(warnings, [Warning::HalfAnApp]);
        }
    }

    #[test]
    fn a_secret_never_prints() {
        for env in [
            &[(APP_ID, "Iv1"), (APP_KEY, "hush")][..],
            &[("GITHUB_TOKEN", "hush")],
        ] {
            let printed = format!("{:?}", with(env));
            assert!(printed.contains("<redacted>"), "{printed}");
            assert!(!printed.contains("hush"), "{printed}");
        }
    }
}
