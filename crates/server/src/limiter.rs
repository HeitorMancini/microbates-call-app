//! In-memory, per-key (IP) rate limiting for auth endpoints.
//!
//! Each `(key, Rule)` pair gets its own fixed window: the first `check` in a window starts
//! it, subsequent calls within the window increment the count, and the window resets once
//! it elapses. Every call also evicts any `(key, Rule)` entry whose window has elapsed
//! (across all keys, not just the one being checked), so the map cannot grow unbounded as
//! long as `check` keeps being called.

use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// A rate-limited action. Each variant carries its own limit and window.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Rule {
    /// A failed login or a failed registration attempt.
    LoginOrRegisterFailure,
    /// Any registration attempt (successful or not), capping signup volume per IP.
    RegisterAttempt,
    EmailVerificationSend,
    EmailVerificationAttempt,
    /// A username lookup (invite-by-username), capping enumeration of valid usernames.
    UsernameLookup,
    /// An avatar upload (`PUT /me/avatar`), keyed by the caller's user id rather than IP
    /// (an authenticated endpoint, so the user id is the meaningful identity to limit).
    AvatarUpload,
    /// A `GET /presence` aggregate request, keyed by the caller's user id.
    Presence,
    /// Sending a message (`POST /rodas/{id}/messages`), keyed by the caller's user id.
    SendMessage,
}

impl Rule {
    fn limit(self) -> u32 {
        match self {
            Rule::LoginOrRegisterFailure => 10,
            Rule::RegisterAttempt => 5,
            Rule::EmailVerificationSend => 10,
            Rule::EmailVerificationAttempt => 30,
            Rule::UsernameLookup => 30,
            Rule::AvatarUpload => 10,
            Rule::Presence => 60,
            Rule::SendMessage => 30,
        }
    }

    fn window(self) -> Duration {
        match self {
            Rule::LoginOrRegisterFailure => Duration::from_secs(15 * 60),
            Rule::RegisterAttempt => Duration::from_secs(60 * 60),
            Rule::EmailVerificationSend => Duration::from_secs(60 * 60),
            Rule::EmailVerificationAttempt => Duration::from_secs(60),
            Rule::UsernameLookup => Duration::from_secs(60),
            Rule::AvatarUpload => Duration::from_secs(60 * 60),
            Rule::Presence => Duration::from_secs(60),
            Rule::SendMessage => Duration::from_secs(60),
        }
    }
}

struct Window {
    count: u32,
    started_at: Instant,
}

#[derive(Default)]
pub struct Limiter {
    windows: Mutex<HashMap<(String, Rule), Window>>,
}

impl Limiter {
    pub fn new() -> Self {
        Self::default()
    }

    /// Reports whether `key` has already used up `rule`'s limit in the current window,
    /// without recording an occurrence.
    pub fn is_blocked(&self, key: &str, rule: Rule) -> bool {
        let windows = self.windows.lock().unwrap_or_else(|e| e.into_inner());
        windows
            .get(&(key.to_owned(), rule))
            .is_some_and(|w| w.started_at.elapsed() < rule.window() && w.count >= rule.limit())
    }

    /// Records one occurrence of `rule` for `key` and reports whether it is still within
    /// the limit (`true`) or the limit has just been exceeded (`false`).
    pub fn check(&self, key: &str, rule: Rule) -> bool {
        let mut windows = self.windows.lock().unwrap_or_else(|e| e.into_inner());
        let now = Instant::now();

        // Bound memory use: drop any window (for any key/rule) that has already elapsed.
        windows.retain(|(_, r), w| now.duration_since(w.started_at) < r.window());

        let entry = windows
            .entry((key.to_owned(), rule))
            .or_insert_with(|| Window {
                count: 0,
                started_at: now,
            });
        if now.duration_since(entry.started_at) >= rule.window() {
            entry.count = 0;
            entry.started_at = now;
        }
        entry.count += 1;
        entry.count <= rule.limit()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn allows_up_to_the_limit_then_blocks() {
        let limiter = Limiter::new();
        for _ in 0..10 {
            assert!(limiter.check("1.2.3.4", Rule::LoginOrRegisterFailure));
        }
        assert!(!limiter.check("1.2.3.4", Rule::LoginOrRegisterFailure));
    }

    #[test]
    fn keys_and_rules_are_independent() {
        let limiter = Limiter::new();
        for _ in 0..10 {
            assert!(limiter.check("1.2.3.4", Rule::LoginOrRegisterFailure));
        }
        assert!(limiter.check("5.6.7.8", Rule::LoginOrRegisterFailure));
        assert!(limiter.check("1.2.3.4", Rule::RegisterAttempt));
    }

    #[test]
    fn username_lookup_limit_is_thirty_per_minute() {
        let limiter = Limiter::new();
        for _ in 0..30 {
            assert!(limiter.check("7.7.7.7", Rule::UsernameLookup));
        }
        assert!(!limiter.check("7.7.7.7", Rule::UsernameLookup));
    }

    #[test]
    fn register_attempt_limit_is_five_per_hour() {
        let limiter = Limiter::new();
        for _ in 0..5 {
            assert!(limiter.check("9.9.9.9", Rule::RegisterAttempt));
        }
        assert!(!limiter.check("9.9.9.9", Rule::RegisterAttempt));
    }

    #[test]
    fn avatar_upload_limit_is_ten_per_hour() {
        let limiter = Limiter::new();
        for _ in 0..10 {
            assert!(limiter.check("user-1", Rule::AvatarUpload));
        }
        assert!(!limiter.check("user-1", Rule::AvatarUpload));
    }

    #[test]
    fn presence_limit_is_sixty_per_minute() {
        let limiter = Limiter::new();
        for _ in 0..60 {
            assert!(limiter.check("user-1", Rule::Presence));
        }
        assert!(!limiter.check("user-1", Rule::Presence));
    }

    #[test]
    fn send_message_limit_is_thirty_per_minute() {
        let limiter = Limiter::new();
        for _ in 0..30 {
            assert!(limiter.check("user-1", Rule::SendMessage));
        }
        assert!(!limiter.check("user-1", Rule::SendMessage));
    }

    #[test]
    fn map_does_not_grow_unbounded_across_many_keys() {
        let limiter = Limiter::new();
        for i in 0..1000 {
            limiter.check(&format!("10.0.0.{i}"), Rule::LoginOrRegisterFailure);
        }
        // Entries are only evicted once their window elapses; this just verifies `check`
        // keeps working at scale rather than panicking or leaking across keys.
        assert!(limiter.check("10.0.0.1", Rule::LoginOrRegisterFailure));
    }
}
