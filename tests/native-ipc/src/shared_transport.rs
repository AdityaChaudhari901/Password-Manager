use std::{
    io,
    path::Path,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::{Duration, Instant},
};

use futures_util::{
    FutureExt,
    future::{Either, select},
};
use password_manager_protocol::{
    ErrorCode, ErrorDetail, Failure, Operation, Request, Response, Success, SyntheticResult,
    VERSION, parse_request,
};
use password_manager_vault_core::{
    FixtureSaveAccount, PrimaryVaultStatus, SystemEvent, UnlockAdmission,
};
use serde::{Deserialize, Serialize};
use tokio::{
    io::{AsyncRead, AsyncReadExt},
    net::windows::named_pipe::NamedPipeServer,
    sync::{Notify, mpsc, oneshot, watch},
    task::JoinHandle,
    time::{interval, timeout_at},
};
use zeroize::Zeroizing;

use crate::{
    endpoint::{self, Identity},
    enrollment::{self, LIFETIME, Reply, Review},
    enrollment_gate::Approval,
    enrollment_identity::{self, Peer, Role},
    fill::{self, Op, PortFill},
    fixture_save::{CommitError, PortSave, Prepared},
    pipe,
    shared_vault::SharedVault,
};

#[path = "save_checks.rs"]
pub(super) mod save_checks;

#[derive(Clone, Copy, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
enum Browser {
    Edge,
    Chrome,
}

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "snake_case")]
enum SavePause {
    Admission,
    Ack,
}

impl Browser {
    fn index(self) -> usize {
        match self {
            Self::Edge => 0,
            Self::Chrome => 1,
        }
    }
}

#[derive(Deserialize)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
enum Control {
    Offer {
        peer: Browser,
    },
    Import {
        peer: Browser,
        pem: String,
    },
    Approve {
        peer: Browser,
        leaf: String,
        issuer: String,
    },
    Revoke {
        peer: Browser,
    },
    PauseReply {
        peer: Browser,
    },
    PauseFill {
        peer: Browser,
    },
    PauseSave {
        peer: Browser,
        at: SavePause,
    },
    ResumeReply {
        peer: Browser,
    },
    Unlock {},
    Lock {},
    SessionLock {},
    SessionUnlock {},
    Suspend {},
    Resume {},
    CheckLease {},
    Seed {},
    SaveState {},
    Stop {},
}

#[derive(Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
enum OwnerReply {
    Ready { instance: String },
    Seeded { digest: String },
    SaveState { count: u8, revision: Option<i64> },
    Armed { peer: Browser },
    Paused { peer: Browser },
    Released { peer: Browser },
    Revoked { peer: Browser },
    Denied,
    Unlocked,
    Locked,
    SessionLocked,
    SessionUnlocked,
    Suspended,
    Resumed,
    LeaseHeld,
    Stopped,
}

#[derive(Serialize)]
struct PeerReply<'a> {
    peer: Browser,
    #[serde(flatten)]
    reply: Reply<'a>,
}

struct Port {
    name: String,
    session: Option<Session>,
}

struct Session {
    review: Review,
    state: Arc<Admission>,
    approved: Option<oneshot::Sender<Peer>>,
    stop: watch::Sender<bool>,
    task: JoinHandle<()>,
}

struct Admission {
    gate: Arc<Approval>,
    pause_reply: AtomicBool,
    pause_fill: AtomicBool,
    pause_save_admission: AtomicBool,
    pause_save_ack: AtomicBool,
    waiting: AtomicBool,
    resume: Notify,
}

struct Owner {
    vault: SharedVault,
    unlocked: AtomicBool,
    fill: bool,
    save: Option<FixtureSaveAccount>,
}

#[derive(Clone, Copy)]
pub(super) enum Mode {
    Legacy,
    Fill,
    Save,
}

