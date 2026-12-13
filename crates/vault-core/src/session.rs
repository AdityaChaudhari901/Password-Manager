use std::{
    fmt,
    path::PathBuf,
    sync::{Arc, Condvar, Mutex, MutexGuard},
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

use crate::{
    CredentialInput, CredentialMetadata, RestoreArchive, RestoreSummary, Uuid, Vault, VaultError,
    VerifiedRestore, backup, new_vault_id, rewrap, storage::VaultFiles,
};

const MINIMUM_IDLE: Duration = Duration::from_secs(60);
const DEFAULT_IDLE: Duration = Duration::from_secs(300);
const MAXIMUM_IDLE: Duration = Duration::from_secs(3600);

pub(crate) fn validate_idle(idle: Duration) -> Result<(), VaultError> {
    if !(MINIMUM_IDLE..=MAXIMUM_IDLE).contains(&idle) {
        return Err(VaultError::InvalidInput);
    }
    Ok(())
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SessionStatus {
    Locked,
    Unlocked,
}

pub struct RestorePreview {
    pub token: Uuid,
    pub summary: RestoreSummary,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SystemEvent {
    Suspend,
    Resume,
    SessionLocked,
    SessionUnlocked,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SessionError {
    Locked,
    AlreadyUnlocked,
    Busy,
    RetryAfter(Duration),
    CommittedWhileLocking,
    UncertainPassphraseChange,
    Vault(VaultError),
}

impl From<VaultError> for SessionError {
    fn from(error: VaultError) -> Self {
        Self::Vault(error)
    }
}

impl fmt::Display for SessionError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Locked => formatter.write_str("Unlock the vault to continue."),
            Self::AlreadyUnlocked => formatter.write_str("The vault is already unlocked."),
            Self::Busy => formatter.write_str("The vault is finishing another operation."),
            Self::RetryAfter(_) => formatter.write_str("Wait before trying the passphrase again."),
            Self::CommittedWhileLocking => {
                formatter.write_str("The change was saved as the vault locked.")
            }
            Self::UncertainPassphraseChange => formatter
                .write_str("The passphrase change could not be verified. The vault is locked."),
            Self::Vault(error) => error.fmt(formatter),
        }
    }
}

impl std::error::Error for SessionError {}

#[derive(Default)]
struct State {
    vault: Option<Vault>,
    idle: Duration,
    deadline: Option<Instant>,
    generation: u64,
    busy: bool,
    stopped: bool,
    failures: u32,
    retry_at: Option<Instant>,
    restore: Option<(Uuid, VerifiedRestore)>,
}

impl State {
    fn revoke(&mut self) {
        self.generation = self.generation.wrapping_add(1);
        self.deadline = None;
        self.vault = None;
        self.restore = None;
    }

    fn expire(&mut self, now: Instant) {
        if self.deadline.is_some_and(|deadline| now >= deadline) {
            self.revoke();
        }
        if self
            .restore
            .as_ref()
            .is_some_and(|(_, stage)| now >= stage.expires_at())
        {
            self.restore = None;
        }
    }

    fn check_delay(&self, now: Instant) -> Result<(), SessionError> {
        if let Some(deadline) = self.retry_at.filter(|deadline| *deadline > now) {
            return Err(SessionError::RetryAfter(deadline - now));
        }
        Ok(())
    }

    fn complete_auth<T>(&mut self, result: &Result<T, VaultError>, now: Instant) {
        match result {
            Ok(_) => {
                self.failures = 0;
                self.retry_at = None;
            }
            Err(VaultError::Authentication) => {
                self.failures = (self.failures + 1).min(6);
                let delay = (1 << (self.failures - 1)).min(30);
                self.retry_at = Some(now + Duration::from_secs(delay));
            }
            Err(_) => {}
        }
    }
}

struct Shared {
    state: Mutex<State>,
    changed: Condvar,
    now: Box<dyn Fn() -> Instant + Send + Sync>,
}

impl Shared {
    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().expect("vault state mutex poisoned")
    }

    fn timer(&self) {
        let mut state = self.state();
        loop {
            if state.stopped {
                return;
            }
            let now = (self.now)();
            state.expire(now);
            let next_deadline = state
                .deadline
                .or_else(|| state.restore.as_ref().map(|(_, stage)| stage.expires_at()));
            state = match next_deadline {
                Some(deadline) => {
                    self.changed
                        .wait_timeout(state, deadline - now)
                        .expect("vault state mutex poisoned")
                        .0
                }
                None => self
                    .changed
                    .wait(state)
                    .expect("vault state mutex poisoned"),
            };
        }
    }
}

