//! The database pool's instruments (R18, FR-013).
//!
//! sqlx has no event handler, so `db::acquire` times each checkout and
//! reports it here, a timeout being `PoolTimedOut`; the connection counts are
//! read from the pool only when a reader collects.

use opentelemetry::KeyValue;
use opentelemetry::metrics::Meter;

use super::instruments::{Recorders, recorders};

/// A checkout: how long it waited, or that it timed out (`db::acquire`
/// calls this).
pub fn record_acquire(waited: std::time::Duration, outcome: Result<(), &sqlx::Error>) {
    record_acquire_into(recorders(), waited, outcome);
}

fn record_acquire_into(
    recorders: Option<&'static Recorders>,
    waited: std::time::Duration,
    outcome: Result<(), &sqlx::Error>,
) {
    let Some(r) = recorders else { return };
    match outcome {
        Ok(()) => r.pool_checkout_wait.record(waited.as_secs_f64(), &[]),
        Err(sqlx::Error::PoolTimedOut) => r.pool_checkout_timeouts.add(1, &[]),
        Err(_) => {}
    }
}

/// The pool's connection gauges, read from the pool when collected.
pub fn observe_sqlx_pool(meter: &Meter, pool: sqlx::PgPool) {
    let max = pool.options().get_max_connections();
    meter
        .u64_observable_gauge("thunderforge.db.pool.connections")
        .with_unit("{connection}")
        .with_callback(move |o| {
            let idle = pool.num_idle() as u64;
            let in_use = u64::from(pool.size()).saturating_sub(idle);
            o.observe(idle, &[KeyValue::new("state", "idle")]);
            o.observe(in_use, &[KeyValue::new("state", "in_use")]);
        })
        .build();
    meter
        .u64_observable_gauge("thunderforge.db.pool.max_connections")
        .with_unit("{connection}")
        .with_callback(move |o| o.observe(u64::from(max), &[]))
        .build();
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::telemetry::instruments::testing::TestMeter;
    use std::time::Duration;
    use thunderforge_telemetry_policy::INSTRUMENTS;

    /// A pool that never connects: nothing is open, and the maximum is set.
    #[test]
    fn the_gauges_read_the_pool_state() {
        let m = TestMeter::new();
        let pool = sqlx::postgres::PgPoolOptions::new()
            .max_connections(3)
            .min_connections(0)
            .idle_timeout(None)
            .max_lifetime(None)
            .connect_lazy("postgres://nobody@127.0.0.1:1/nothing")
            .expect("a lazy pool");
        observe_sqlx_pool(&m.meter, pool);
        let seen = m.collect();
        assert_eq!(seen["thunderforge.db.pool.connections{state=in_use}"], 0.0);
        assert_eq!(seen["thunderforge.db.pool.connections{state=idle}"], 0.0);
        assert_eq!(seen["thunderforge.db.pool.max_connections"], 3.0);
    }

    #[test]
    fn a_sqlx_checkout_records_its_wait_and_a_timeout_counts() {
        let m = TestMeter::new();
        let r: &'static Recorders = Box::leak(Box::new(Recorders::new(&m.meter)));
        record_acquire_into(Some(r), Duration::from_millis(3), Ok(()));
        record_acquire_into(
            Some(r),
            Duration::from_secs(10),
            Err(&sqlx::Error::PoolTimedOut),
        );
        record_acquire_into(Some(r), Duration::ZERO, Err(&sqlx::Error::PoolClosed));
        let seen = m.collect();
        assert_eq!(seen["thunderforge.db.pool.checkout_wait"], 1.0);
        assert_eq!(seen["thunderforge.db.pool.checkout_timeouts"], 1.0);
    }

    #[test]
    fn the_gauge_units_are_the_policys() {
        for name in [
            "thunderforge.db.pool.connections",
            "thunderforge.db.pool.max_connections",
        ] {
            let (_, _, unit) = INSTRUMENTS
                .iter()
                .find(|(n, _, _)| *n == name)
                .expect("in the policy");
            assert_eq!(*unit, "{connection}", "{name}");
        }
    }
}