pub(super) fn owner(mut args: impl Iterator<Item = String>, mode: Mode) -> io::Result<()> {
    let root = args.next().ok_or(io::ErrorKind::InvalidInput)?;
    let edge = args.next().ok_or(io::ErrorKind::InvalidInput)?;
    let chrome = args.next().ok_or(io::ErrorKind::InvalidInput)?;
    let save = if matches!(mode, Mode::Save) {
        let marker = args.next().ok_or(io::ErrorKind::InvalidInput)?;
        Some(FixtureSaveAccount::new(&marker).map_err(|_| io::ErrorKind::InvalidInput)?)
    } else {
        None
    };
    if args.next().is_some() || edge.eq_ignore_ascii_case(&chrome) {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    pipe::validate_name(&edge)?;
    pipe::validate_name(&chrome)?;
    let owner = Arc::new(Owner {
        vault: SharedVault::open(Path::new(&root))?,
        unlocked: AtomicBool::new(false),
        fill: matches!(mode, Mode::Fill | Mode::Save),
        save,
    });
    let (send, mut controls) = mpsc::channel(1);
    thread::spawn(move || {
        let mut input = io::stdin().lock();
        loop {
            match enrollment::read_console(&mut input) {
                Ok(Some(message)) => {
                    if send.blocking_send(Ok(message)).is_err() {
                        break;
                    }
                }
                Err(error) => {
                    let _ = send.blocking_send(Err(error));
                    break;
                }
                Ok(None) => break,
            }
        }
    });

    enrollment::runtime()?.block_on(async move {
        let mut ports = [edge, chrome].map(|name| Port {
            name,
            session: None,
        });
        let mut clock = interval(Duration::from_millis(50));
        enrollment::write_console(&OwnerReply::Ready {
            instance: uuid::Uuid::new_v4().to_string(),
        })?;
        let failure = loop {
            let command = select(Box::pin(controls.recv()), Box::pin(clock.tick())).await;
            if owner.unlocked.load(Ordering::Acquire)
                && owner.vault.status() != PrimaryVaultStatus::Unlocked
            {
                retire_all(&owner, &ports);
            }
            match command {
                Either::Left((Some(Ok(Control::Stop {})) | None, _)) => break None,
                Either::Left((Some(Err(error)), _)) => break Some(error),
                Either::Left((Some(Ok(command)), _)) => apply(command, &owner, &mut ports)?,
                Either::Right(_) => (),
            }
        };
        owner.vault.lock();
        retire_all(&owner, &ports);
        for session in ports.into_iter().filter_map(|port| port.session) {
            session.task.await.map_err(io::Error::other)?;
        }
        if let Some(error) = failure {
            return Err(error);
        }
        enrollment::write_console(&OwnerReply::Stopped)
    })
}

fn retire_all(owner: &Owner, ports: &[Port; 2]) {
    owner.unlocked.store(false, Ordering::Release);
    for session in ports.iter().filter_map(|port| port.session.as_ref()) {
        session.retire();
    }
}

fn apply(command: Control, owner: &Arc<Owner>, ports: &mut [Port; 2]) -> io::Result<()> {
    let reply = match command {
        Control::Offer { peer } => return ports[peer.index()].offer(peer, Arc::clone(owner)),
        Control::Import { peer, pem } => {
            return match ports[peer.index()].current() {
                Some(session) => send_peer(peer, session.review.import(&pem)),
                None => send_peer(peer, Reply::Denied),
            };
        }
        Control::Approve { peer, leaf, issuer } => {
            return match ports[peer.index()].current() {
                Some(session) => session.approve(peer, &leaf, &issuer),
                None => send_peer(peer, Reply::Denied),
            };
        }
        Control::Revoke { peer } => {
            return match ports[peer.index()].current() {
                Some(session) => {
                    session.retire();
                    enrollment::write_console(&OwnerReply::Revoked { peer })
                }
                None => send_peer(peer, Reply::Denied),
            };
        }
        command @ (Control::PauseReply { peer } | Control::PauseFill { peer }) => {
            let fill = matches!(command, Control::PauseFill { .. });
            return match ports[peer.index()].current() {
                Some(session)
                    if session.state.gate.active(Instant::now)
                        && (!fill || owner.fill)
                        && !session.state.waiting.load(Ordering::Acquire) =>
                {
                    let arm = if fill {
                        &session.state.pause_fill
                    } else {
                        &session.state.pause_reply
                    };
                    arm.store(true, Ordering::Release);
                    enrollment::write_console(&OwnerReply::Armed { peer })
                }
                _ => send_peer(peer, Reply::Denied),
            };
        }
        Control::PauseSave { peer, at } => {
            return match ports[peer.index()].current() {
                Some(session)
                    if owner.save.is_some()
                        && session.state.gate.active(Instant::now)
                        && !session.state.waiting.load(Ordering::Acquire) =>
                {
                    session.state.save_pause(at).store(true, Ordering::Release);
                    enrollment::write_console(&OwnerReply::Armed { peer })
                }
                _ => send_peer(peer, Reply::Denied),
            };
        }
        Control::ResumeReply { peer } => {
            return match ports[peer.index()].current() {
                Some(session)
                    if session.state.gate.active(Instant::now)
                        && session.state.waiting.swap(false, Ordering::AcqRel) =>
                {
                    session.state.resume.notify_one();
                    enrollment::write_console(&OwnerReply::Released { peer })
                }
                _ => send_peer(peer, Reply::Denied),
            };
        }
        Control::Unlock {} if owner.vault.unlock().is_ok() => {
            owner.unlocked.store(true, Ordering::Release);
            OwnerReply::Unlocked
        }
        Control::Lock {} => {
            owner.vault.lock();
            retire_all(owner, ports);
            OwnerReply::Locked
        }
        Control::CheckLease {} if owner.vault.single_owner() => OwnerReply::LeaseHeld,
        Control::Seed {} if owner.fill && owner.save.is_none() => match owner.vault.seed_fill() {
            Ok(digest) => OwnerReply::Seeded { digest },
            Err(_) => OwnerReply::Denied,
        },
        Control::SaveState {} => owner.save.as_ref().map_or(OwnerReply::Denied, |account| {
            match owner.vault.save_state(owner.vault.admission(), account) {
                Ok(record) => OwnerReply::SaveState {
                    count: u8::from(record.is_some()),
                    revision: record.map(|record| record.revision),
                },
                Err(_) => OwnerReply::Denied,
            }
        }),
        Control::SessionLock {} => lifecycle(
            owner,
            ports,
            SystemEvent::SessionLocked,
            OwnerReply::SessionLocked,
        ),
        Control::SessionUnlock {} => lifecycle(
            owner,
            ports,
            SystemEvent::SessionUnlocked,
            OwnerReply::SessionUnlocked,
        ),
        Control::Suspend {} => lifecycle(owner, ports, SystemEvent::Suspend, OwnerReply::Suspended),
        Control::Resume {} => lifecycle(owner, ports, SystemEvent::Resume, OwnerReply::Resumed),
        _ => OwnerReply::Denied,
    };
    enrollment::write_console(&reply)
}

fn lifecycle(
    owner: &Owner,
    ports: &[Port; 2],
    event: SystemEvent,
    reply: OwnerReply,
) -> OwnerReply {
    owner.vault.event(event);
    retire_all(owner, ports);
    reply
}

impl Port {
    fn offer(&mut self, peer: Browser, owner: Arc<Owner>) -> io::Result<()> {
        if let Some(session) = &self.session
            && !session.task.is_finished()
        {
            return if *session.stop.borrow() {
                send_peer(peer, Reply::Denied)
            } else {
                send_peer(peer, session.review.offer())
            };
        }
        let Ok(session) =
            pipe::listen(&self.name).and_then(|pipe| Session::start(peer, pipe, owner))
        else {
            return send_peer(peer, Reply::Denied);
        };
        send_peer(peer, session.review.offer())?;
        self.session = Some(session);
        Ok(())
    }

    fn current(&mut self) -> Option<&mut Session> {
        self.session
            .as_mut()
            .filter(|session| !session.task.is_finished() && !*session.stop.borrow())
    }
}

impl Session {
    fn start(peer: Browser, pipe: NamedPipeServer, owner: Arc<Owner>) -> io::Result<Self> {
        let (identity, public) = enrollment_identity::generate(Role::Service)?;
        let deadline = Instant::now() + LIFETIME;
        let gate = Arc::new(Approval::new(deadline));
        let review = Review::new(Role::Service, public, Arc::clone(&gate));
        let state = Arc::new(Admission::new(gate));
        let (approved, waiting) = oneshot::channel();
        let (stop, mut stopping) = watch::channel(false);
        let session = Arc::clone(&state);
        let task = tokio::spawn(async move {
            let serving = timeout_at(
                deadline.into(),
                serve(peer, pipe, identity, waiting, &owner, &session),
            );
            let outcome = select(Box::pin(stopping.changed()), Box::pin(serving)).await;
            let denied = matches!(outcome, Either::Right((Ok(Err(_)), _)));
            drop(outcome);
            session.gate.revoke();
            if denied {
                let _ = send_peer(peer, Reply::Denied);
            }
            let _ = send_peer(peer, Reply::Closed);
        });
        Ok(Self {
            review,
            state,
            approved: Some(approved),
            stop,
            task,
        })
    }

    fn approve(&mut self, peer: Browser, leaf: &str, issuer: &str) -> io::Result<()> {
        if !self.review.approve(leaf, issuer) {
            return send_peer(peer, Reply::Denied);
        }
        let sender = self.approved.take().ok_or(io::ErrorKind::InvalidData)?;
        let reviewed = self
            .review
            .take_approved_peer()
            .ok_or(io::ErrorKind::InvalidData)?;
        if sender.send(reviewed).is_ok() {
            send_peer(peer, Reply::Approved)
        } else {
            send_peer(peer, Reply::Denied)
        }
    }

    fn retire(&self) {
        self.state.gate.revoke();
        self.stop.send_replace(true);
    }
}

impl Admission {
    fn new(gate: Arc<Approval>) -> Self {
        Self {
            gate,
            pause_reply: AtomicBool::new(false),
            pause_fill: AtomicBool::new(false),
            pause_save_admission: AtomicBool::new(false),
            pause_save_ack: AtomicBool::new(false),
            waiting: AtomicBool::new(false),
            resume: Notify::new(),
        }
    }

    fn save_pause(&self, at: SavePause) -> &AtomicBool {
        match at {
            SavePause::Admission => &self.pause_save_admission,
            SavePause::Ack => &self.pause_save_ack,
        }
    }
}

async fn serve(
    peer: Browser,
    pipe: NamedPipeServer,
    identity: Identity,
    waiting: oneshot::Receiver<Peer>,
    owner: &Owner,
    admission: &Admission,
) -> io::Result<()> {
    let reviewed = waiting.await.map_err(|_| io::ErrorKind::BrokenPipe)?;
    let mut stream = enrollment::authenticate(pipe, identity, &reviewed, &admission.gate).await?;
    send_peer(peer, Reply::Admitted)?;
    let (handoff, mut replies) = mpsc::channel::<Zeroizing<Vec<u8>>>(1);
    let mut fill = PortFill::default();
    let mut save = PortSave::default();
    loop {
        let bytes = match endpoint::read_frame(&mut stream).await {
            Ok(Some(bytes)) => Zeroizing::new(bytes),
            Ok(None) => return Ok(()),
            Err(error) if endpoint::closed(&error) => return Ok(()),
            Err(error) => return Err(error),
        };
        let status = owner.vault.status();
        if !admission.gate.active(Instant::now)
            || (owner.unlocked.load(Ordering::Acquire) && status != PrimaryVaultStatus::Unlocked)
        {
            return Ok(());
        }
        let expected = owner.vault.admission();
        let (reply, protected, pending_fill) = if owner.fill {
            let request = fill::Request::parse(&bytes)?;
            drop(bytes);
            if request.save_request().is_some() {
                let Some((reply, protected)) = save_reply(
                    peer,
                    &mut stream,
                    owner,
                    admission,
                    expected,
                    &mut save,
                    &request,
                )
                .await?
                else {
                    return Ok(());
                };
                (reply, protected, None)
            } else {
                match fill.prepare(&owner.vault, &request, expected, Instant::now()) {
                    Ok(prepared) => {
                        let arm = match request.op {
                            Op::Status => Some(&admission.pause_reply),
                            Op::FixtureRelease => Some(&admission.pause_fill),
                            _ => None,
                        };
                        if let Some(armed) = arm
                            && !pause(peer, &mut stream, admission, armed).await?
                        {
                            return Ok(());
                        }
                        (
                            prepared.encode(&owner.vault, &request, Instant::now())?,
                            true,
                            Some(prepared),
                        )
                    }
                    Err(code) => (request.failure(code)?, false, None),
                }
            }
        } else {
            let request = parse_request(&bytes).map_err(|_| io::ErrorKind::InvalidData)?;
            let protected =
                matches!(request.op, Operation::Status) && status == PrimaryVaultStatus::Unlocked;
            if protected && !pause(peer, &mut stream, admission, &admission.pause_reply).await? {
                return Ok(());
            }
            (
                Zeroizing::new(encode_reply(request, status)?),
                protected,
                None,
            )
        };
        // The current-thread runtime serializes console changes and record access with
        // reply construction. Hold both admission gates only for the bounded handoff.
        let submit = || {
            admission
                .gate
                .while_active(|| {
                    pending_fill.is_none_or(|prepared| prepared.release_is_live(Instant::now()))
                        && handoff.try_send(reply).is_ok()
                })
                .unwrap_or(false)
        };
        let submitted = if protected {
            owner
                .vault
                .publish_unlocked(expected, submit)
                .unwrap_or(false)
        } else {
            submit()
        };
        if !submitted {
            return Ok(());
        }
        let bytes = replies.try_recv().map_err(io::Error::other)?;
        endpoint::write_frame(&mut stream, &bytes).await?;
    }
}

async fn save_reply(
    peer: Browser,
    stream: &mut (impl AsyncRead + Unpin),
    owner: &Owner,
    admission: &Admission,
    expected: UnlockAdmission,
    port: &mut PortSave,
    request: &fill::Request,
) -> io::Result<Option<(Zeroizing<Vec<u8>>, bool)>> {
    let Some((account, save_request)) = owner.save.as_ref().zip(request.save_request()) else {
        return Ok(Some((request.failure(ErrorCode::Unauthorized)?, false)));
    };
    let prepared = port.prepare(
        &owner.vault,
        account,
        save_request,
        expected,
        Instant::now(),
    );
    let reply = match prepared {
        Err(code) => (request.failure(code)?, false),
        Ok(Prepared::Preview(reply)) => (request.success(reply)?, true),
        Ok(Prepared::Cancel(reply)) => (request.success(reply)?, true),
        Ok(Prepared::Commit(commit)) => {
            if !pause(
                peer,
                stream,
                admission,
                admission.save_pause(SavePause::Admission),
            )
            .await?
            {
                return Ok(None);
            }
            // A ready EOF or pipelined request retires the port before write admission.
            let mut unexpected = [0];
            if stream.read(&mut unexpected).now_or_never().is_some() {
                return Ok(None);
            }
            let outcome = commit.commit(
                &owner.vault,
                account,
                || admission.gate.active(Instant::now),
                Instant::now,
            );
            match outcome {
                Ok(result) => {
                    if !pause(
                        peer,
                        stream,
                        admission,
                        admission.save_pause(SavePause::Ack),
                    )
                    .await?
                    {
                        return Ok(None);
                    }
                    (request.success(result)?, true)
                }
                Err(CommitError::Failed(code)) => (request.failure(code)?, false),
                Err(CommitError::AcknowledgementLost) => return Ok(None),
            }
        }
    };
    Ok(Some(reply))
}

async fn pause(
    peer: Browser,
    stream: &mut (impl AsyncRead + Unpin),
    admission: &Admission,
    armed: &AtomicBool,
) -> io::Result<bool> {
    if !armed.swap(false, Ordering::AcqRel) {
        return Ok(true);
    }
    admission.waiting.store(true, Ordering::Release);
    enrollment::write_console(&OwnerReply::Paused { peer })?;
    // Any read completion closes this channel while the first reply is held.
    let mut unexpected = [0];
    Ok(matches!(
        select(
            Box::pin(stream.read(&mut unexpected)),
            Box::pin(admission.resume.notified())
        )
        .await,
        Either::Right(_)
    ))
}

fn encode_reply(request: Request, status: PrimaryVaultStatus) -> io::Result<Vec<u8>> {
    let result = match (request.op, status) {
        (Operation::Ping, _) => SyntheticResult::Pong,
        (Operation::Status, PrimaryVaultStatus::Unlocked) => SyntheticResult::Synthetic,
        (Operation::Status, PrimaryVaultStatus::Locked) => {
            let code = ErrorCode::VaultLocked;
            let reply = Response::Failure(Failure {
                version: VERSION,
                id: request.id,
                ok: false,
                error: ErrorDetail {
                    code,
                    message: code.message().into(),
                },
            });
            return serde_json::to_vec(&reply).map_err(io::Error::other);
        }
        _ => return Err(io::ErrorKind::PermissionDenied.into()),
    };
    let reply = Response::Success(Success {
        version: VERSION,
        id: request.id,
        ok: true,
        result,
    });
    serde_json::to_vec(&reply).map_err(io::Error::other)
}

fn send_peer(peer: Browser, reply: Reply<'_>) -> io::Result<()> {
    enrollment::write_console(&PeerReply { peer, reply })
}
