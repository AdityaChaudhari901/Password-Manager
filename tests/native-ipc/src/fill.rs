use std::{
    io,
    time::{Duration, Instant},
};

use password_manager_protocol::{ErrorCode, ErrorDetail, MAX_MESSAGE_BYTES, VERSION};
use password_manager_vault_core::{CredentialDetails, PrimaryVaultStatus, UnlockAdmission, Uuid};
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::{json, value::RawValue};
use zeroize::Zeroizing;

use crate::{fixture_save::SaveRequest, shared_vault::SharedVault};

const URL: &str = "http://127.0.0.1:4174/login";
const ORIGIN: &str = "http://127.0.0.1:4174";
const FILL_LIFETIME: Duration = Duration::from_secs(30);

#[derive(Clone, Copy, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum Op {
    Status,
    FixtureCandidates,
    FixtureAuthorize,
    FixtureRelease,
    FixtureSavePreview,
    FixtureSaveCommit,
    FixtureSaveCancel,
}

#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
enum BrowserOp {
    Request,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct BrowserRequest {
    #[serde(rename = "op")]
    _op: BrowserOp,
    pub(super) request: Box<RawValue>,
}

impl BrowserRequest {
    pub(super) fn parse(bytes: &[u8]) -> io::Result<Self> {
        object(bytes)
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RequestEnvelope<'a> {
    version: u32,
    id: String,
    op: Op,
    #[serde(borrow)]
    payload: &'a RawValue,
}

pub(super) struct Request {
    id: String,
    pub(super) op: Op,
    payload: Payload,
}

enum Payload {
    Status,
    Candidates(Context),
    Authorize(Context, String),
    Release(Context, String),
    Save(SaveRequest),
}

#[derive(Clone, Deserialize, Eq, PartialEq)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub(super) struct Context {
    popup_window_id: u32,
    popup_context_id: String,
    tab_id: u32,
    frame_id: u32,
    document_id: String,
    url: String,
    origin: String,
}

impl Context {
    pub(super) fn validate(&self) -> Result<(), ErrorCode> {
        if self.url != URL || self.origin != ORIGIN {
            return Err(ErrorCode::OriginMismatch);
        }
        if self.frame_id != 0
            || self.popup_window_id > i32::MAX as u32
            || self.tab_id > i32::MAX as u32
            || !identifier(&self.popup_context_id, 128)
            || !identifier(&self.document_id, 128)
        {
            return Err(ErrorCode::StaleContext);
        }
        Ok(())
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Empty {}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Candidates<'a> {
    #[serde(borrow)]
    context: &'a RawValue,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Authorize<'a> {
    #[serde(borrow)]
    context: &'a RawValue,
    choice: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Release<'a> {
    #[serde(borrow)]
    context: &'a RawValue,
    grant: String,
}

fn identifier(value: &str, limit: usize) -> bool {
    (1..=limit).contains(&value.len())
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-'))
}

fn object<'a, T: Deserialize<'a>>(bytes: &'a [u8]) -> io::Result<T> {
    if bytes
        .iter()
        .copied()
        .find(|byte| !byte.is_ascii_whitespace())
        != Some(b'{')
    {
        return Err(io::ErrorKind::InvalidData.into());
    }
    serde_json::from_slice(bytes).map_err(|_| io::ErrorKind::InvalidData.into())
}

pub(super) fn payload<'a, T: Deserialize<'a>>(value: &'a RawValue) -> io::Result<T> {
    object(value.get().as_bytes())
}

impl Request {
    pub(super) fn parse(bytes: &[u8]) -> io::Result<Self> {
        if bytes.len() > MAX_MESSAGE_BYTES {
            return Err(io::ErrorKind::InvalidData.into());
        }
        let RequestEnvelope {
            version,
            id,
            op,
            payload: body,
        } = object(bytes)?;
        if version != VERSION || !identifier(&id, 64) {
            return Err(io::ErrorKind::InvalidData.into());
        }
        let payload = match op {
            Op::Status => {
                let _: Empty = payload(body)?;
                Payload::Status
            }
            Op::FixtureCandidates => {
                let body: Candidates = payload(body)?;
                Payload::Candidates(payload(body.context)?)
            }
            Op::FixtureAuthorize => {
                let body: Authorize = payload(body)?;
                Payload::Authorize(payload(body.context)?, body.choice)
            }
            Op::FixtureRelease => {
                let body: Release = payload(body)?;
                Payload::Release(payload(body.context)?, body.grant)
            }
            Op::FixtureSavePreview | Op::FixtureSaveCommit | Op::FixtureSaveCancel => {
                Payload::Save(SaveRequest::parse(op, body)?)
            }
        };
        Ok(Self { id, op, payload })
    }

    pub(super) fn save_request(&self) -> Option<&SaveRequest> {
        match &self.payload {
            Payload::Save(request) => Some(request),
            _ => None,
        }
    }

    pub(super) fn success(&self, result: impl Serialize) -> io::Result<Zeroizing<Vec<u8>>> {
        self.reply(ReplyBody::Success { result })
    }

    fn reply(&self, body: ReplyBody<impl Serialize>) -> io::Result<Zeroizing<Vec<u8>>> {
        let bytes = Zeroizing::new(
            serde_json::to_vec(&Outgoing {
                version: VERSION,
                id: &self.id,
                op: self.op,
                ok: matches!(&body, ReplyBody::Success { .. }),
                body,
            })
            .map_err(|_| io::ErrorKind::InvalidData)?,
        );
        if bytes.len() > MAX_MESSAGE_BYTES {
            return Err(io::ErrorKind::InvalidData.into());
        }
        Ok(bytes)
    }

    pub(super) fn failure(&self, code: ErrorCode) -> io::Result<Zeroizing<Vec<u8>>> {
        self.reply(ReplyBody::<()>::Failure {
            error: ErrorDetail {
                code,
                message: code.message().into(),
            },
        })
    }

    pub(super) fn validate_reply<'a>(&self, bytes: &'a [u8]) -> io::Result<&'a RawValue> {
        if bytes.len() > MAX_MESSAGE_BYTES {
            return Err(io::ErrorKind::InvalidData.into());
        }
        let body: Incoming = object(bytes)?;
        if body.version != VERSION || body.id != self.id || body.op != self.op {
            return Err(io::ErrorKind::InvalidData.into());
        }
        match (body.ok, body.result, body.error) {
            (true, Some(result), None) => {
                let valid = if let Some(request) = self.save_request() {
                    request.valid_result(result)?
                } else {
                    valid_result(self.op, result)?
                };
                if !valid {
                    return Err(io::ErrorKind::InvalidData.into());
                }
            }
            (false, None, Some(error)) => {
                let error: ErrorDetail = payload(error)?;
                if error.message != error.code.message() {
                    return Err(io::ErrorKind::InvalidData.into());
                }
            }
            _ => return Err(io::ErrorKind::InvalidData.into()),
        }
        serde_json::from_slice(bytes).map_err(|_| io::ErrorKind::InvalidData.into())
    }
}

#[derive(Serialize)]
struct Outgoing<'a, T> {
    version: u32,
    id: &'a str,
    op: Op,
    ok: bool,
    #[serde(flatten)]
    body: ReplyBody<T>,
}

