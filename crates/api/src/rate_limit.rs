//! Rate limiting with GCRA (the generic cell rate algorithm).
//!
//! GCRA is a token bucket that stores one timestamp per key instead of a
//! count and a refill time: the *theoretical arrival time* (TAT), when the
//! bucket would be empty again if requests kept coming at the sustained
//! rate. A request is allowed if, after adding its cost, the TAT is no
//! further ahead of now than the burst allows. Memory is one `Instant` per
//! active key, and idle keys are swept away.
//!
//! Limits are kept in memory: Althing runs as one process, so there's one
//! place to count, and a restart only forgives.

use std::{
    collections::HashMap,
    net::{IpAddr, SocketAddr},
    sync::Mutex,
    time::{Duration, Instant},
};

use axum::{
    extract::{ConnectInfo, FromRequestParts},
    http::request::Parts,
};

use crate::{ApiError, AppState};

/// `burst` requests at once, refilling one every `period`.
#[derive(Debug, Clone, Copy)]
pub struct Quota {
    pub burst: u32,
    pub period: Duration,
}

impl Quota {
    #[must_use]
    pub const fn new(burst: u32, period: Duration) -> Self {
        Self { burst, period }
    }

    /// Effectively no limit (for tests that make many requests).
    #[must_use]
    pub const fn unlimited() -> Self {
        Self::new(u32::MAX, Duration::from_nanos(1))
    }
}

/// Every limit the API enforces.
#[derive(Debug, Clone, Copy)]
pub struct RateLimits {
    /// Log-in attempts from one IP address (any account).
    pub login_per_ip: Quota,
    /// Failed log-ins at one account from one IP address. Only failures
    /// count, and a successful log-in clears them, so someone else guessing
    /// from their own address can't lock the owner out.
    pub login_per_account: Quota,
    /// Accounts created from one IP address.
    pub signup_per_ip: Quota,
    /// Posts, threads and stories by one account.
    pub posts_per_user: Quota,
    /// Messages sent by one account.
    pub messages_per_user: Quota,
    /// Link previews fetched for one account's composer.
    pub previews_per_user: Quota,
}

impl Default for RateLimits {
    fn default() -> Self {
        const MINUTE: Duration = Duration::from_secs(60);
        Self {
            login_per_ip: Quota::new(20, Duration::from_secs(30)),
            login_per_account: Quota::new(10, MINUTE),
            signup_per_ip: Quota::new(5, 10 * MINUTE),
            posts_per_user: Quota::new(20, Duration::from_secs(15)),
            messages_per_user: Quota::new(40, Duration::from_secs(2)),
            previews_per_user: Quota::new(30, Duration::from_secs(5)),
        }
    }
}

impl RateLimits {
    /// No limits (tests that sign up dozens of users from "one address").
    #[must_use]
    pub const fn unlimited() -> Self {
        let none = Quota::unlimited();
        Self {
            login_per_ip: none,
            login_per_account: none,
            signup_per_ip: none,
            posts_per_user: none,
            messages_per_user: none,
            previews_per_user: none,
        }
    }
}

/// Keys swept when the table grows past this.
const SWEEP_AT: usize = 10_000;

/// One limit, applied per key (an IP address, a user ID...).
pub struct Limiter {
    quota: Quota,
    /// Each key's theoretical arrival time.
    tats: Mutex<HashMap<String, Instant>>,
}

impl Limiter {
    #[must_use]
    pub fn new(quota: Quota) -> Self {
        Self {
            quota,
            tats: Mutex::new(HashMap::new()),
        }
    }

    /// Counts one request for `key`. `Err` carries how long until it would
    /// be allowed.
    pub fn check(&self, key: &str) -> Result<(), Duration> {
        self.check_at(key, Instant::now())
    }

    /// Whether one more request for `key` would be allowed, without
    /// counting it.
    pub fn peek(&self, key: &str) -> Result<(), Duration> {
        let now = Instant::now();
        let Quota { burst, period } = self.quota;
        let tolerance = period.saturating_mul(burst);
        let Ok(tats) = self.tats.lock() else {
            return Ok(());
        };
        let next = tats.get(key).copied().unwrap_or(now).max(now) + period;
        let ahead = next - now;
        if ahead > tolerance {
            Err(ahead - tolerance)
        } else {
            Ok(())
        }
    }

    /// Forgets `key`: its next request starts with a full bucket.
    pub fn forget(&self, key: &str) {
        if let Ok(mut tats) = self.tats.lock() {
            tats.remove(key);
        }
    }

    fn check_at(&self, key: &str, now: Instant) -> Result<(), Duration> {
        let Quota { burst, period } = self.quota;
        // How far ahead of now the TAT may run: the whole bucket.
        let tolerance = period.saturating_mul(burst);
        let Ok(mut tats) = self.tats.lock() else {
            return Ok(()); // a poisoned lock shouldn't take the API down
        };
        let tat = tats.get(key).copied().unwrap_or(now).max(now);
        let next = tat + period;
        let ahead = next - now;
        if ahead > tolerance {
            return Err(ahead - tolerance);
        }
        if tats.len() >= SWEEP_AT {
            // A key whose TAT has passed has a full bucket: forget it.
            tats.retain(|_, tat| *tat > now);
        }
        tats.insert(key.to_owned(), next);
        Ok(())
    }
}

