//! Short-lived grants proving access to the originating host account.

use chrono::{DateTime, Duration as ChronoDuration, Utc};
use parking_lot::Mutex;
use sha2::{Digest, Sha256};
use std::{collections::HashMap, time::Duration};
use uuid::Uuid;

const CODE_LIFETIME: Duration = Duration::from_secs(120);
const SESSION_LIFETIME: Duration = Duration::from_secs(15 * 60);

struct State {
    codes: HashMap<String, std::time::Instant>,
    sessions: HashMap<String, std::time::Instant>,
}

/// Issues one-use codes locally and exchanges them for short-lived owner tokens.
/// Both code and session state stay in memory and disappear when the daemon exits.
pub(crate) struct OwnerAccess {
    state: Mutex<State>,
    code_lifetime: Duration,
    session_lifetime: Duration,
}

pub(crate) struct OwnerCode {
    pub code: String,
    pub expires_at: DateTime<Utc>,
}

pub(crate) struct OwnerSession {
    pub access_token: String,
    pub expires_at: DateTime<Utc>,
}

impl OwnerAccess {
    pub fn new() -> Self {
        Self::with_lifetimes(CODE_LIFETIME, SESSION_LIFETIME)
    }

    fn with_lifetimes(code_lifetime: Duration, session_lifetime: Duration) -> Self {
        Self {
            state: Mutex::new(State {
                codes: HashMap::new(),
                sessions: HashMap::new(),
            }),
            code_lifetime,
            session_lifetime,
        }
    }

    pub fn issue_code(&self) -> OwnerCode {
        let now = std::time::Instant::now();
        let expires = now + self.code_lifetime;
        let mut state = self.state.lock();
        prune(&mut state, now);

        let code = loop {
            let candidate = Uuid::new_v4().simple().to_string();
            if !state.codes.contains_key(&digest(&candidate)) {
                break candidate;
            }
        };
        state.codes.insert(digest(&code), expires);

        OwnerCode {
            code,
            expires_at: utc_expiry(self.code_lifetime),
        }
    }

    /// Exchange a host-issued code once. The returned bearer token is scoped to
    /// owner settings and must never be persisted with an employee session.
    pub fn exchange(&self, code: &str) -> Option<OwnerSession> {
        let now = std::time::Instant::now();
        let mut state = self.state.lock();
        prune(&mut state, now);
        if code.trim().is_empty() || state.codes.remove(&digest(code.trim())).is_none() {
            return None;
        }

        let access_token = Uuid::new_v4().simple().to_string();
        state
            .sessions
            .insert(digest(&access_token), now + self.session_lifetime);
        Some(OwnerSession {
            access_token,
            expires_at: utc_expiry(self.session_lifetime),
        })
    }

    /// Return the opaque flow owner identity if a settings token is still live.
    pub fn authenticate(&self, access_token: &str) -> Option<String> {
        let now = std::time::Instant::now();
        let mut state = self.state.lock();
        prune(&mut state, now);
        let key = digest(access_token.trim());
        state.sessions.contains_key(&key).then_some(key)
    }

    pub fn revoke(&self, access_token: &str) -> bool {
        let mut state = self.state.lock();
        state
            .sessions
            .remove(&digest(access_token.trim()))
            .is_some()
    }
}

fn digest(secret: &str) -> String {
    hex::encode(Sha256::digest(secret.as_bytes()))
}

fn prune(state: &mut State, now: std::time::Instant) {
    state.codes.retain(|_, expiry| *expiry > now);
    state.sessions.retain(|_, expiry| *expiry > now);
}

fn utc_expiry(lifetime: Duration) -> DateTime<Utc> {
    let seconds = i64::try_from(lifetime.as_secs()).unwrap_or(i64::MAX);
    Utc::now() + ChronoDuration::seconds(seconds)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn owner_code_is_single_use_and_issues_a_revocable_scoped_session() {
        let access = OwnerAccess::new();
        let grant = access.issue_code();

        let session = access
            .exchange(&grant.code)
            .expect("code should exchange once");
        assert_ne!(session.access_token, grant.code);
        assert!(access.exchange(&grant.code).is_none());

        let principal = access
            .authenticate(&session.access_token)
            .expect("issued token should authenticate");
        assert!(!principal.is_empty());
        assert!(access.revoke(&session.access_token));
        assert!(access.authenticate(&session.access_token).is_none());
    }

    #[test]
    fn expired_owner_code_cannot_be_exchanged() {
        let access = OwnerAccess::with_lifetimes(Duration::ZERO, Duration::from_secs(60));
        let grant = access.issue_code();

        assert!(access.exchange(&grant.code).is_none());
    }

    #[test]
    fn expired_owner_session_cannot_authenticate() {
        let access = OwnerAccess::with_lifetimes(Duration::from_secs(60), Duration::ZERO);
        let grant = access.issue_code();
        let session = access.exchange(&grant.code).expect("code should exchange");

        assert!(access.authenticate(&session.access_token).is_none());
    }
}