#[derive(Serialize)]
#[serde(untagged)]
enum ReplyBody<T> {
    Success { result: T },
    Failure { error: ErrorDetail },
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Incoming<'a> {
    version: u32,
    id: String,
    op: Op,
    ok: bool,
    #[serde(borrow, default, deserialize_with = "present")]
    result: Option<&'a RawValue>,
    #[serde(borrow, default, deserialize_with = "present")]
    error: Option<&'a RawValue>,
}

fn present<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Option<&'de RawValue>, D::Error> {
    <&RawValue>::deserialize(deserializer).map(Some)
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Choice {
    id: String,
    label: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ChoiceList<'a> {
    #[serde(borrow)]
    choices: Vec<&'a RawValue>,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Secret<'a> {
    username: &'a str,
    password: &'a str,
}

pub(super) fn canonical_uuid(value: &str) -> bool {
    Uuid::parse_str(value).is_ok_and(|uuid| uuid.to_string() == value)
}

fn valid_result(op: Op, result: &RawValue) -> io::Result<bool> {
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct State<'a> {
        state: &'a str,
    }

    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Grant<'a> {
        grant: &'a str,
    }

    Ok(match op {
        Op::Status => payload::<State>(result)?.state == "unlocked",
        Op::FixtureCandidates => {
            let list: ChoiceList = payload(result)?;
            match list.choices.as_slice() {
                [] => true,
                [choice] => {
                    let choice: Choice = payload(choice)?;
                    canonical_uuid(&choice.id) && (1..=128).contains(&choice.label.len())
                }
                _ => false,
            }
        }
        Op::FixtureAuthorize => canonical_uuid(payload::<Grant>(result)?.grant),
        Op::FixtureRelease => {
            let result: Secret = payload(result)?;
            identifier(result.username, 128) && identifier(result.password, 128)
        }
        Op::FixtureSavePreview | Op::FixtureSaveCommit | Op::FixtureSaveCancel => false,
    })
}

