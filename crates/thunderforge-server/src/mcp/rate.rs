//! Calls per connection (spec 107, FR-032): a token bucket, 60 a minute
//! with bursts of 20; the wiki-import tools have their own, of 300 a minute
//! with bursts of 50 (spec 113 FR-040). Constants in version 1: the settings registry has no
//! integer kind (research, the note before R6). Per process, like the auth
//! limiter; a connection spread over several replicas gets each one's share.
//! It fails closed (spec 121, G8): a poisoned lock refuses the call it
//! meets. A bucket that has refilled is forgotten when a new one is made,
//! so memory follows the connections active within one refill.

use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use uuid::Uuid;

pub const CALLS_PER_MINUTE: f64 = 60.0;
pub const BURST: f64 = 20.0;

/// Spec 113 FR-040: bringing in a wiki is many calls in a row, so the
/// import tools have their own, larger allowance, kept apart so an import
/// never spends the ordinary one (and the ordinary tools never spend it).
pub const IMPORT_CALLS_PER_MINUTE: f64 = 300.0;
pub const IMPORT_BURST: f64 = 50.0;

/// The tools that bring a wiki in (spec 113 US4).
pub const IMPORT_TOOLS: &[&str] = &[
    "importLorePage",
    "importSessionRecap",
    "resolveImportedLoreLinks",
    "loreImportSource",
];

/// The allowances a connection draws on: one per class of tool.
pub struct ToolLimits {
    ordinary: RateLimiter,
    imports: RateLimiter,
}

impl Default for ToolLimits {
    fn default() -> Self {
        Self {
            ordinary: RateLimiter::default(),
            imports: RateLimiter::new(IMPORT_CALLS_PER_MINUTE, IMPORT_BURST),
        }
    }
}

impl ToolLimits {
    /// Both classes with the same allowance, as a test sets one.
    pub fn uniform(per_minute: f64, burst: f64) -> Self {
        Self {
            ordinary: RateLimiter::new(per_minute, burst),
            imports: RateLimiter::new(per_minute, burst),
        }
    }

    fn for_tool(&self, tool: &str) -> &RateLimiter {
        if IMPORT_TOOLS.contains(&tool) {
            &self.imports
        } else {
            &self.ordinary
        }
    }

    /// Takes one call of `tool` from the connection's allowance for it.
    pub fn check(&self, connection_id: Uuid, tool: &str) -> Result<(), Duration> {
        self.for_tool(tool).check(connection_id)
    }

    pub fn check_at(&self, connection_id: Uuid, tool: &str, now: Instant) -> Result<(), Duration> {
        self.for_tool(tool).check_at(connection_id, now)
    }
}

pub struct RateLimiter {
    per_second: f64,
    burst: f64,
    buckets: Mutex<HashMap<Uuid, (f64, Instant)>>,
}

impl Default for RateLimiter {
    fn default() -> Self {
        Self::new(CALLS_PER_MINUTE, BURST)
    }
}

impl RateLimiter {
    pub fn new(per_minute: f64, burst: f64) -> Self {
        Self {
            per_second: per_minute / 60.0,
            burst,
            buckets: Mutex::new(HashMap::new()),
        }
    }

    /// How many connections it holds a bucket for.
    #[cfg(test)]
    fn len(&self) -> usize {
        self.buckets.lock().map_or(0, |b| b.len())
    }

    /// Takes one call from the connection's bucket, or says how long until
    /// one is free.
    pub fn check(&self, connection_id: Uuid) -> Result<(), Duration> {
        self.check_at(connection_id, Instant::now())
    }

