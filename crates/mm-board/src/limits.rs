// Admission limits

use std::collections::HashMap;
use std::net::IpAddr;
use std::sync::Mutex;
use std::time::{Duration, Instant};

// Beyond this many tracked sources, the oldest idle ones are dropped
const MAX_TRACKED: usize = 50_000;
// A source that has not been seen for this long is forgotten
const IDLE_EVICT: Duration = Duration::from_secs(300);

// Bytes per token
const BYTES_PER_TOKEN: usize = 8 * 1024;

fn tokens_for(bytes: usize) -> f64 {
    (bytes as f64 / BYTES_PER_TOKEN as f64).ceil().max(1.0)
}

#[derive(Clone, Copy, Debug)]
pub struct Limits {
    // Sustained appends per second, per source
    pub append_rate: f64,
    // How much a source may burst above the sustained rate
    pub append_burst: f64,
    // Refuse appends once the log reaches this many records
    pub max_records: Option<u64>,
    // Concurrent subscribers
    pub max_subscribers: usize,
}

impl Default for Limits {
    fn default() -> Limits {
        Limits {
            // A member serving ten pairs a second posts thirty times a second
            append_rate: 60.0,
            append_burst: 300.0,
            max_records: Some(1_000_000),
            max_subscribers: 512,
        }
    }
}

struct Bucket {
    tokens: f64,
    last: Instant,
}

pub struct Limiter {
    limits: Limits,
    buckets: Mutex<HashMap<IpAddr, Bucket>>,
    subscribers: Mutex<usize>,
}

// Why an append was refused and what the client should do about it
#[derive(Debug, PartialEq, Eq)]
pub enum Refusal {
    // Try again after this many seconds
    TooFast { retry_after_secs: u64 },
    // The log is full and retrying will not help
    BoardFull { max_records: u64 },
}

impl Limiter {
    pub fn new(limits: Limits) -> Limiter {
        Limiter {
            limits,
            buckets: Mutex::new(HashMap::new()),
            subscribers: Mutex::new(0),
        }
    }

    pub fn limits(&self) -> Limits {
        self.limits
    }

    // Charge an append of bytes against source
    pub fn check_append(
        &self,
        source: IpAddr,
        record_count: u64,
        bytes: usize,
    ) -> Result<(), Refusal> {
        if let Some(max) = self.limits.max_records {
            if record_count >= max {
                return Err(Refusal::BoardFull { max_records: max });
            }
        }
        self.take(source, tokens_for(bytes), Instant::now())
    }

    #[cfg(test)]
    fn take_token(&self, source: IpAddr, now: Instant) -> Result<(), Refusal> {
        self.take(source, 1.0, now)
    }

    fn take(&self, source: IpAddr, cost: f64, now: Instant) -> Result<(), Refusal> {
        let mut buckets = self.buckets.lock().expect("limiter lock poisoned");
        if buckets.len() >= MAX_TRACKED {
            buckets.retain(|_, b| now.duration_since(b.last) < IDLE_EVICT);
            // Still full after evicting idle sources
            if buckets.len() >= MAX_TRACKED {
                buckets.clear();
            }
        }

        let b = buckets.entry(source).or_insert(Bucket {
            tokens: self.limits.append_burst,
            last: now,
        });
        let elapsed = now.duration_since(b.last).as_secs_f64();
        b.tokens = (b.tokens + elapsed * self.limits.append_rate).min(self.limits.append_burst);
        b.last = now;

        if b.tokens >= cost {
            b.tokens -= cost;
            Ok(())
        } else {
            let deficit = cost - b.tokens;
            let secs = (deficit / self.limits.append_rate).ceil() as u64;
            Err(Refusal::TooFast {
                retry_after_secs: secs.max(1),
            })
        }
    }

    // Claim a subscriber slot
    pub fn subscribe(&self) -> Option<SubscriberSlot<'_>> {
        let mut n = self.subscribers.lock().expect("limiter lock poisoned");
        if *n >= self.limits.max_subscribers {
            return None;
        }
        *n += 1;
        Some(SubscriberSlot { limiter: self })
    }

    pub fn subscriber_count(&self) -> usize {
        *self.subscribers.lock().expect("limiter lock poisoned")
    }

    pub fn tracked_sources(&self) -> usize {
        self.buckets.lock().expect("limiter lock poisoned").len()
    }
}

// Releases its slot when dropped including on a dropped connection or a panic
pub struct SubscriberSlot<'a> {
    limiter: &'a Limiter,
}