#[derive(Default)]
pub(super) struct PortFill {
    choice: Option<Binding>,
    grant: Option<Binding>,
}

pub(super) struct Binding {
    ticket: String,
    context: Context,
    admission: UnlockAdmission,
    record: Uuid,
    revision: i64,
    expires: Instant,
}

impl Binding {
    fn matches(
        &self,
        vault: &SharedVault,
        expected: UnlockAdmission,
        now: Instant,
    ) -> Result<(), ErrorCode> {
        if now >= self.expires || expected != self.admission {
            return Err(ErrorCode::StaleContext);
        }
        let details = vault
            .fill_record(expected)
            .map_err(|_| ErrorCode::IoFailure)?;
        if !details.is_some_and(|details| {
            details.metadata.id == self.record && details.metadata.revision == self.revision
        }) {
            return Err(ErrorCode::Conflict);
        }
        Ok(())
    }

    fn take(
        binding: &mut Option<Self>,
        ticket: &str,
        context: &Context,
        vault: &SharedVault,
        expected: UnlockAdmission,
        now: Instant,
    ) -> Result<Self, ErrorCode> {
        let binding = binding.take().ok_or(ErrorCode::StaleContext)?;
        context.validate()?;
        if ticket != binding.ticket || context != &binding.context {
            return Err(ErrorCode::StaleContext);
        }
        binding.matches(vault, expected, now)?;
        Ok(binding)
    }
}

pub(super) enum Prepared {
    Status,
    Candidates(Option<Choice>),
    Authorize { grant: String },
    Release(Binding),
}

impl PortFill {
    pub(super) fn prepare(
        &mut self,
        vault: &SharedVault,
        request: &Request,
        expected: UnlockAdmission,
        now: Instant,
    ) -> Result<Prepared, ErrorCode> {
        if vault.status() != PrimaryVaultStatus::Unlocked {
            *self = Self::default();
            return Err(ErrorCode::VaultLocked);
        }
        match &request.payload {
            Payload::Status => Ok(Prepared::Status),
            Payload::Candidates(context) => {
                *self = Self::default();
                context.validate()?;
                let Some(CredentialDetails { metadata, .. }) = vault
                    .fill_record(expected)
                    .map_err(|_| ErrorCode::IoFailure)?
                else {
                    return Ok(Prepared::Candidates(None));
                };
                let ticket = Uuid::new_v4().to_string();
                self.choice = Some(Binding {
                    ticket: ticket.clone(),
                    context: context.clone(),
                    admission: expected,
                    record: metadata.id,
                    revision: metadata.revision,
                    expires: now + FILL_LIFETIME,
                });
                Ok(Prepared::Candidates(Some(Choice {
                    id: ticket,
                    label: metadata.title,
                })))
            }
            Payload::Authorize(context, choice) => {
                self.grant = None;
                let mut binding =
                    Binding::take(&mut self.choice, choice, context, vault, expected, now)?;
                let grant = Uuid::new_v4().to_string();
                binding.ticket.clone_from(&grant);
                binding.expires = now + FILL_LIFETIME;
                self.grant = Some(binding);
                Ok(Prepared::Authorize { grant })
            }
            Payload::Release(context, grant) => {
                self.choice = None;
                Binding::take(&mut self.grant, grant, context, vault, expected, now)
                    .map(Prepared::Release)
            }
            Payload::Save(_) => Err(ErrorCode::Unauthorized),
        }
    }
}

impl Prepared {
    pub(super) fn release_is_live(&self, now: Instant) -> bool {
        match self {
            Self::Release(binding) => now < binding.expires,
            _ => true,
        }
    }

    pub(super) fn encode(
        &self,
        vault: &SharedVault,
        request: &Request,
        now: Instant,
    ) -> io::Result<Zeroizing<Vec<u8>>> {
        if let Self::Release(binding) = self {
            if let Err(code) = binding.matches(vault, vault.admission(), now) {
                return request.failure(code);
            }
            return vault
                .with_fill_sample(binding.record, |username, password| {
                    request.reply(ReplyBody::Success {
                        result: Secret { username, password },
                    })
                })
                .unwrap_or_else(|| request.failure(ErrorCode::Conflict));
        }
        let result = match self {
            Self::Status => json!({ "state": "unlocked" }),
            Self::Candidates(choice) => json!({ "choices": choice.as_slice() }),
            Self::Authorize { grant } => json!({ "grant": grant }),
            Self::Release(_) => unreachable!(),
        };
        request.reply(ReplyBody::Success { result })
    }
}
