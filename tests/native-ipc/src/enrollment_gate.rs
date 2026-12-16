#[cfg(test)]
use std::{
    io,
    sync::{Barrier, mpsc},
    thread,
    time::Duration,
};
use std::{
    sync::{Mutex, MutexGuard},
    time::Instant,
};

pub(super) struct Approval {
    expires: Instant,
    state: Mutex<State>,
}

enum State {
    Unreviewed,
    Reviewed {
        leaf: String,
        issuer: String,
        approved: bool,
    },
    Active,
    Revoked,
}

impl Approval {
    pub(super) fn new(expires: Instant) -> Self {
        Self {
            expires,
            state: Mutex::new(State::Unreviewed),
        }
    }

    pub(super) fn review(&self, leaf: &str, issuer: &str, now: impl FnOnce() -> Instant) -> bool {
        let Some(mut state) = self.lock_live(now) else {
            return false;
        };
        if !matches!(*state, State::Unreviewed | State::Reviewed { .. }) {
            return false;
        }
        *state = State::Reviewed {
            leaf: leaf.to_owned(),
            issuer: issuer.to_owned(),
            approved: false,
        };
        true
    }

    pub(super) fn approve(&self, leaf: &str, issuer: &str, now: impl FnOnce() -> Instant) -> bool {
        let Some(mut state) = self.lock_live(now) else {
            return false;
        };
        match &mut *state {
            State::Reviewed {
                leaf: reviewed_leaf,
                issuer: reviewed_issuer,
                approved,
            } if reviewed_leaf == leaf && reviewed_issuer == issuer => {
                *approved = true;
                true
            }
            _ => false,
        }
    }

    pub(super) fn consume(&self, leaf: &str, issuer: &str, now: impl FnOnce() -> Instant) -> bool {
        let Some(mut state) = self.lock_live(now) else {
            return false;
        };
        match &*state {
            State::Reviewed {
                leaf: reviewed_leaf,
                issuer: reviewed_issuer,
                approved: true,
            } if reviewed_leaf == leaf && reviewed_issuer == issuer => {
                *state = State::Active;
                true
            }
            _ => false,
        }
    }

    pub(super) fn revoke(&self) {
        if let Ok(mut state) = self.state.lock() {
            *state = State::Revoked;
        }
    }

    pub(super) fn active(&self, now: impl FnOnce() -> Instant) -> bool {
        self.lock_live(now)
            .is_some_and(|state| matches!(*state, State::Active))
    }

    pub(super) fn while_active<T>(&self, publish: impl FnOnce() -> T) -> Option<T> {
        let state = self.lock_live(Instant::now)?;
        if matches!(*state, State::Active) {
            Some(publish())
        } else {
            None
        }
    }

    fn lock_live(&self, now: impl FnOnce() -> Instant) -> Option<MutexGuard<'_, State>> {
        let mut state = self.state.lock().ok()?;
        // An observed expiry also invalidates operations already waiting on the lock.
        if now() >= self.expires {
            *state = State::Revoked;
            return None;
        }
        Some(state)
    }
}

#[cfg(test)]
pub(super) fn checks() -> io::Result<()> {
    let start = Instant::now();
    let expires = start + Duration::from_secs(1);
    let now = || start;
    let at_expiry = || expires;

    let pending = Approval::new(expires);
    assert!(!pending.active(now));
    assert!(!pending.approve("leaf", "issuer", now));
    assert!(!pending.consume("leaf", "issuer", now));
    assert!(pending.review("old leaf", "old issuer", now));
    assert!(!pending.consume("old leaf", "old issuer", now));
    assert!(pending.approve("old leaf", "old issuer", now));
    assert!(pending.review("leaf", "issuer", now));
    assert!(!pending.approve("old leaf", "issuer", now));
    assert!(!pending.approve("leaf", "old issuer", now));
    assert!(!pending.consume("leaf", "issuer", now));
    assert!(pending.approve("leaf", "issuer", now));
    assert!(!pending.active(now));
    assert!(!pending.consume("old leaf", "issuer", now));
    assert!(!pending.consume("leaf", "old issuer", now));

    let start = Barrier::new(2);
    thread::scope(|scope| {
        let run = || {
            start.wait();
            pending.consume("leaf", "issuer", now)
        };
        let first = scope.spawn(run);
        let second = scope.spawn(run);
        assert_ne!(first.join().unwrap(), second.join().unwrap());
    });
    assert!(pending.active(now));
    assert!(!pending.review("new leaf", "new issuer", now));
    pending.revoke();
    assert!(!pending.active(now));
    assert!(!pending.consume("leaf", "issuer", now));

    let cancelled = Approval::new(expires);
    assert!(cancelled.review("leaf", "issuer", now));
    assert!(cancelled.approve("leaf", "issuer", now));
    thread::scope(|scope| {
        let (ready, started) = mpsc::channel();
        let (finish, resume) = mpsc::channel();
        let cancelled = &cancelled;
        let handshake = scope.spawn(move || {
            ready.send(()).unwrap();
            resume.recv().unwrap();
            cancelled.consume("leaf", "issuer", now)
        });
        started.recv().unwrap();
        cancelled.revoke();
        finish.send(()).unwrap();
        assert!(!handshake.join().unwrap());
    });
    assert!(!cancelled.active(now));
    assert!(!cancelled.review("leaf", "issuer", now));
    assert!(!cancelled.approve("leaf", "issuer", now));

    let expired = Approval::new(expires);
    assert!(!expired.review("leaf", "issuer", at_expiry));
    let expired = Approval::new(expires);
    assert!(expired.review("leaf", "issuer", now));
    assert!(!expired.approve("leaf", "issuer", at_expiry));
    let expired = Approval::new(expires);
    assert!(expired.review("leaf", "issuer", now));
    assert!(expired.approve("leaf", "issuer", now));
    assert!(!expired.consume("leaf", "issuer", at_expiry));
    let expired = Approval::new(expires);
    assert!(expired.review("leaf", "issuer", now));
    assert!(expired.approve("leaf", "issuer", now));
    assert!(expired.consume("leaf", "issuer", now));
    assert!(expired.active(now));
    assert!(!expired.active(at_expiry));
    assert!(!expired.active(now));
    Ok(())
}