/// Owns one selected native vault and its background inactivity timer.
pub struct VaultSession {
    root: PathBuf,
    id: Uuid,
    shared: Arc<Shared>,
    timer: Option<JoinHandle<()>>,
}

struct Work {
    generation: u64,
    vault: Vault,
}

impl VaultSession {
    pub fn new(
        root: PathBuf,
        id: Uuid,
        idle_timeout: Option<Duration>,
    ) -> Result<Self, SessionError> {
        Self::with_clock(root, id, idle_timeout.unwrap_or(DEFAULT_IDLE), Instant::now)
    }

    fn with_clock(
        root: PathBuf,
        id: Uuid,
        idle: Duration,
        now: impl Fn() -> Instant + Send + Sync + 'static,
    ) -> Result<Self, SessionError> {
        validate_idle(idle)?;
        let shared = Arc::new(Shared {
            state: Mutex::new(State {
                idle,
                ..State::default()
            }),
            changed: Condvar::new(),
            now: Box::new(now),
        });
        let worker = Arc::clone(&shared);
        let timer = thread::Builder::new()
            .name("vault-idle-timer".into())
            .spawn(move || worker.timer())
            .map_err(|_| VaultError::Storage)?;
        Ok(Self {
            root,
            id,
            shared,
            timer: Some(timer),
        })
    }

    pub fn unlock(&self, passphrase: &[u8]) -> Result<(), SessionError> {
        self.unlock_if(passphrase, None, |_| true)
    }

    pub(crate) fn unlock_if(
        &self,
        passphrase: &[u8],
        idle: Option<Duration>,
        admitted: impl FnOnce(u64) -> bool,
    ) -> Result<(), SessionError> {
        self.unlock_with(idle, admitted, || {
            Vault::open(&self.root, self.id, passphrase)
        })
    }

    fn unlock_with(
        &self,
        idle: Option<Duration>,
        admitted: impl FnOnce(u64) -> bool,
        open: impl FnOnce() -> Result<Vault, VaultError>,
    ) -> Result<(), SessionError> {
        if let Some(idle) = idle {
            validate_idle(idle)?;
        }
        let generation = {
            let mut state = self.shared.state();
            let now = (self.shared.now)();
            state.expire(now);
            if !admitted(state.generation) {
                return Err(SessionError::Locked);
            }
            if state.busy {
                return Err(SessionError::Busy);
            }
            if state.deadline.is_some() {
                return Err(SessionError::AlreadyUnlocked);
            }
            state.check_delay(now)?;
            state.restore = None;
            state.busy = true;
            state.generation
        };
        let opened = open();
        let mut state = self.shared.state();
        let now = (self.shared.now)();
        state.complete_auth(&opened, now);
        state.busy = false;
        if state.generation != generation {
            drop(opened);
            return Err(SessionError::Locked);
        }
        state.vault = Some(opened?);
        state.generation = state.generation.wrapping_add(1);
        state.idle = idle.unwrap_or(state.idle);
        state.deadline = Some(now + state.idle);
        self.shared.changed.notify_one();
        Ok(())
    }

    pub fn lock(&self) {
        self.revoke(|| {});
    }

    pub(crate) fn revoke(&self, invalidate_admission: impl FnOnce()) {
        let mut state = self.shared.state();
        invalidate_admission();
        state.revoke();
        self.shared.changed.notify_one();
    }

    pub fn system_event(&self, event: SystemEvent) {
        match event {
            SystemEvent::Suspend
            | SystemEvent::Resume
            | SystemEvent::SessionLocked
            | SystemEvent::SessionUnlocked => self.lock(),
        }
    }

    pub fn status(&self) -> SessionStatus {
        let mut state = self.shared.state();
        state.expire((self.shared.now)());
        if state.deadline.is_some() {
            SessionStatus::Unlocked
        } else {
            SessionStatus::Locked
        }
    }

    pub(crate) fn generation(&self) -> u64 {
        let mut state = self.shared.state();
        state.expire((self.shared.now)());
        state.generation
    }

    pub(crate) fn while_unlocked<T>(
        &self,
        current: impl FnOnce(u64) -> bool,
        publish: impl FnOnce() -> T,
    ) -> Option<T> {
        let mut state = self.shared.state();
        state.expire((self.shared.now)());
        (state.deadline.is_some() && current(state.generation)).then(publish)
    }

    #[cfg(windows)]
    pub(crate) fn while_locked<T>(
        &self,
        current: impl FnOnce(u64) -> bool,
        apply: impl FnOnce() -> T,
    ) -> Option<T> {
        let mut state = self.shared.state();
        state.expire((self.shared.now)());
        (state.deadline.is_none() && current(state.generation)).then(apply)
    }

