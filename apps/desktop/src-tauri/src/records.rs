use password_manager_vault_core::{
    CredentialFields, CredentialMetadata, PrimaryVault, SessionError, UnlockAdmission, Uuid,
    VaultError,
};
use serde::Serialize;
use tauri::{ipc::InvokeBody, Url};

const PAGE_SIZE: u32 = 25;
const MAX_OFFSET: u32 = 100_000;
const SAMPLE_PASSWORD: &[u8] = b"public synthetic desktop record fixture";

pub enum Request {
    List { query: String, offset: u32 },
    Get(Uuid),
    Save(Draft),
}

pub struct Draft {
    existing: Option<(Uuid, i64)>,
    title: String,
    username: String,
    favorite: bool,
    origins: Vec<String>,
}

#[derive(Serialize)]
#[serde(untagged)]
pub enum Reply {
    Page {
        records: Vec<Summary>,
        has_more: bool,
    },
    Details {
        record: Summary,
        origins: Vec<String>,
    },
    Saved,
}

#[derive(Serialize)]
pub struct Summary {
    id: String,
    title: String,
    username: String,
    favorite: bool,
    revision: String,
}

impl From<CredentialMetadata> for Summary {
    fn from(value: CredentialMetadata) -> Self {
        Self {
            id: value.id.to_string(),
            title: value.title,
            username: value.username,
            favorite: value.favorite,
            revision: value.revision.to_string(),
        }
    }
}

pub fn is_command(command: &str) -> bool {
    matches!(
        command,
        "desktop_list_records" | "desktop_get_record" | "desktop_save_record"
    )
}

impl Request {
    pub fn parse(command: &str, body: &InvokeBody) -> Result<Self, &'static str> {
        let InvokeBody::Json(body) = body else {
            return Err("INVALID_REQUEST");
        };
        let payload = body
            .get("payload")
            .and_then(|value| value.as_object())
            .ok_or("INVALID_REQUEST")?;
        let text = |key, limit| {
            payload
                .get(key)
                .and_then(|value| value.as_str())
                .filter(|value| value.len() <= limit)
                .ok_or("INVALID_REQUEST")
        };
        let id = || {
            Uuid::try_parse(text("id", 36)?)
                .ok()
                .filter(|id| !id.is_nil())
                .ok_or("INVALID_REQUEST")
        };
        match command {
            "desktop_list_records" if payload.len() == 2 => {
                let offset = payload
                    .get("offset")
                    .and_then(|value| value.as_u64())
                    .filter(|offset| {
                        *offset <= u64::from(MAX_OFFSET) && *offset % u64::from(PAGE_SIZE) == 0
                    })
                    .ok_or("INVALID_REQUEST")? as u32;
                Ok(Self::List {
                    query: text("query", 256)?.to_owned(),
                    offset,
                })
            }
            "desktop_get_record" if payload.len() == 1 => Ok(Self::Get(id()?)),
            "desktop_save_record" if matches!(payload.len(), 4 | 6) => {
                let existing = if payload.len() == 6 {
                    let revision = text("revision", 19)?
                        .parse::<i64>()
                        .ok()
                        .filter(|value| (1..i64::MAX).contains(value))
                        .ok_or("INVALID_REQUEST")?;
                    Some((id()?, revision))
                } else {
                    None
                };
                let title = text("title", 256)?.trim();
                if title.is_empty() {
                    return Err("INVALID_REQUEST");
                }
                let username = text("username", 512)?;
                let favorite = payload
                    .get("favorite")
                    .and_then(|value| value.as_bool())
                    .ok_or("INVALID_REQUEST")?;
                let values = payload
                    .get("origins")
                    .and_then(|value| value.as_array())
                    .filter(|values| values.len() <= 16)
                    .ok_or("INVALID_REQUEST")?;
                let origins = values
                    .iter()
                    .map(|value| {
                        let input = value.as_str().ok_or("INVALID_REQUEST")?;
                        sample_origin(input)
                    })
                    .collect::<Result<_, _>>()?;
                Ok(Self::Save(Draft {
                    existing,
                    title: title.to_owned(),
                    username: username.to_owned(),
                    favorite,
                    origins,
                }))
            }
            _ => Err("INVALID_REQUEST"),
        }
    }

    pub fn run(
        self,
        owner: &PrimaryVault,
        admission: UnlockAdmission,
    ) -> Result<Reply, SessionError> {
        match self {
            Self::List { query, offset } => {
                let mut matches = owner.records(admission, &query, PAGE_SIZE + 1, offset)?;
                let has_more = matches.len() > PAGE_SIZE as usize && offset < MAX_OFFSET;
                matches.truncate(PAGE_SIZE as usize);
                Ok(Reply::Page {
                    records: matches.into_iter().map(Summary::from).collect(),
                    has_more,
                })
            }
            Self::Get(id) => {
                let details = owner.record(admission, id)?.ok_or(VaultError::Missing)?;
                Ok(Reply::Details {
                    record: details.metadata.into(),
                    origins: details.origins,
                })
            }
            Self::Save(draft) => {
                let origins: Vec<_> = draft.origins.iter().map(String::as_str).collect();
                let fields = CredentialFields {
                    title: &draft.title,
                    username: &draft.username,
                    favorite: draft.favorite,
                    origins: &origins,
                };
                if let Some((id, revision)) = draft.existing {
                    owner.edit_record(admission, id, revision, fields)?;
                } else {
                    owner.add_record(admission, fields, SAMPLE_PASSWORD)?;
                }
                Ok(Reply::Saved)
            }
        }
    }
}

fn sample_origin(input: &str) -> Result<String, &'static str> {
    if input.len() > 2048
        || input.trim() != input
        || input.contains('\\')
        || input.chars().any(char::is_control)
    {
        return Err("INVALID_ORIGIN");
    }
    let url = Url::parse(input).map_err(|_| "INVALID_ORIGIN")?;
    let origin = url.origin().ascii_serialization();
    if url.scheme() != "https"
        || !url.domain().is_some_and(|domain| domain.ends_with(".test"))
        || !(input == origin || input.strip_suffix('/') == Some(origin.as_str()))
    {
        return Err("INVALID_ORIGIN");
    }
    Ok(origin)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fixture_origins_allow_only_canonical_testing_origins() {
        assert_eq!(
            sample_origin("https://mail.example.test:8443/").unwrap(),
            "https://mail.example.test:8443"
        );
        for value in [
            "https://example.org",
            "http://example.test",
            "https://user@example.test",
            "https://example.test/signin",
            "https://example.test?session=fixture",
            "https://test",
            "https://example.test.example.org",
        ] {
            assert_eq!(sample_origin(value), Err("INVALID_ORIGIN"));
        }
    }

    #[test]
    fn rejects_extra_fields_mismatched_edits_and_invalid_pages() {
        for (command, body) in [
            (
                "desktop_list_records",
                r#"{"payload":{"query":"mail","offset":1}}"#,
            ),
            (
                "desktop_save_record",
                r#"{"payload":{"title":"Mail","username":"fixture","favorite":false,"origins":[],"password":"fixture"}}"#,
            ),
            (
                "desktop_get_record",
                r#"{"payload":{"id":"00000000-0000-0000-0000-000000000000"}}"#,
            ),
        ] {
            assert!(matches!(
                Request::parse(command, &InvokeBody::Json(body.parse().unwrap())),
                Err("INVALID_REQUEST")
            ));
        }
    }
}
