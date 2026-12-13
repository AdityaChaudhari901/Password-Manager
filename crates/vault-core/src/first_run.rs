use std::{
    path::Path,
    sync::{Arc, Condvar, Mutex, MutexGuard},
    thread::{self, JoinHandle},
    time::Instant,
};

use tempfile::TempDir;

use crate::{
    RestoreArchive, RestorePreview, Uuid, VaultError, VerifiedRestore, backup, new_vault_id,
    storage,
};

pub(crate) struct PendingRestore {
    verified: VerifiedRestore,
    directory: TempDir,
    pub token: Uuid,
}

impl PendingRestore {
    pub fn stage(
        root: &Path,
        source: RestoreArchive,
        passphrase: &[u8],
    ) -> Result<Self, VaultError> {
        let directory = storage::staging_directory(root)?;
        let verified = backup::stage_opened(directory.path(), None, source, passphrase, None)?;
        if verified.summary().vault_id.is_nil() {
            return Err(VaultError::InvalidPair);
        }
        Ok(Self {
            verified,
            directory,
            token: new_vault_id()?,
        })
    }

    pub fn summary(&self) -> RestorePreview {
        RestorePreview {
            token: self.token,
            summary: self.verified.summary(),
        }
    }

    pub fn expires_at(&self) -> Instant {
        self.verified.expires_at()
    }

    pub fn prepare_activation(self) -> Result<(TempDir, Uuid, Instant), VaultError> {
        let id = self.verified.summary().vault_id;
        let expires = self.expires_at();
        self.verified.activate()?;
        storage::write_new(&self.directory.path().join("vault-id"), id.as_bytes())?;
        Ok((self.directory, id, expires))
    }
}

#[derive(Default)]
pub(crate) struct State {
    pub pending: Option<PendingRestore>,
    stopped: bool,
}

impl State {
    pub fn stop(&mut self) {
        self.stopped = true;
        self.pending = None;
    }

    pub fn expire(&mut self, now: Instant) {
        if self
            .pending
            .as_ref()
            .is_some_and(|stage| now >= stage.expires_at())
        {
            self.pending = None;
        }
    }
}

#[derive(Default)]
struct Shared {
    state: Mutex<State>,
    changed: Condvar,
}

impl Shared {
    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().expect("first-run restore mutex poisoned")
    }

    fn expire_previews(&self) {
        let mut state = self.state();
        while !state.stopped {
            let now = Instant::now();
            state.expire(now);
            state = if let Some(stage) = &state.pending {
                let remaining = stage.expires_at().saturating_duration_since(now);
                self.changed
                    .wait_timeout(state, remaining)
                    .expect("first-run restore mutex poisoned")
                    .0
            } else {
                self.changed
                    .wait(state)
                    .expect("first-run restore mutex poisoned")
            };
        }
    }
}

/// Keeps an authenticated first-run preview alive only for its native review lifetime.
pub(crate) struct FirstRun {
    shared: Arc<Shared>,
    timer: Option<JoinHandle<()>>,
}

impl FirstRun {
    pub fn new(missing: bool) -> Result<Self, VaultError> {
        let shared = Arc::new(Shared::default());
        let timer = if missing {
            let worker = Arc::clone(&shared);
            Some(
                thread::Builder::new()
                    .name("first-run-restore-timer".into())
                    .spawn(move || worker.expire_previews())?,
            )
        } else {
            None
        };
        Ok(Self { shared, timer })
    }

    pub fn state(&self) -> MutexGuard<'_, State> {
        self.shared.state()
    }

    pub fn changed(&self) {
        self.shared.changed.notify_one();
    }
}

impl Drop for FirstRun {
    fn drop(&mut self) {
        self.state().stop();
        self.changed();
        if let Some(timer) = self.timer.take() {
            let _ = timer.join();
        }
    }
}