    #[cfg(windows)]
    pub(crate) fn backup_selection(&self) -> (&std::path::Path, Uuid) {
        (&self.root, self.id)
    }

    pub fn list_credentials(
        &self,
        query: &str,
        limit: u32,
        offset: u32,
    ) -> Result<Vec<CredentialMetadata>, SessionError> {
        self.with_vault(false, |vault| vault.list_credentials(query, limit, offset))
    }

    pub fn get_metadata(&self, id: Uuid) -> Result<Option<CredentialMetadata>, SessionError> {
        self.with_vault(false, |vault| vault.get_metadata(id))
    }

    pub fn find_candidates(
        &self,
        origin: &str,
        limit: u32,
        offset: u32,
    ) -> Result<Vec<CredentialMetadata>, SessionError> {
        self.with_vault(false, |vault| vault.find_candidates(origin, limit, offset))
    }

    pub fn create_credential(&self, input: CredentialInput<'_>) -> Result<Uuid, SessionError> {
        self.with_vault(true, |vault| vault.create_credential(input))
    }

    pub fn update_credential(
        &self,
        id: Uuid,
        revision: i64,
        input: CredentialInput<'_>,
    ) -> Result<(), SessionError> {
        self.with_vault(true, |vault| vault.update_credential(id, revision, input))
    }

    pub fn delete_credential(&self, id: Uuid, revision: i64) -> Result<(), SessionError> {
        self.with_vault(true, |vault| vault.delete_credential(id, revision))
    }

    pub fn change_passphrase(&self, current: &[u8], new: &[u8]) -> Result<(), SessionError> {
        self.change_with(current, new, crate::storage::replace_file)
    }

    /// The selected live vault must be locked before previewing a replacement.
    pub fn stage_restore(
        &self,
        source: &std::path::Path,
        passphrase: &[u8],
    ) -> Result<crate::VerifiedRestore, SessionError> {
        self.stage_restore_with(
            |_| true,
            |binding| backup::stage(&self.root, Some(self.id), source, passphrase, Some(binding)),
            |_, stage| stage,
        )
    }

    pub(crate) fn preview_restore(
        &self,
        admitted: impl FnOnce(u64) -> bool,
        source: RestoreArchive,
        passphrase: &[u8],
    ) -> Result<RestorePreview, SessionError> {
        let token = new_vault_id()?;
        self.stage_restore_with(
            admitted,
            |binding| {
                backup::stage_opened(&self.root, Some(self.id), source, passphrase, Some(binding))
            },
            |state, stage| {
                let summary = stage.summary();
                state.restore = Some((token, stage));
                self.shared.changed.notify_one();
                RestorePreview { token, summary }
            },
        )
    }

    pub(crate) fn take_restore(
        &self,
        admitted: impl FnOnce(u64) -> bool,
        token: Uuid,
    ) -> Result<VerifiedRestore, SessionError> {
        let mut state = self.shared.state();
        state.expire((self.shared.now)());
        if state.deadline.is_some()
            || !admitted(state.generation)
            || state
                .restore
                .as_ref()
                .is_none_or(|(current, _)| *current != token)
        {
            return Err(VaultError::RestoreExpired.into());
        }
        let (_, stage) = state.restore.take().ok_or(VaultError::RestoreExpired)?;
        self.shared.changed.notify_one();
        Ok(stage)
    }

    pub(crate) fn clear_restore(
        &self,
        admitted: impl FnOnce(u64) -> bool,
    ) -> Result<(), SessionError> {
        let mut state = self.shared.state();
        state.expire((self.shared.now)());
        if state.deadline.is_some() || !admitted(state.generation) {
            return Err(SessionError::Locked);
        }
        state.restore = None;
        self.shared.changed.notify_one();
        Ok(())
    }

    pub(crate) fn with_restore_preview<T>(
        &self,
        admitted: impl FnOnce(u64) -> bool,
        token: Uuid,
        publish: impl FnOnce(Duration) -> T,
    ) -> Option<T> {
        let mut state = self.shared.state();
        let now = (self.shared.now)();
        state.expire(now);
        let (current, stage) = state.restore.as_ref()?;
        if state.deadline.is_some() || !admitted(state.generation) || *current != token {
            return None;
        }
        Some(publish(stage.expires_at().saturating_duration_since(now)))
    }

