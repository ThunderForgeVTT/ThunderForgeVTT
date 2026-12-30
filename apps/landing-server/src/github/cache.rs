//! What GitHub last said, kept so that a visitor rarely waits for it and never
//! sees it fail (research R6, data-model.md).
//!
//! Time is tokio's clock, which the tests move by hand.

use std::collections::HashMap;
use std::pin::Pin;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use axum::body::Bytes;
use tokio::sync::watch;
use tokio::time::Instant;

use super::{Failure, Key};

/// How long an answer is given without asking again.
const FRESH_FOR: Duration = Duration::from_mins(10);
/// How long an answer may stand in while GitHub fails.
const KEPT_FOR: Duration = Duration::from_hours(7 * 24);
/// How long a failure is remembered before asking again.
const RETRY_AFTER: Duration = Duration::from_mins(1);
/// All answers together. The oldest is dropped first.
const MOST_IN_ALL: usize = 20_000_000;

type Outcome = Result<Bytes, Failure>;
type Fetch = dyn Fn(Key) -> Pin<Box<dyn Future<Output = Outcome> + Send>> + Send + Sync;

/// Where an answer came from: the `X-Cache` header.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    /// Fetched for this request.
    Miss,
    /// Remembered: a fresh answer, or a failure under a minute old.
    Hit,
    /// Expired, with a refresh running.
    Updating,
    /// Expired, and the last refresh failed.
    Stale,
}

impl Source {
    pub fn as_str(self) -> &'static str {
        match self {
            Source::Miss => "MISS",
            Source::Hit => "HIT",
            Source::Updating => "UPDATING",
            Source::Stale => "STALE",
        }
    }
}

#[derive(Default)]
struct Entry {
    good: Option<Good>,
    failed: Option<(Failure, Instant)>,
    /// Set while a request runs; it ends with the outcome.
    refreshing: Option<watch::Receiver<Option<Outcome>>>,
}

struct Good {
    body: Bytes,
    fetched_at: Instant,
}

#[derive(Clone)]
pub struct Cache {
    entries: Arc<Mutex<HashMap<Key, Entry>>>,
    fetch: Arc<Fetch>,
}

