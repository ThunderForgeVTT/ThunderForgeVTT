//! Calls per connection (spec 107, FR-032): a token bucket, 60 a minute
//! with bursts of 20. Constants in version 1: the settings registry has no
//! integer kind (research, the note before R6). Per process, like the auth
//! limiter; a connection spread over several replicas gets each one's share.

use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use uuid::Uuid;

pub const CALLS_PER_MINUTE: f64 = 60.0;
pub const BURST: f64 = 20.0;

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

    /// Takes one call from the connection's bucket, or says how long until
    /// one is free.
    pub fn check(&self, connection_id: Uuid) -> Result<(), Duration> {
        self.check_at(connection_id, Instant::now())
    }

    pub fn check_at(&self, connection_id: Uuid, now: Instant) -> Result<(), Duration> {
        let Ok(mut buckets) = self.buckets.lock() else {
            return Ok(());
        };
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
    fn connections_have_their_own_buckets() {
        let limiter = RateLimiter::new(60.0, 1.0);
        let now = Instant::now();
        assert!(limiter.check_at(Uuid::new_v4(), now).is_ok());
        assert!(limiter.check_at(Uuid::new_v4(), now).is_ok());
    }
}