    pub fn check_at(&self, connection_id: Uuid, now: Instant) -> Result<(), Duration> {
        // Spec 121 (G8): a lock poisoned by a panic elsewhere refuses this
        // call rather than letting it through, then is cleared: the buckets
        // are plain numbers, never half-written in a way that matters, and
        // refusing every call from then on would turn one panic into an
        // outage.
        let mut buckets = match self.buckets.lock() {
            Ok(buckets) => buckets,
            Err(_) => {
                self.buckets.clear_poison();
                return Err(Duration::from_secs(1));
            }
        };
        if !buckets.contains_key(&connection_id) {
            // A bucket that has refilled is the same as none, so forget it:
            // the map holds only connections that called within one refill.
            let (rate, burst) = (self.per_second, self.burst);
            buckets.retain(|_, (tokens, at)| {
                *tokens + now.saturating_duration_since(*at).as_secs_f64() * rate < burst
            });
        }
        let (tokens, at) = buckets.entry(connection_id).or_insert((self.burst, now));
        let refilled = (*tokens
            + now.saturating_duration_since(*at).as_secs_f64() * self.per_second)
            .min(self.burst);
        *at = now;
        if refilled >= 1.0 {
            *tokens = refilled - 1.0;
            Ok(())
        } else {
            *tokens = refilled;
            Err(Duration::from_secs_f64((1.0 - refilled) / self.per_second))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_burst_of_twenty_then_one_a_second() {
        let limiter = RateLimiter::default();
        let id = Uuid::new_v4();
        let start = Instant::now();
        for _ in 0..20 {
            assert!(limiter.check_at(id, start).is_ok());
        }
        let wait = limiter.check_at(id, start).unwrap_err();
        assert!(wait <= Duration::from_secs(1));
        assert!(limiter.check_at(id, start + Duration::from_secs(1)).is_ok());
    }

    #[test]
    fn import_tools_have_their_own_larger_allowance() {
        let limits = ToolLimits::default();
        let id = Uuid::new_v4();
        let start = Instant::now();
        // The ordinary allowance runs out at its burst of 20 ...
        for _ in 0..20 {
            assert!(limits.check_at(id, "createLoreEntry", start).is_ok());
        }
        assert!(limits.check_at(id, "createLoreEntry", start).is_err());
        // ... and the import tools still have all of theirs: 50 at once.
        for _ in 0..50 {
            assert!(limits.check_at(id, "importLorePage", start).is_ok());
        }
        assert!(limits.check_at(id, "importLorePage", start).is_err());
        // Five a second refill imports; one a second refills the rest.
        let later = start + Duration::from_secs(1);
        for _ in 0..5 {
            assert!(
                limits
                    .check_at(id, "resolveImportedLoreLinks", later)
                    .is_ok()
            );
        }
        assert!(limits.check_at(id, "importSessionRecap", later).is_err());
        assert!(limits.check_at(id, "worldLoreEntries", later).is_ok());
        assert!(limits.check_at(id, "worldLoreEntries", later).is_err());
    }

    #[test]
    fn only_the_wiki_import_tools_are_imports() {
        assert_eq!(IMPORT_CALLS_PER_MINUTE, 5.0 * CALLS_PER_MINUTE);
        for tool in IMPORT_TOOLS {
            assert!(tool.contains("Import") || tool.starts_with("import"));
        }
        assert!(!IMPORT_TOOLS.contains(&"createLoreEntry"));
        assert!(!IMPORT_TOOLS.contains(&"assistantImportLink"));
    }

    /// Spec 121 (G8): a guard that breaks shuts. The call that finds the
    /// lock poisoned is refused; the limiter then judges calls as before.
    #[test]
    fn a_poisoned_lock_refuses_then_recovers() {
        let limiter = std::sync::Arc::new(RateLimiter::new(60.0, 5.0));
        let id = Uuid::new_v4();
        let now = Instant::now();
        assert!(limiter.check_at(id, now).is_ok());
        let poisoner = std::sync::Arc::clone(&limiter);
        let _ = std::thread::spawn(move || {
            let _held = poisoner.buckets.lock().unwrap();
            panic!("poison the limiter's lock");
        })
        .join();
        assert!(limiter.buckets.is_poisoned());
        assert!(
            limiter.check_at(id, now).is_err(),
            "a poisoned lock let a call through"
        );
        assert!(
            limiter.check_at(id, now).is_ok(),
            "the limiter never recovered"
        );
    }

    /// Spec 121 (G8): a bucket that has refilled says nothing a missing one
    /// would not, so it is forgotten when a new connection comes, and the
    /// map stays as large as the connections active within one refill.
    #[test]
    fn idle_buckets_are_forgotten_when_a_new_one_comes() {
        let limiter = RateLimiter::new(60.0, 20.0);
        let start = Instant::now();
        for _ in 0..100 {
            assert!(limiter.check_at(Uuid::new_v4(), start).is_ok());
        }
        let busy = Uuid::new_v4();
        let later = start + Duration::from_secs(10);
        for _ in 0..20 {
            assert!(limiter.check_at(busy, later).is_ok());
        }
        // Twenty seconds after the first hundred they are full again; the
        // busy one, ten seconds after it emptied, is not.
        let after = start + Duration::from_secs(21);
        assert!(limiter.check_at(Uuid::new_v4(), after).is_ok());
        assert_eq!(limiter.len(), 2, "idle buckets were kept");
        // The busy connection kept what it had spent.
        for _ in 0..11 {
            assert!(limiter.check_at(busy, after).is_ok());
        }
        assert!(
            limiter.check_at(busy, after).is_err(),
            "a busy bucket was reset"
        );
    }

    #[test]
    fn connections_have_their_own_buckets() {
        let limiter = RateLimiter::new(60.0, 1.0);
        let now = Instant::now();
        assert!(limiter.check_at(Uuid::new_v4(), now).is_ok());
        assert!(limiter.check_at(Uuid::new_v4(), now).is_ok());
    }
}
