use crate::{
    enrollment_gate::Approval,
    enrollment_identity::{self, Peer, Role},
    fixture_tls as endpoint,
};
use password_manager_protocol::SyntheticResult;
use rustls::{RootCertStore, pki_types::CertificateDer};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_json::value::RawValue;
use std::{
    io::{self, BufRead, Read, Write},
    sync::Arc,
    time::{Duration, Instant},
};
pub(super) const MAX_CONTROL_BYTES: usize = 6144;
pub(super) const LIFETIME: Duration = Duration::from_secs(120);

#[derive(Deserialize)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
pub(super) enum Control {
    Offer {},
    Import { pem: String },
    Approve { leaf: String, issuer: String },
    Ping {},
    Status {},
    Cancel {},
}

#[derive(Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub(super) enum Reply<'a> {
    Offer {
        role: Role,
        pem: String,
        leaf: &'a str,
        issuer: &'a str,
    },
    Review {
        role: Role,
        leaf: &'a str,
        issuer: &'a str,
    },
    Approved,
    Admitted,
    Result {
        result: SyntheticResult,
    },
    #[allow(
        dead_code,
        reason = "Only the separate shared-vault harness returns application messages"
    )]
    Response {
        response: &'a RawValue,
    },
    Locked,
    Denied,
    Cancelled,
    #[allow(dead_code, reason = "The installed probe closes its port directly")]
    Closed,
}

pub(super) struct Review {
    role: Role,
    local: Peer,
    pub(super) peer: Option<Peer>,
    pub(super) gate: Arc<Approval>,
    pub(super) approved: bool,
}

impl Review {
    pub(super) fn new(role: Role, local: Peer, gate: Arc<Approval>) -> Self {
        Self {
            role,
            local,
            gate,
            peer: None,
            approved: false,
        }
    }

    fn peer_role(&self) -> Role {
        match self.role {
            Role::Adapter => Role::Service,
            Role::Service => Role::Adapter,
        }
    }

    pub(super) fn offer(&self) -> Reply<'_> {
        Reply::Offer {
            role: self.role,
            pem: self.local.pem(),
            leaf: &self.local.leaf_fingerprint,
            issuer: &self.local.issuer_fingerprint,
        }
    }

    pub(super) fn import(&mut self, pem: &str) -> Reply<'_> {
        if self.approved {
            return Reply::Denied;
        }
        let role = self.peer_role();
        self.peer = None;
        let Ok(peer) = enrollment_identity::import(pem, role) else {
            return Reply::Denied;
        };
        if !self.gate.review(
            &peer.leaf_fingerprint,
            &peer.issuer_fingerprint,
            Instant::now,
        ) {
            return Reply::Denied;
        }
        let peer = self.peer.insert(peer);
        Reply::Review {
            role,
            leaf: &peer.leaf_fingerprint,
            issuer: &peer.issuer_fingerprint,
        }
    }

    pub(super) fn approve(&mut self, leaf: &str, issuer: &str) -> bool {
        if self.approved || self.peer.is_none() || !self.gate.approve(leaf, issuer, Instant::now) {
            return false;
        }
        self.approved = true;
        true
    }

    pub(super) fn take_approved_peer(&mut self) -> Option<Peer> {
        self.approved.then(|| self.peer.take()).flatten()
    }
}

pub(super) fn roots(peer: &Peer) -> io::Result<RootCertStore> {
    let mut roots = RootCertStore::empty();
    roots
        .add(CertificateDer::from(peer.issuer.clone()))
        .map_err(invalid)?;
    Ok(roots)
}

pub(super) fn require_peer(
    presented: Option<&[CertificateDer<'_>]>,
    peer: &Peer,
    gate: &Approval,
) -> io::Result<()> {
    if !endpoint::matches_peer(presented, &peer.leaf)
        || !gate.consume(
            &peer.leaf_fingerprint,
            &peer.issuer_fingerprint,
            Instant::now,
        )
    {
        return Err(io::ErrorKind::PermissionDenied.into());
    }
    Ok(())
}

pub(super) fn read_console<T: DeserializeOwned>(input: &mut impl BufRead) -> io::Result<Option<T>> {
    let mut body = Vec::new();
    input
        .take((MAX_CONTROL_BYTES + 1) as u64)
        .read_until(b'\n', &mut body)?;
    if body.is_empty() {
        return Ok(None);
    }
    if body.len() > MAX_CONTROL_BYTES || body.last() != Some(&b'\n') {
        return Err(io::ErrorKind::InvalidData.into());
    }
    serde_json::from_slice(&body).map(Some).map_err(invalid)
}

pub(super) fn write_console(reply: &impl Serialize) -> io::Result<()> {
    let mut output = io::stdout().lock();
    serde_json::to_writer(&mut output, reply).map_err(invalid)?;
    output.write_all(b"\n")?;
    output.flush()
}

fn invalid(_: impl Sized) -> io::Error {
    io::ErrorKind::InvalidData.into()
}

use zeroize::Zeroizing;
pub(super) fn read_native_body(input: &mut impl Read) -> io::Result<Option<Zeroizing<Vec<u8>>>> {
    let mut prefix = [0; 4];
    match input.read_exact(&mut prefix[..1]) {
        Ok(()) => input.read_exact(&mut prefix[1..])?,
        Err(error) if error.kind() == io::ErrorKind::UnexpectedEof => return Ok(None),
        Err(error) => return Err(error),
    }
    let length = u32::from_ne_bytes(prefix) as usize;
    if !(1..=MAX_CONTROL_BYTES).contains(&length) {
        return Err(io::ErrorKind::InvalidData.into());
    }
    let mut body = Zeroizing::new(vec![0; length]);
    input.read_exact(&mut body)?;
    Ok(Some(body))
}

pub(super) fn write_native(output: &mut impl Write, reply: Reply<'_>) -> io::Result<()> {
    let body = Zeroizing::new(serde_json::to_vec(&reply).map_err(invalid)?);
    if body.len() > MAX_CONTROL_BYTES {
        return Err(io::ErrorKind::InvalidData.into());
    }
    output.write_all(&(body.len() as u32).to_ne_bytes())?;
    output.write_all(&body)?;
    output.flush()
}
