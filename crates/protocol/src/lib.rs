//! Version-one synthetic browser message types and validation.

pub mod native_frame;

use std::{fmt, marker::PhantomData};

use serde::{
    Deserialize, Deserializer, Serialize,
    de::{DeserializeOwned, MapAccess, Visitor, value::MapAccessDeserializer},
};

pub const VERSION: u32 = 1;
pub const MAX_MESSAGE_BYTES: usize = 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ErrorCode {
    HostUnavailable,
    ProtocolMismatch,
    VaultLocked,
    Unauthorized,
    OriginMismatch,
    StaleContext,
    InvalidInput,
    Conflict,
    IntegrityFailure,
    IoFailure,
    RateLimited,
}

impl ErrorCode {
    pub fn message(self) -> &'static str {
        match self {
            Self::HostUnavailable => "The native host is unavailable.",
            Self::ProtocolMismatch => "The protocol version is unsupported.",
            Self::VaultLocked => "Unlock the vault to continue.",
            Self::Unauthorized => "The request is not authorized.",
            Self::OriginMismatch => "The origin does not match.",
            Self::StaleContext => "The browser context has changed.",
            Self::InvalidInput => "The request is invalid.",
            Self::Conflict => "The record has changed.",
            Self::IntegrityFailure => "The integrity check failed.",
            Self::IoFailure => "The operation could not be completed.",
            Self::RateLimited => "Try again later.",
        }
    }
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Operation {
    Ping,
    Status,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct EmptyPayload {}

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Request {
    pub version: u32,
    pub id: String,
    pub op: Operation,
    #[serde(deserialize_with = "object")]
    pub payload: EmptyPayload,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum SyntheticResult {
    Pong,
    Synthetic,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Success {
    pub version: u32,
    pub id: String,
    pub ok: bool,
    pub result: SyntheticResult,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ErrorDetail {
    pub code: ErrorCode,
    pub message: String,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Failure {
    pub version: u32,
    pub id: String,
    pub ok: bool,
    #[serde(deserialize_with = "object")]
    pub error: ErrorDetail,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(untagged)]
pub enum Response {
    Success(Success),
    Failure(Failure),
}

pub fn parse_request(bytes: &[u8]) -> Result<Request, ErrorCode> {
    let request: Request = decode(bytes)?;
    validate_envelope(request.version, &request.id)?;
    Ok(request)
}

pub fn parse_response(bytes: &[u8]) -> Result<Response, ErrorCode> {
    let response = decode(bytes)?;
    match &response {
        Response::Success(success) => {
            validate_envelope(success.version, &success.id)?;
            if !success.ok {
                return Err(ErrorCode::InvalidInput);
            }
        }
        Response::Failure(failure) => {
            validate_envelope(failure.version, &failure.id)?;
            if failure.ok || failure.error.message != failure.error.code.message() {
                return Err(ErrorCode::InvalidInput);
            }
        }
    }
    Ok(response)
}

fn decode<T: DeserializeOwned>(bytes: &[u8]) -> Result<T, ErrorCode> {
    if bytes.len() > MAX_MESSAGE_BYTES {
        return Err(ErrorCode::InvalidInput);
    }
    let mut deserializer = serde_json::Deserializer::from_slice(bytes);
    let value = object(&mut deserializer).map_err(|_| ErrorCode::InvalidInput)?;
    deserializer.end().map_err(|_| ErrorCode::InvalidInput)?;
    Ok(value)
}

fn object<'de, D: Deserializer<'de>, T: Deserialize<'de>>(deserializer: D) -> Result<T, D::Error> {
    struct Object<T>(PhantomData<T>);

    impl<'de, T: Deserialize<'de>> Visitor<'de> for Object<T> {
        type Value = T;

        fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
            formatter.write_str("a JSON object")
        }

        fn visit_map<M: MapAccess<'de>>(self, map: M) -> Result<T, M::Error> {
            T::deserialize(MapAccessDeserializer::new(map))
        }
    }

    deserializer.deserialize_map(Object(PhantomData))
}

fn validate_envelope(version: u32, id: &str) -> Result<(), ErrorCode> {
    if version != VERSION {
        return Err(ErrorCode::ProtocolMismatch);
    }
    if !(1..=64).contains(&id.len())
        || !id
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-'))
    {
        return Err(ErrorCode::InvalidInput);
    }
    Ok(())
}
