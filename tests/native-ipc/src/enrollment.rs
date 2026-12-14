use std::{
    env,
    io::{self, BufRead, Read, Write},
    sync::Arc,
    thread,
    time::{Duration, Instant},
};

use futures_util::future::{Either, select};
use password_manager_protocol::{
    EmptyPayload, ErrorCode, Operation, Request, Response, Success, SyntheticResult, VERSION,
    parse_request, parse_response,
};
use rustls::{RootCertStore, pki_types::CertificateDer};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_json::value::RawValue;
use tokio::{
    io::AsyncReadExt,
    net::windows::named_pipe::{NamedPipeClient, NamedPipeServer},
    sync::{mpsc, oneshot, watch},
    time::{timeout, timeout_at},
};
use tokio_rustls::{TlsAcceptor, TlsConnector, client, server};
use zeroize::Zeroizing;

use crate::{
    endpoint::{self, Identity},
    enrollment_gate::Approval,
    enrollment_identity::{self, Peer, Role},
    fill::{BrowserRequest, Request as FillRequest},
    pipe,
};

const MAX_CONTROL_BYTES: usize = 6144;
pub(super) const LIFETIME: Duration = Duration::from_secs(120);

#[derive(Deserialize)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
enum Control {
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
    Response {
        response: &'a RawValue,
    },
    Locked,
    Denied,
    Cancelled,
    Closed,
}