    fn stage_restore_with<T>(
        &self,
        admitted: impl FnOnce(u64) -> bool,
        verify: impl FnOnce(RestoreBinding) -> Result<VerifiedRestore, VaultError>,
        finish: impl FnOnce(&mut State, VerifiedRestore) -> T,
    ) -> Result<T, SessionError> {
        let generation = {
            let mut state = self.shared.state();
            state.expire((self.shared.now)());
            if state.busy {
                return Err(SessionError::Busy);
            }
            if state.deadline.is_some() {
                return Err(SessionError::AlreadyUnlocked);
            }
            if !admitted(state.generation) {
                return Err(SessionError::Locked);
            }
            state.restore = None;
            state.busy = true;
            state.generation
        };
        let binding = RestoreBinding {
            shared: Arc::clone(&self.shared),
            generation,
        };
        let staged = verify(binding);
        let mut state = self.shared.state();
        state.busy = false;
        if state.generation != generation {
            drop(staged);
            return Err(SessionError::Locked);
        }
        Ok(finish(&mut state, staged?))
    }

    fn change_with(
        &self,
        current: &[u8],
        new: &[u8],
        replace: impl FnOnce(&std::path::Path, &std::path::Path) -> Result<(), VaultError>,
    ) -> Result<(), SessionError> {
        let work = self.begin(true, |_| true)?;
        let files = VaultFiles::new(&work.vault.directory);
        let prepared = rewrap::prepare(&work.vault, &files, self.id, current, new);
        let mut state = self.shared.state();
        let now = (self.shared.now)();
        state.expire(now);
        state.complete_auth(&prepared, now);
        state.busy = false;
        if state.generation != work.generation {
            drop(work);
            return Err(SessionError::Locked);
        }
        let outcome = match prepared {
            Ok(stage) => stage.publish(&files, replace),
            Err(error) => rewrap::Publication::Unchanged(error),
        };
        let result = match outcome {
            rewrap::Publication::Changed => {
                drop(work);
                state.revoke();
                Ok(())
            }
            rewrap::Publication::Uncertain => {
                drop(work);
                state.revoke();
                Err(SessionError::UncertainPassphraseChange)
            }
            rewrap::Publication::Unchanged(error) => {
                state.vault = Some(work.vault);
                Err(error.into())
            }
        };
        self.shared.changed.notify_one();
        result
    }

    fn begin(
        &self,
        authenticate: bool,
        admitted: impl FnOnce(u64) -> bool,
    ) -> Result<Work, SessionError> {
        let mut state = self.shared.state();
        let now = (self.shared.now)();
        state.expire(now);
        if state.deadline.is_none() || !admitted(state.generation) {
            return Err(SessionError::Locked);
        }
        if state.busy {
            return Err(SessionError::Busy);
        }
        if authenticate {
            state.check_delay(now)?;
        }
        let vault = state.vault.take().ok_or(SessionError::Locked)?;
        state.busy = true;
        Ok(Work {
            generation: state.generation,
            vault,
        })
    }

    fn with_vault<T>(
        &self,
        write: bool,
        operation: impl FnOnce(&mut Vault) -> Result<T, VaultError>,
    ) -> Result<T, SessionError> {
        self.with_vault_if(write, |_| true, operation)
    }

    pub(crate) fn with_vault_if<T>(
        &self,
        write: bool,
        admitted: impl FnOnce(u64) -> bool,
        operation: impl FnOnce(&mut Vault) -> Result<T, VaultError>,
    ) -> Result<T, SessionError> {
        let mut work = self.begin(false, admitted)?;
        let result = operation(&mut work.vault);
        let mut state = self.shared.state();
        let now = (self.shared.now)();
        state.expire(now);
        state.busy = false;
        if state.generation != work.generation {
            drop(work);
            return Err(if write && result.is_ok() {
                SessionError::CommittedWhileLocking
            } else {
                SessionError::Locked
            });
        }
        state.vault = Some(work.vault);
        if result.is_ok() {
            state.deadline = Some(now + state.idle);
            self.shared.changed.notify_one();
        }
        Ok(result?)
    }
}

pub(crate) struct RestoreBinding {
    shared: Arc<Shared>,
    generation: u64,
}

impl RestoreBinding {
    pub fn activate<T>(
        &self,
        operation: impl FnOnce() -> Result<T, VaultError>,
    ) -> Result<T, VaultError> {
        let state = self.shared.state();
        if state.generation != self.generation
            || state.stopped
            || state.busy
            || state.deadline.is_some()
        {
            return Err(VaultError::RestoreExpired);
        }
        operation()
    }
}

impl Drop for VaultSession {
    fn drop(&mut self) {
        {
            let mut state = self.shared.state();
            state.revoke();
            state.stopped = true;
        }
        self.shared.changed.notify_one();
        if let Some(timer) = self.timer.take() {
            let _ = timer.join();
        }
    }
}

#[cfg(test)]
mod tests;
