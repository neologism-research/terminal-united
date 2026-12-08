//! Lightweight token-bucket and per-key window rate limiters.

use std::collections::HashMap;
use std::hash::Hash;
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// Single-owner token bucket (used inside room actors without locking).
#[derive(Debug, Clone)]
pub struct TokenBucket {
    capacity: f64,
    tokens: f64,
    refill_per_sec: f64,
    last_refill: Instant,
}

impl TokenBucket {
    pub fn new(capacity: u32, refill_per_sec: f64, now: Instant) -> Self {
        Self {
            capacity: f64::from(capacity),
            tokens: f64::from(capacity),
            refill_per_sec,
            last_refill: now,
        }
    }

    /// Consume 1 token if available, returning `true` if permitted.
    pub fn try_take(&mut self, now: Instant) -> bool {
        let elapsed = now
            .saturating_duration_since(self.last_refill)
            .as_secs_f64();
        if elapsed > 0.0 {
            self.tokens = (self.tokens + elapsed * self.refill_per_sec).min(self.capacity);
            self.last_refill = now;
        }
        if self.tokens >= 1.0 {
            self.tokens -= 1.0;
            true
        } else {
            false
        }
    }
}

/// Thread-safe per-key sliding-window limiter for HTTP / WebSocket endpoints.
#[derive(Debug)]
pub struct KeyedRateLimiter<K> {
    max_requests: usize,
    window: Duration,
    entries: Mutex<HashMap<K, Vec<Instant>>>,
}

impl<K: Eq + Hash> KeyedRateLimiter<K> {
    pub fn new(max_requests: usize, window: Duration) -> Self {
        Self {
            max_requests,
            window,
            entries: Mutex::new(HashMap::new()),
        }
    }

    /// Record an attempt for `key`; returns `true` if allowed.
    pub fn check(&self, key: K, now: Instant) -> bool {
        let Ok(mut map) = self.entries.lock() else {
            return true;
        };
        let timestamps = map.entry(key).or_default();
        timestamps.retain(|&t| now.saturating_duration_since(t) < self.window);
        if timestamps.len() >= self.max_requests {
            return false;
        }
        timestamps.push(now);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn token_bucket_caps_burst_and_refills_over_time() {
        let t0 = Instant::now();
        let mut bucket = TokenBucket::new(2, 2.0, t0);
        assert!(bucket.try_take(t0));
        assert!(bucket.try_take(t0));
        assert!(!bucket.try_take(t0));
        // After 0.5s at 2 tokens/sec, 1 token is available again.
        assert!(bucket.try_take(t0 + Duration::from_millis(500)));
    }

    #[test]
    fn keyed_rate_limiter_enforces_window_per_key() {
        let t0 = Instant::now();
        let limiter = KeyedRateLimiter::new(2, Duration::from_secs(60));
        assert!(limiter.check("127.0.0.1", t0));
        assert!(limiter.check("127.0.0.1", t0 + Duration::from_secs(1)));
        assert!(!limiter.check("127.0.0.1", t0 + Duration::from_secs(2)));
        // Different key is unaffected
        assert!(limiter.check("10.0.0.1", t0 + Duration::from_secs(2)));
        // After window passes, key is allowed again
        assert!(limiter.check("127.0.0.1", t0 + Duration::from_secs(61)));
    }
}