pub(super) struct Review {
    role: Role,
    local: Peer,
    peer: Option<Peer>,
    gate: Arc<Approval>,
    approved: bool,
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

pub(super) fn desktop(name: &str) -> io::Result<()> {
    let deadline = Instant::now() + LIFETIME;
    let gate = Arc::new(Approval::new(deadline));
    let (identity, local) = enrollment_identity::generate(Role::Service)?;
    let runtime = runtime()?;
    // Reserve the first instance before exposing the desktop offer.
    let pipe = runtime.block_on(async { pipe::listen(name) })?;
    let (approved, waiting) = oneshot::channel();
    let (cancel, mut stopping) = watch::channel(false);
    let review = Review::new(Role::Service, local, Arc::clone(&gate));
    thread::spawn(move || {
        let gate = Arc::clone(&review.gate);
        let _ = desktop_controls(review, approved, &cancel);
        gate.revoke();
    });
    let outcome = runtime.block_on(async {
        timeout_at(deadline.into(), async {
            match select(
                Box::pin(stopping.changed()),
                Box::pin(serve(pipe, identity, waiting, &gate)),
            )
            .await
            {
                Either::Left((_, serving)) => {
                    drop(serving);
                    Ok(())
                }
                Either::Right((result, _)) => result,
            }
        })
        .await
    });
    gate.revoke();
    if *stopping.borrow() {
        write_desktop(Reply::Cancelled)?;
    } else if matches!(outcome, Ok(Err(_))) {
        write_desktop(Reply::Denied)?;
    }
    write_desktop(Reply::Closed)
}

fn desktop_controls(
    mut review: Review,
    approved: oneshot::Sender<Peer>,
    cancel: &watch::Sender<bool>,
) -> io::Result<()> {
    let mut input = io::stdin().lock();
    let mut approved = Some(approved);
    while let Some(command) = read_desktop(&mut input)? {
        match command {
            Control::Offer {} => write_desktop(review.offer())?,
            Control::Import { pem } => write_desktop(review.import(&pem))?,
            Control::Approve { leaf, issuer } if review.approve(&leaf, &issuer) => {
                let sender = approved.take().ok_or(io::ErrorKind::InvalidData)?;
                let peer = review
                    .take_approved_peer()
                    .ok_or(io::ErrorKind::InvalidData)?;
                write_desktop(Reply::Approved)?;
                sender.send(peer).map_err(|_| io::ErrorKind::BrokenPipe)?;
            }
            Control::Cancel {} => {
                cancel.send_replace(true);
                review.gate.revoke();
                return Ok(());
            }
            _ => write_desktop(Reply::Denied)?,
        }
    }
    Ok(())
}

async fn serve(
    pipe: NamedPipeServer,
    identity: Identity,
    verified: oneshot::Receiver<Peer>,
    gate: &Approval,
) -> io::Result<()> {
    let Ok(peer) = verified.await else {
        return Ok(());
    };
    let mut stream = authenticate(pipe, identity, &peer, gate).await?;
    write_desktop(Reply::Admitted)?;

    loop {
        let body = match endpoint::read_frame(&mut stream).await {
            Ok(Some(body)) => body,
            Ok(None) => return Ok(()),
            Err(error) if endpoint::closed(&error) => return Ok(()),
            Err(error) => return Err(error),
        };
        let request = parse_request(&body).map_err(invalid)?;
        if !gate.active(Instant::now) {
            return Ok(());
        }
        let result = match request.op {
            Operation::Ping => SyntheticResult::Pong,
            Operation::Status => SyntheticResult::Synthetic,
        };
        let reply = Success {
            version: VERSION,
            id: request.id,
            ok: true,
            result,
        };
        let body = serde_json::to_vec(&reply).map_err(invalid)?;
        endpoint::write_frame(&mut stream, &body).await?;
    }
}

pub(super) async fn authenticate(
    pipe: NamedPipeServer,
    identity: Identity,
    peer: &Peer,
    gate: &Approval,
) -> io::Result<server::TlsStream<NamedPipeServer>> {
    let config = endpoint::server_config(roots(peer)?, identity)?;
    pipe::accept(&pipe).await?;
    let stream = timeout(
        endpoint::HANDSHAKE_LIMIT,
        TlsAcceptor::from(Arc::new(config)).accept(pipe),
    )
    .await??;
    require_peer(stream.get_ref().1.peer_certificates(), peer, gate)?;
    Ok(stream)
}

pub(super) fn adapter(origin: &str) -> io::Result<()> {
    let expected = env::var("PASSWORD_MANAGER_FIXTURE_ORIGIN").map_err(invalid)?;
    if !valid_extension_origin(origin) || origin != expected {
        return Err(io::ErrorKind::PermissionDenied.into());
    }
    let name = env::var("PASSWORD_MANAGER_FIXTURE_PIPE").map_err(invalid)?;
    pipe::validate_name(&name)?;
    let deadline = Instant::now() + LIFETIME;
    let gate = Arc::new(Approval::new(deadline));
    let (identity, local) = enrollment_identity::generate(Role::Adapter)?;
    let mut identity = Some(identity);
    let mut review = Review::new(Role::Adapter, local, Arc::clone(&gate));
    let runtime = runtime()?;
    let (send, mut commands) = mpsc::channel(1);
    let (input_closed, mut stopping) = watch::channel(());
    let input_gate = Arc::clone(&gate);
    thread::spawn(move || {
        let mut input = io::stdin().lock();
        while let Ok(Some(command)) = read_native(&mut input) {
            if send.blocking_send(command).is_err() {
                break;
            }
        }
        input_gate.revoke();
        drop(input_closed);
    });

    let mut stream: Option<client::TlsStream<NamedPipeClient>> = None;
    let mut supervise = false;
    let mut output = io::stdout().lock();
    while let Ok(Some(command)) = runtime.block_on(async {
        timeout_at(deadline.into(), async {
            let Some(stream) = stream.as_mut().filter(|_| supervise) else {
                return commands.recv().await;
            };
            let mut unexpected = [0];
            match select(
                Box::pin(stream.read(&mut unexpected)),
                Box::pin(commands.recv()),
            )
            .await
            {
                Either::Left(_) => None,
                Either::Right((command, _)) => command,
            }
        })
        .await
    }) {
        if Instant::now() >= deadline {
            break;
        }
        let reply = match command {
            NativeControl::Enrollment(Control::Offer {}) => review.offer(),
            NativeControl::Enrollment(Control::Import { pem }) => review.import(&pem),
            NativeControl::Enrollment(Control::Approve { leaf, issuer })
                if review.approve(&leaf, &issuer) =>
            {
                Reply::Approved
            }
            NativeControl::Enrollment(Control::Cancel {}) => {
                gate.revoke();
                drop(stream.take());
                return write_native(&mut output, Reply::Cancelled);
            }
            command @ (NativeControl::Enrollment(Control::Ping {} | Control::Status {})
            | NativeControl::Application(_))
                if review.approved =>
            {
                let peer = review.peer.as_ref().ok_or(io::ErrorKind::InvalidData)?;
                let request = match command {
                    NativeControl::Enrollment(Control::Ping {}) => {
                        AdapterRequest::Legacy(Operation::Ping)
                    }
                    NativeControl::Enrollment(Control::Status {}) => {
                        AdapterRequest::Legacy(Operation::Status)
                    }
                    NativeControl::Application(BrowserRequest { request: raw, .. }) => {
                        let raw = Zeroizing::new(String::from(Box::<str>::from(raw)));
                        let request = Box::new(FillRequest::parse(raw.as_bytes())?);
                        AdapterRequest::Fill { request, raw }
                    }
                    _ => unreachable!(),
                };
                supervise |= matches!(&request, AdapterRequest::Fill { .. });
                let outcome = runtime.block_on(async {
                    let exchanging = timeout_at(deadline.into(), async {
                        if stream.is_none() {
                            let adapter_identity =
                                identity.take().ok_or(io::ErrorKind::InvalidData)?;
                            stream = Some(connect(&name, adapter_identity, peer, &gate).await?);
                        }
                        let stream = stream.as_mut().ok_or(io::ErrorKind::NotConnected)?;
                        match request {
                            AdapterRequest::Legacy(op) => exchange(stream, op, &gate).await,
                            AdapterRequest::Fill { request, raw } => {
                                let response =
                                    exchange_frame(stream, raw.as_bytes(), &gate).await?;
                                request.validate_reply(&response)?;
                                Ok(BrowserResult::Application(response))
                            }
                        }
                    });
                    match select(Box::pin(stopping.changed()), Box::pin(exchanging)).await {
                        Either::Left(_) => None,
                        Either::Right((result, _)) => Some(result),
                    }
                });
                match outcome {
                    Some(Ok(Ok(BrowserResult::Synthetic(result)))) => Reply::Result { result },
                    Some(Ok(Ok(BrowserResult::Locked))) => Reply::Locked,
                    Some(Ok(Ok(BrowserResult::Application(response)))) => {
                        let response =
                            serde_json::from_slice::<&RawValue>(&response).map_err(invalid)?;
                        if !gate.active(Instant::now) {
                            break;
                        }
                        write_native(&mut output, Reply::Response { response })?;
                        continue;
                    }
                    None => break,
                    _ => {
                        gate.revoke();
                        drop(stream.take());
                        return write_native(&mut output, Reply::Denied);
                    }
                }
            }
            _ => Reply::Denied,
        };
        write_native(&mut output, reply)?;
    }
    gate.revoke();
    Ok(())
}

async fn connect(
    name: &str,
    identity: Identity,
    peer: &Peer,
    gate: &Approval,
) -> io::Result<client::TlsStream<NamedPipeClient>> {
    let config = endpoint::client_config(roots(peer)?, Some(identity))?;
    let address = endpoint::SERVER_NAME.try_into().map_err(invalid)?;
    let pipe = pipe::connect(name)?;
    let stream = timeout(
        endpoint::HANDSHAKE_LIMIT,
        TlsConnector::from(Arc::new(config)).connect(address, pipe),
    )
    .await??;
    require_peer(stream.get_ref().1.peer_certificates(), peer, gate)?;
    Ok(stream)
}

enum BrowserResult {
    Synthetic(SyntheticResult),
    Locked,
    Application(Zeroizing<Vec<u8>>),
}

enum AdapterRequest {
    Legacy(Operation),
    Fill {
        request: Box<FillRequest>,
        raw: Zeroizing<String>,
    },
}

async fn exchange(
    stream: &mut client::TlsStream<NamedPipeClient>,
    op: Operation,
    gate: &Approval,
) -> io::Result<BrowserResult> {
    let (id, ping) = match op {
        Operation::Ping => ("enrollment-ping", true),
        Operation::Status => ("enrollment-status", false),
    };
    let request = Request {
        version: VERSION,
        id: id.into(),
        op,
        payload: EmptyPayload {},
    };
    let body = serde_json::to_vec(&request).map_err(invalid)?;
    let response = exchange_frame(stream, &body, gate).await?;
    match parse_response(&response) {
        Ok(Response::Success(reply))
            if reply.id == id
                && matches!(
                    (ping, &reply.result),
                    (true, SyntheticResult::Pong) | (false, SyntheticResult::Synthetic)
                ) =>
        {
            Ok(BrowserResult::Synthetic(reply.result))
        }
        Ok(Response::Failure(reply))
            if !ping && reply.id == id && reply.error.code == ErrorCode::VaultLocked =>
        {
            Ok(BrowserResult::Locked)
        }
        _ => Err(io::ErrorKind::InvalidData.into()),
    }
}

async fn exchange_frame(
    stream: &mut client::TlsStream<NamedPipeClient>,
    body: &[u8],
    gate: &Approval,
) -> io::Result<Zeroizing<Vec<u8>>> {
    if !gate.active(Instant::now) {
        return Err(io::ErrorKind::PermissionDenied.into());
    }
    endpoint::write_frame(stream, body).await?;
    let response = Zeroizing::new(
        endpoint::read_frame(stream)
            .await?
            .ok_or(io::ErrorKind::UnexpectedEof)?,
    );
    if !gate.active(Instant::now) {
        return Err(io::ErrorKind::PermissionDenied.into());
    }
    Ok(response)
}

fn roots(peer: &Peer) -> io::Result<RootCertStore> {
    let mut roots = RootCertStore::empty();
    roots
        .add(CertificateDer::from(peer.issuer.clone()))
        .map_err(invalid)?;
    Ok(roots)
}

fn require_peer(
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

pub(super) fn runtime() -> io::Result<tokio::runtime::Runtime> {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
}

fn valid_extension_origin(origin: &str) -> bool {
    origin
        .strip_prefix("chrome-extension://")
        .and_then(|value| value.strip_suffix('/'))
        .is_some_and(|id| id.len() == 32 && id.bytes().all(|byte| (b'a'..=b'p').contains(&byte)))
}

enum NativeControl {
    Enrollment(Control),
    Application(BrowserRequest),
}

fn read_native(input: &mut impl Read) -> io::Result<Option<NativeControl>> {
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
    if let Ok(request) = BrowserRequest::parse(&body) {
        return Ok(Some(NativeControl::Application(request)));
    }
    serde_json::from_slice(&body)
        .map(|control| Some(NativeControl::Enrollment(control)))
        .map_err(invalid)
}

fn write_native(output: &mut impl Write, reply: Reply<'_>) -> io::Result<()> {
    let body = Zeroizing::new(serde_json::to_vec(&reply).map_err(invalid)?);
    if body.len() > MAX_CONTROL_BYTES {
        return Err(io::ErrorKind::InvalidData.into());
    }
    output.write_all(&(body.len() as u32).to_ne_bytes())?;
    output.write_all(&body)?;
    output.flush()
}

fn read_desktop(input: &mut impl BufRead) -> io::Result<Option<Control>> {
    read_console(input)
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

fn write_desktop(reply: Reply<'_>) -> io::Result<()> {
    write_console(&reply)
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

pub(super) fn checks() -> io::Result<()> {
    crate::enrollment_gate::checks()?;
    enrollment_identity::checks()?;
    let prefix = (MAX_CONTROL_BYTES as u32 + 1).to_ne_bytes();
    let mut overlong = prefix.as_slice();
    assert!(read_native(&mut overlong).is_err());
    assert!(read_desktop(&mut b"{\"op\":\"offer\"}".as_slice()).is_err());
    assert!(read_desktop(&mut b"{\"op\":\"offer\",\"path\":\"other\"}\n".as_slice()).is_err());
    assert!(valid_extension_origin(
        "chrome-extension://abcdefghijklmnopabcdefghijklmnop/"
    ));
    assert!(!valid_extension_origin(
        "chrome-extension://abcdefghijklmnopabcdefghijklmnop/user"
    ));
    Ok(())
}