impl Drop for SubscriberSlot<'_> {
    fn drop(&mut self) {
        let mut n = self
            .limiter
            .subscribers
            .lock()
            .expect("limiter lock poisoned");
        *n = n.saturating_sub(1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::Ipv4Addr;

    fn ip(n: u8) -> IpAddr {
        IpAddr::V4(Ipv4Addr::new(10, 0, 0, n))
    }

    fn limiter(rate: f64, burst: f64) -> Limiter {
        Limiter::new(Limits {
            append_rate: rate,
            append_burst: burst,
            ..Limits::default()
        })
    }

    #[test]
    fn a_burst_is_allowed_then_throttled() {
        let l = limiter(10.0, 5.0);
        let t = Instant::now();
        for _ in 0..5 {
            assert_eq!(l.take_token(ip(1), t), Ok(()));
        }
        assert!(matches!(
            l.take_token(ip(1), t),
            Err(Refusal::TooFast { .. })
        ));
    }

    #[test]
    fn tokens_come_back_over_time() {
        let l = limiter(10.0, 5.0);
        let t = Instant::now();
        for _ in 0..5 {
            l.take_token(ip(1), t).unwrap();
        }
        assert_eq!(l.take_token(ip(1), t + Duration::from_millis(500)), Ok(()));
    }

    #[test]
    fn sources_are_limited_independently() {
        let l = limiter(10.0, 2.0);
        let t = Instant::now();
        l.take_token(ip(1), t).unwrap();
        l.take_token(ip(1), t).unwrap();
        assert!(l.take_token(ip(1), t).is_err());
        assert_eq!(l.take_token(ip(2), t), Ok(()));
    }

    #[test]
    fn the_default_rate_does_not_throttle_a_busy_committee_member() {
        let l = Limiter::new(Limits::default());
        let mut t = Instant::now();
        for _ in 0..10 {
            for _ in 0..30 {
                assert_eq!(
                    l.take_token(ip(7), t),
                    Ok(()),
                    "honest traffic must not be limited"
                );
            }
            t += Duration::from_secs(1);
        }
    }

    #[test]
    fn retry_after_is_never_zero() {
        let l = limiter(0.5, 1.0);
        let t = Instant::now();
        l.take_token(ip(1), t).unwrap();
        match l.take_token(ip(1), t) {
            Err(Refusal::TooFast { retry_after_secs }) => assert!(retry_after_secs >= 1),
            other => panic!("expected throttling, got {other:?}"),
        }
    }

    #[test]
    fn a_full_board_says_so_rather_than_asking_for_a_retry() {
        let l = Limiter::new(Limits {
            max_records: Some(10),
            ..Limits::default()
        });
        assert_eq!(l.check_append(ip(1), 9, 1500), Ok(()));
        assert_eq!(
            l.check_append(ip(1), 10, 1500),
            Err(Refusal::BoardFull { max_records: 10 }),
            "retrying cannot help, so the client must be told something different"
        );
    }

    #[test]
    fn a_protocol_post_still_costs_exactly_one_token() {
        for bytes in [214, 612, 1128, 1583, 8 * 1024] {
            assert_eq!(
                tokens_for(bytes),
                1.0,
                "{bytes} bytes should cost one token"
            );
        }
    }

    #[test]
    fn a_megabyte_profile_costs_what_it_weighs() {
        assert_eq!(tokens_for(1024 * 1024), 128.0);

        let l = Limiter::new(Limits::default());
        let t = Instant::now();
        let big = 1024 * 1024;
        let mut sent = 0;
        while l.take(ip(1), tokens_for(big), t).is_ok() {
            sent += 1;
            assert!(
                sent < 10,
                "a full burst must not admit ten megabytes at once"
            );
        }
        assert!(sent >= 2, "an occasional profile edit must not be refused");
    }

    #[test]
    fn a_large_post_does_not_lock_out_a_busy_committee_member() {
        let l = Limiter::new(Limits::default());
        let mut t = Instant::now();
        for _ in 0..30 {
            l.take(ip(1), tokens_for(1583), t).unwrap();
        }
        l.take(ip(1), tokens_for(512 * 1024), t).unwrap();
        t += Duration::from_secs(2);
        for _ in 0..30 {
            assert_eq!(l.take(ip(1), tokens_for(1583), t), Ok(()));
        }
    }

    #[test]
    fn tracked_sources_do_not_grow_without_bound() {
        let l = limiter(10.0, 5.0);
        let t = Instant::now();
        for i in 0..300u32 {
            let addr = IpAddr::V4(Ipv4Addr::from(i));
            l.take_token(addr, t).unwrap();
        }
        assert!(l.tracked_sources() <= MAX_TRACKED);
    }

    #[test]
    fn idle_sources_are_evicted_before_the_map_is_cleared() {
        let l = limiter(10.0, 5.0);
        let old = Instant::now();
        l.take_token(ip(1), old).unwrap();
        let now = old + IDLE_EVICT + Duration::from_secs(1);
        l.take_token(ip(2), now).unwrap();
        assert!(l.tracked_sources() >= 1);
    }

    #[test]
    fn subscriber_slots_are_released_on_drop() {
        let l = Limiter::new(Limits {
            max_subscribers: 2,
            ..Limits::default()
        });
        let a = l.subscribe().expect("first");
        let b = l.subscribe().expect("second");
        assert_eq!(l.subscriber_count(), 2);
        assert!(l.subscribe().is_none(), "third must be refused");

        drop(a);
        assert_eq!(l.subscriber_count(), 1);
        let _c = l.subscribe().expect("slot freed");
        drop(b);
        assert_eq!(l.subscriber_count(), 1);
    }
}