/// The API's limiters, one per [`RateLimits`] field.
pub struct Limiters {
    pub login_per_ip: Limiter,
    pub login_per_account: Limiter,
    pub signup_per_ip: Limiter,
    pub posts_per_user: Limiter,
    pub messages_per_user: Limiter,
    pub previews_per_user: Limiter,
}

impl Limiters {
    #[must_use]
    pub fn new(limits: &RateLimits) -> Self {
        Self {
            login_per_ip: Limiter::new(limits.login_per_ip),
            login_per_account: Limiter::new(limits.login_per_account),
            signup_per_ip: Limiter::new(limits.signup_per_ip),
            posts_per_user: Limiter::new(limits.posts_per_user),
            messages_per_user: Limiter::new(limits.messages_per_user),
            previews_per_user: Limiter::new(limits.previews_per_user),
        }
    }
}

impl Limiter {
    /// [`Limiter::check`] as an API error.
    pub fn hit(&self, key: &str) -> Result<(), ApiError> {
        self.check(key)
            .map_err(|retry_after| ApiError::RateLimited { retry_after })
    }

    /// [`Limiter::peek`] as an API error.
    pub fn ensure(&self, key: &str) -> Result<(), ApiError> {
        self.peek(key)
            .map_err(|retry_after| ApiError::RateLimited { retry_after })
    }
}

/// Where a request came from, for per-address limits.
///
/// The TCP peer address, or with `trust_proxy` the address a reverse proxy
/// put last in `X-Forwarded-For` (the one it saw; earlier entries are
/// whatever the client claimed). IPv6 clients usually own a whole /64, so
/// they're grouped by it. Unknown (in-process tests) is one shared key.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClientIp(pub String);

impl FromRequestParts<AppState> for ClientIp {
    type Rejection = std::convert::Infallible;

    async fn from_request_parts(
        parts: &mut Parts,
        state: &AppState,
    ) -> Result<Self, Self::Rejection> {
        let forwarded = state
            .config()
            .trust_proxy
            .then(|| {
                parts
                    .headers
                    .get("x-forwarded-for")?
                    .to_str()
                    .ok()?
                    .rsplit(',')
                    .next()?
                    .trim()
                    .parse::<IpAddr>()
                    .ok()
            })
            .flatten();
        let peer = parts
            .extensions
            .get::<ConnectInfo<SocketAddr>>()
            .map(|ConnectInfo(addr)| addr.ip());
        Ok(Self(
            forwarded
                .or(peer)
                .map_or_else(|| "unknown".to_owned(), key_for),
        ))
    }
}

/// The limiting key for an address: itself for IPv4, its /64 for IPv6.
fn key_for(ip: IpAddr) -> String {
    match ip {
        IpAddr::V4(v4) => v4.to_string(),
        IpAddr::V6(v6) => match v6.to_ipv4_mapped() {
            Some(v4) => v4.to_string(),
            None => {
                let s = v6.segments();
                format!("{:x}:{:x}:{:x}:{:x}::/64", s[0], s[1], s[2], s[3])
            }
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn allows_a_burst_then_refills_at_the_rate() {
        let limiter = Limiter::new(Quota::new(3, Duration::from_secs(10)));
        let start = Instant::now();
        for _ in 0..3 {
            assert!(limiter.check_at("ip", start).is_ok());
        }
        let wait = limiter.check_at("ip", start).expect_err("burst used up");
        assert_eq!(wait, Duration::from_secs(10));

        // One token back after one period, not more.
        let later = start + Duration::from_secs(10);
        assert!(limiter.check_at("ip", later).is_ok());
        assert!(limiter.check_at("ip", later).is_err());

        // Keys are independent.
        assert!(limiter.check_at("other", start).is_ok());

        // After a long pause the whole burst is back.
        let much_later = start + Duration::from_secs(600);
        for _ in 0..3 {
            assert!(limiter.check_at("ip", much_later).is_ok());
        }
    }

    #[test]
    fn rejected_requests_dont_extend_the_wait() {
        let limiter = Limiter::new(Quota::new(1, Duration::from_secs(5)));
        let start = Instant::now();
        assert!(limiter.check_at("k", start).is_ok());
        for _ in 0..10 {
            assert_eq!(limiter.check_at("k", start), Err(Duration::from_secs(5)));
        }
        assert!(
            limiter
                .check_at("k", start + Duration::from_secs(5))
                .is_ok()
        );
    }

    #[test]
    fn groups_ipv6_by_slash_64() {
        let a: IpAddr = "2001:db8:1:2:aaaa::1".parse().expect("ip");
        let b: IpAddr = "2001:db8:1:2:bbbb::9".parse().expect("ip");
        let mapped: IpAddr = "::ffff:203.0.113.7".parse().expect("ip");
        assert_eq!(key_for(a), key_for(b));
        assert_eq!(key_for(a), "2001:db8:1:2::/64");
        assert_eq!(key_for(mapped), "203.0.113.7");
    }
}