impl Cache {
    pub fn new<F>(fetch: impl Fn(Key) -> F + Send + Sync + 'static) -> Self
    where
        F: Future<Output = Outcome> + Send + 'static,
    {
        Self {
            entries: Arc::default(),
            fetch: Arc::new(move |key| Box::pin(fetch(key))),
        }
    }

    /// The answer for `key`. Waits only when there is nothing to give.
    pub async fn get(&self, key: Key) -> (Outcome, Source) {
        let mut running = {
            let mut entries = self.lock();
            let entry = entries.entry(key).or_default();
            let now = Instant::now();

            if let Some(good) = &entry.good
                && now - good.fetched_at < KEPT_FOR
            {
                let body = Ok(good.body.clone());
                let source = if now - good.fetched_at < FRESH_FOR {
                    Source::Hit
                } else if entry.refreshing.is_some() {
                    Source::Updating
                } else if entry.recent_failure(now).is_some() {
                    Source::Stale
                } else {
                    entry.refreshing = Some(self.refresh(key));
                    Source::Updating
                };
                return (body, source);
            }

            entry.good = None;
            if let Some(running) = &entry.refreshing {
                running.clone()
            } else if let Some(failure) = entry.recent_failure(now) {
                return (Err(failure), Source::Hit);
            } else {
                entry.refreshing.insert(self.refresh(key)).clone()
            }
        };
        let outcome = match running.wait_for(Option::is_some).await {
            Ok(outcome) => outcome.clone().unwrap_or(Err(Failure::Failed)),
            // The server is stopping.
            Err(_) => Err(Failure::Failed),
        };
        (outcome, Source::Miss)
    }

    /// Asks GitHub in a task of its own, so that a visitor who leaves does not
    /// cancel what others wait for.
    fn refresh(&self, key: Key) -> watch::Receiver<Option<Outcome>> {
        let (tell, running) = watch::channel(None);
        let cache = self.clone();
        tokio::spawn(async move {
            let fetch = Arc::clone(&cache.fetch);
            // And in one more, so that a panic ends as a failure and `key` can
            // be asked for again.
            let outcome = tokio::spawn(async move { fetch(key).await })
                .await
                .unwrap_or(Err(Failure::Failed));
            cache.finish(key, &outcome);
            tell.send_replace(Some(outcome));
        });
        running
    }

    fn finish(&self, key: Key, outcome: &Outcome) {
        let mut entries = self.lock();
        let now = Instant::now();
        let entry = entries.entry(key).or_default();
        entry.refreshing = None;
        match outcome {
            Ok(body) => {
                entry.failed = None;
                entry.good = Some(Good {
                    body: body.clone(),
                    fetched_at: now,
                });
                drop_oldest(&mut entries);
            }
            Err(failure) => entry.failed = Some((*failure, now)),
        }
    }

    /// Nothing panics while holding the lock, and if it did, the entries would
    /// still be whole.
    fn lock(&self) -> MutexGuard<'_, HashMap<Key, Entry>> {
        self.entries.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl Entry {
    fn recent_failure(&self, now: Instant) -> Option<Failure> {
        self.failed
            .filter(|(_, at)| now - *at < RETRY_AFTER)
            .map(|(failure, _)| failure)
    }
}

fn drop_oldest(entries: &mut HashMap<Key, Entry>) {
    while entries
        .values()
        .filter_map(|e| Some(e.good.as_ref()?.body.len()))
        .sum::<usize>()
        > MOST_IN_ALL
    {
        let oldest = entries
            .values_mut()
            .filter(|e| e.good.is_some())
            .min_by_key(|e| e.good.as_ref().map(|good| good.fetched_at));
        let Some(oldest) = oldest else { return };
        oldest.good = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    use axum::http::StatusCode;
    use tokio::time::{advance, sleep};

    use crate::github::Page;

    const REFUSED: Failure = Failure::Refused(StatusCode::FORBIDDEN);
    const TAKES: Duration = Duration::from_secs(2);
    const MINUTE: Duration = Duration::from_mins(1);

    /// A GitHub that takes two seconds, says what it is told to, and counts.
    #[derive(Clone)]
    struct Fake {
        asked: Arc<AtomicUsize>,
        /// `None` panics.
        says: Arc<Mutex<Option<Outcome>>>,
    }

    impl Fake {
        fn new() -> (Self, Cache) {
            let fake = Self {
                asked: Arc::default(),
                says: Arc::new(Mutex::new(Some(Ok("one".into())))),
            };
            let asked = fake.clone();
            let cache = Cache::new(move |_| {
                let fake = asked.clone();
                async move {
                    fake.asked.fetch_add(1, Ordering::SeqCst);
                    sleep(TAKES).await;
                    let says = fake.says.lock().unwrap().clone();
                    says.expect("on purpose")
                }
            });
            (fake, cache)
        }

        fn says(&self, outcome: Outcome) {
            *self.says.lock().unwrap() = Some(outcome);
        }

        fn panics(&self) {
            *self.says.lock().unwrap() = None;
        }

        fn asked(&self) -> usize {
            self.asked.load(Ordering::SeqCst)
        }
    }

    /// Lets a refresh that has started come to its end.
    async fn settle() {
        sleep(TAKES * 2).await;
    }

    async fn get(cache: &Cache) -> (Outcome, Source) {
        cache.get(Key::Repository).await
    }

    fn page(n: usize) -> Key {
        Key::Stargazers(Page::parse(&n.to_string()).unwrap())
    }

    #[tokio::test(start_paused = true)]
    async fn the_first_visitor_waits_and_the_next_do_not_for_ten_minutes() {
        let (github, cache) = Fake::new();
        assert_eq!(get(&cache).await, (Ok("one".into()), Source::Miss));
        github.says(Ok("two".into()));
        advance(FRESH_FOR - Duration::from_secs(1)).await;

        let before = Instant::now();
        assert_eq!(get(&cache).await, (Ok("one".into()), Source::Hit));
        assert_eq!(before.elapsed(), Duration::ZERO);
        assert_eq!(github.asked(), 1);
    }

    #[tokio::test(start_paused = true)]
    async fn an_expired_answer_is_given_at_once_while_one_request_runs() {
        let (github, cache) = Fake::new();
        get(&cache).await.0.unwrap();
        github.says(Ok("two".into()));
        advance(FRESH_FOR).await;

        let before = Instant::now();
        for _ in 0..5 {
            assert_eq!(get(&cache).await, (Ok("one".into()), Source::Updating));
        }
        assert_eq!(before.elapsed(), Duration::ZERO);
        settle().await;
        assert_eq!(get(&cache).await, (Ok("two".into()), Source::Hit));
        assert_eq!(github.asked(), 2);
    }

    #[tokio::test(start_paused = true)]
    async fn a_failed_refresh_keeps_the_answer_and_is_retried_after_a_minute() {
        let (github, cache) = Fake::new();
        get(&cache).await.0.unwrap();
        github.says(Err(REFUSED));
        advance(FRESH_FOR).await;
        get(&cache).await.0.unwrap();
        settle().await;

        assert_eq!(get(&cache).await, (Ok("one".into()), Source::Stale));
        assert_eq!(github.asked(), 2);
        github.says(Ok("two".into()));
        advance(MINUTE).await;
        assert_eq!(get(&cache).await, (Ok("one".into()), Source::Updating));
        settle().await;
        assert_eq!(get(&cache).await, (Ok("two".into()), Source::Hit));
    }

    #[tokio::test(start_paused = true)]
    async fn with_nothing_to_give_a_failure_is_repeated_for_a_minute() {
        let (github, cache) = Fake::new();
        for failure in [REFUSED, Failure::Failed, Failure::TimedOut] {
            github.says(Err(failure));
            let asked = github.asked();
            assert_eq!(get(&cache).await, (Err(failure), Source::Miss));
            advance(MINUTE - Duration::from_secs(1)).await;
            assert_eq!(get(&cache).await, (Err(failure), Source::Hit));
            assert_eq!(github.asked(), asked + 1);
            advance(MINUTE).await;
        }
        github.says(Ok("one".into()));
        assert_eq!(get(&cache).await, (Ok("one".into()), Source::Miss));
    }

    /// SC-003.
    #[tokio::test(start_paused = true)]
    async fn a_day_without_github_shows_the_last_answer_throughout() {
        let (github, cache) = Fake::new();
        get(&cache).await.0.unwrap();
        advance(FRESH_FOR).await;
        for minute in 0..24 * 60 {
            match minute % 3 {
                0 => github.says(Err(Failure::Failed)),
                1 => github.says(Err(Failure::TimedOut)),
                _ => github.panics(),
            }
            let (answer, source) = get(&cache).await;
            assert_eq!(answer, Ok("one".into()), "minute {minute}");
            assert!(matches!(source, Source::Updating | Source::Stale));
            sleep(MINUTE).await;
        }
        assert!(github.asked() > 700, "it was not retried");
    }

    #[tokio::test(start_paused = true)]
    async fn after_seven_days_an_answer_is_too_old_to_give() {
        let (github, cache) = Fake::new();
        get(&cache).await.0.unwrap();
        github.says(Err(REFUSED));
        advance(KEPT_FOR - Duration::from_secs(1)).await;
        assert_eq!(get(&cache).await, (Ok("one".into()), Source::Updating));
        settle().await;
        // The refresh failed a moment ago, and that is all there is to say.
        assert_eq!(get(&cache).await, (Err(REFUSED), Source::Hit));

        github.says(Ok("two".into()));
        advance(MINUTE).await;
        assert_eq!(get(&cache).await, (Ok("two".into()), Source::Miss));
    }

    /// SC-004.
    #[tokio::test(start_paused = true)]
    async fn a_thousand_visitors_at_once_are_one_request() {
        let (github, cache) = Fake::new();
        let visitors: Vec<_> = (0..1000)
            .map(|_| {
                let cache = cache.clone();
                tokio::spawn(async move { get(&cache).await })
            })
            .collect();
        for visitor in visitors {
            assert_eq!(visitor.await.unwrap(), (Ok("one".into()), Source::Miss));
        }
        assert_eq!(github.asked(), 1);
    }

    #[tokio::test(start_paused = true)]
    async fn each_key_is_asked_for_by_itself() {
        let (github, cache) = Fake::new();
        for key in [Key::Repository, Key::Contributors, page(1), page(2)] {
            assert_eq!(cache.get(key).await.1, Source::Miss);
            assert_eq!(cache.get(key).await.1, Source::Hit);
        }
        assert_eq!(github.asked(), 4);
    }

    #[tokio::test(start_paused = true)]
    async fn a_visitor_who_leaves_cancels_nothing() {
        let (github, cache) = Fake::new();
        let left = tokio::time::timeout(TAKES / 2, get(&cache)).await;
        assert!(left.is_err());
        // The next one waits for the same request.
        assert_eq!(get(&cache).await, (Ok("one".into()), Source::Miss));
        assert_eq!(github.asked(), 1);
    }

    #[tokio::test(start_paused = true)]
    async fn a_panic_is_a_failure_and_the_key_can_be_asked_again() {
        let (github, cache) = Fake::new();
        github.panics();
        assert_eq!(get(&cache).await, (Err(Failure::Failed), Source::Miss));
        github.says(Ok("one".into()));
        advance(MINUTE).await;
        assert_eq!(get(&cache).await, (Ok("one".into()), Source::Miss));
    }

    #[tokio::test(start_paused = true)]
    async fn over_the_limit_the_oldest_answer_goes_first() {
        let (github, cache) = Fake::new();
        let one = MOST_IN_ALL / 10;
        github.says(Ok(vec![b' '; one].into()));
        for n in 1..=10 {
            cache.get(page(n)).await.0.unwrap();
        }
        // Exactly full: all are there.
        assert_eq!(cache.get(page(1)).await.1, Source::Hit);
        cache.get(page(11)).await.0.unwrap();
        for n in 2..=11 {
            assert_eq!(cache.get(page(n)).await.1, Source::Hit, "page {n}");
        }
        assert_eq!(cache.get(page(1)).await.1, Source::Miss);
        assert_eq!(cache.get(page(2)).await.1, Source::Miss);
    }
}
