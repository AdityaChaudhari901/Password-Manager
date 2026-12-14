use std::{
    io,
    time::{Duration, Instant},
};

use password_manager_protocol::ErrorCode;
use password_manager_vault_core::{
    FixtureSaveAccount, FixtureSaveRecord, PrimaryVaultStatus, SessionError, UnlockAdmission, Uuid,
    VaultError,
};
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::value::RawValue;
use zeroize::Zeroizing;

use crate::{
    fill::{Context, Op, canonical_uuid, payload},
    shared_vault::SharedVault,
};

const LIFETIME: Duration = Duration::from_secs(30);

#[derive(Clone, Copy, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum Action {
    Save,
    Update,
}

pub(super) enum SaveRequest {
    Preview {
        context: Context,
        username: String,
    },
    Commit {
        context: Context,
        token: String,
        action: Action,
        username: String,
        password: Zeroizing<String>,
    },
    Cancel {
        context: Context,
        token: String,
    },
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Preview<'a> {
    #[serde(borrow)]
    context: &'a RawValue,
    username: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Commit<'a> {
    #[serde(borrow)]
    context: &'a RawValue,
    token: String,
    action: Action,
    username: String,
    #[serde(deserialize_with = "secret")]
    password: Zeroizing<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Cancel<'a> {
    #[serde(borrow)]
    context: &'a RawValue,
    token: String,
}

fn secret<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Zeroizing<String>, D::Error> {
    String::deserialize(deserializer).map(Zeroizing::new)
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct PreviewReply {
    token: String,
    action: Action,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct CommitReply {
    action: Action,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct CancelReply {
    cancelled: bool,
}

impl SaveRequest {
    pub(super) fn parse(op: Op, body: &RawValue) -> io::Result<Self> {
        Ok(match op {
            Op::FixtureSavePreview => {
                let body: Preview = payload(body)?;
                Self::Preview {
                    context: payload(body.context)?,
                    username: body.username,
                }
            }
            Op::FixtureSaveCommit => {
                let body: Commit = payload(body)?;
                Self::Commit {
                    context: payload(body.context)?,
                    token: body.token,
                    action: body.action,
                    username: body.username,
                    password: body.password,
                }
            }
            Op::FixtureSaveCancel => {
                let body: Cancel = payload(body)?;
                Self::Cancel {
                    context: payload(body.context)?,
                    token: body.token,
                }
            }
            _ => return Err(io::ErrorKind::InvalidData.into()),
        })
    }

    pub(super) fn valid_result(&self, result: &RawValue) -> io::Result<bool> {
        Ok(match self {
            Self::Preview { .. } => canonical_uuid(&payload::<PreviewReply>(result)?.token),
            Self::Commit { action, .. } => payload::<CommitReply>(result)?.action == *action,
            Self::Cancel { .. } => payload::<CancelReply>(result)?.cancelled,
        })
    }
}

/// Owned by one authenticated live port for the life of that owner's connection.
#[derive(Default)]
pub(super) struct PortSave {
    preview: Option<Binding>,
}

struct Binding {
    token: String,
    context: Context,
    admission: UnlockAdmission,
    expires: Instant,
    record: Option<FixtureSaveRecord>,
    action: Action,
}

pub(super) enum Prepared<'a> {
    Preview(PreviewReply),
    Commit(Pending<'a>),
    Cancel(CancelReply),
}

pub(super) struct Pending<'a> {
    binding: Binding,
    password: &'a str,
}

pub(super) enum CommitError {
    Failed(ErrorCode),
    AcknowledgementLost,
}

impl PortSave {
    pub(super) fn prepare<'a>(
        &mut self,
        vault: &SharedVault,
        account: &FixtureSaveAccount,
        request: &'a SaveRequest,
        admission: UnlockAdmission,
        now: Instant,
    ) -> Result<Prepared<'a>, ErrorCode> {
        if vault.status() != PrimaryVaultStatus::Unlocked {
            self.preview = None;
            return Err(ErrorCode::VaultLocked);
        }
        match request {
            SaveRequest::Preview { context, username } => {
                self.preview = None;
                context.validate()?;
                if username != account.username() {
                    return Err(ErrorCode::InvalidInput);
                }
                let record = vault.save_state(admission, account).map_err(error_code)?;
                let token = Uuid::new_v4().to_string();
                let action = if record.is_some() {
                    Action::Update
                } else {
                    Action::Save
                };
                self.preview = Some(Binding {
                    token: token.clone(),
                    context: context.clone(),
                    admission,
                    expires: now + LIFETIME,
                    record,
                    action,
                });
                Ok(Prepared::Preview(PreviewReply { token, action }))
            }
            SaveRequest::Commit {
                context,
                token,
                action,
                username,
                password,
            } => {
                let binding = self.take_matching(token, context, admission, now)?;
                if *action != binding.action {
                    return Err(ErrorCode::Conflict);
                }
                if username != account.username() {
                    return Err(ErrorCode::InvalidInput);
                }
                Ok(Prepared::Commit(Pending { binding, password }))
            }
            SaveRequest::Cancel { context, token } => {
                self.take_matching(token, context, admission, now)?;
                Ok(Prepared::Cancel(CancelReply { cancelled: true }))
            }
        }
    }

    fn take_matching(
        &mut self,
        token: &str,
        context: &Context,
        admission: UnlockAdmission,
        now: Instant,
    ) -> Result<Binding, ErrorCode> {
        if self
            .preview
            .as_ref()
            .is_none_or(|binding| binding.admission != admission || now >= binding.expires)
        {
            self.preview = None;
            return Err(ErrorCode::StaleContext);
        }
        if self
            .preview
            .as_ref()
            .is_none_or(|binding| binding.token != token)
        {
            return Err(ErrorCode::StaleContext);
        }
        let binding = self.preview.take().ok_or(ErrorCode::StaleContext)?;
        context.validate()?;
        if binding.context != *context {
            return Err(ErrorCode::StaleContext);
        }
        Ok(binding)
    }
}

impl Pending<'_> {
    pub(super) fn commit(
        self,
        vault: &SharedVault,
        account: &FixtureSaveAccount,
        active: impl FnOnce() -> bool,
        now: impl FnOnce() -> Instant,
    ) -> Result<CommitReply, CommitError> {
        let result = vault.save_record(
            self.binding.admission,
            account,
            self.binding.record,
            self.password,
            || now() < self.binding.expires && active(),
        );
        match result {
            Ok(()) => Ok(CommitReply {
                action: self.binding.action,
            }),
            Err(SessionError::CommittedWhileLocking) => Err(CommitError::AcknowledgementLost),
            Err(SessionError::Locked) if vault.status() == PrimaryVaultStatus::Unlocked => {
                Err(CommitError::Failed(ErrorCode::StaleContext))
            }
            Err(error) => Err(CommitError::Failed(error_code(error))),
        }
    }
}

fn error_code(error: SessionError) -> ErrorCode {
    match error {
        SessionError::Locked => ErrorCode::VaultLocked,
        SessionError::Vault(VaultError::InvalidInput) => ErrorCode::InvalidInput,
        SessionError::Vault(VaultError::Conflict) => ErrorCode::Conflict,
        _ => ErrorCode::IoFailure,
    }
}
