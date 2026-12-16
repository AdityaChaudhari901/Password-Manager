use crate::{
    enrollment_gate::Approval,
    enrollment_identity::{self, Role},
    fixture_review::{self, Control, LIFETIME, Reply, Review, require_peer, roots},
    fixture_tls::{self as tls, HANDSHAKE_LIMIT},
    installed_pipe::{self, NAME, Peer},
    windows_pipe,
};
use futures_util::future::{Either, select};
use password_manager_protocol::{
    ErrorCode, Operation, Response, SyntheticResult, parse_request, parse_response,
};
use std::{io, os::windows::io::AsRawHandle, sync::Arc, time::Instant};
use tokio::{
    sync::{mpsc, oneshot},
    time::timeout,
};
use tokio_rustls::{TlsAcceptor, TlsConnector};

type Commands = mpsc::Receiver<Control>;

fn send(owner: bool, reply: Reply<'_>) -> io::Result<()> {
    if owner {
        fixture_review::write_console(&reply)
    } else {
        fixture_review::write_native(&mut io::stdout().lock(), reply)
    }
}

fn read(owner: bool) -> io::Result<Option<Control>> {
    let mut input = io::stdin().lock();
    if owner {
        return fixture_review::read_console(&mut input);
    }
    fixture_review::read_native_body(&mut input)?
        .map(|body| serde_json::from_slice(&body).map_err(|_| io::ErrorKind::InvalidData.into()))
        .transpose()
}

pub(super) fn run(owner: bool) -> io::Result<()> {
    let logon = installed_pipe::local_logon()?;
    let gate = Arc::new(Approval::new(Instant::now() + LIFETIME));
    let (tx, rx) = mpsc::channel(1);
    let (stop, stopped) = oneshot::channel();
    let input_gate = gate.clone();
    std::thread::spawn(move || {
        let mut cancelled = false;
        while let Ok(Some(command)) = read(owner) {
            if matches!(command, Control::Cancel {}) {
                cancelled = true;
                break;
            }
            if matches!(command, Control::Ping {} | Control::Status {})
                && (owner || !input_gate.active(Instant::now))
            {
                if send(owner, Reply::Denied).is_err() {
                    break;
                }
                continue;
            }
            if tx.try_send(command).is_err() {
                break;
            }
        }
        input_gate.revoke();
        let _ = stop.send(cancelled);
    });
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?
        .block_on(async {
            let session = Box::pin(session(owner, &logon, gate.clone(), rx));
            let result = timeout(LIFETIME, select(stopped, session)).await;
            gate.revoke();
            match result? {
                Either::Left((Ok(true), _)) => send(owner, Reply::Cancelled),
                Either::Left(_) => Ok(()),
                Either::Right((result, _)) => result,
            }
        })
}

fn live(gate: &Approval) -> io::Result<()> {
    if gate.active(Instant::now) {
        Ok(())
    } else {
        Err(io::ErrorKind::PermissionDenied.into())
    }
}

// Serialize each nonblocking write poll with revocation. Never hold the gate across a wait.
async fn publish(gate: &Approval, write: impl Future<Output = io::Result<()>>) -> io::Result<()> {
    let mut write = std::pin::pin!(write);
    std::future::poll_fn(|cx| {
        gate.while_active(|| write.as_mut().poll(cx))
            .unwrap_or(std::task::Poll::Ready(Err(
                io::ErrorKind::PermissionDenied.into()
            )))
    })
    .await
}

async fn session(
    owner: bool,
    logon: &str,
    gate: Arc<Approval>,
    mut rx: Commands,
) -> io::Result<()> {
    let role = if owner { Role::Service } else { Role::Adapter };
    let (identity, local) = enrollment_identity::generate(role)?;
    let mut review = Review::new(role, local, gate.clone());
    let approved = loop {
        let reply = match rx.recv().await.ok_or(io::ErrorKind::UnexpectedEof)? {
            Control::Offer {} => review.offer(),
            Control::Import { pem } => review.import(&pem),
            Control::Approve { leaf, issuer } if review.approve(&leaf, &issuer) => {
                break review
                    .take_approved_peer()
                    .ok_or(io::ErrorKind::PermissionDenied)?;
            }
            _ => Reply::Denied,
        };
        send(owner, reply)?;
    };
    if owner {
        let config = tls::server_config(roots(&approved)?, identity)?;
        let pipe = windows_pipe::listen(NAME, &installed_pipe::descriptor(logon)?)?;
        send(true, Reply::Approved)?;
        windows_pipe::accept(&pipe).await?;
        let peer = Peer::verify(pipe.as_raw_handle(), true, logon)?;
        let mut stream = timeout(
            HANDSHAKE_LIMIT,
            TlsAcceptor::from(Arc::new(config)).accept(pipe),
        )
        .await??;
        peer.recheck(stream.get_ref().0.as_raw_handle(), true)?;
        require_peer(stream.get_ref().1.peer_certificates(), &approved, &gate)?;
        send(true, Reply::Admitted)?;
        loop {
            let Some(body) = tls::read_frame(&mut stream).await? else {
                return Ok(());
            };
            peer.recheck(stream.get_ref().0.as_raw_handle(), true)?;
            live(&gate)?;
            let reply = fixed_reply(&body)?;
            peer.recheck(stream.get_ref().0.as_raw_handle(), true)?;
            live(&gate)?;
            timeout(
                HANDSHAKE_LIMIT,
                publish(&gate, tls::write_frame(&mut stream, &reply)),
            )
            .await??;
        }
    }
    let config = tls::client_config(roots(&approved)?, Some(identity))?;
    let address = tls::SERVER_NAME.try_into().map_err(io::Error::other)?;
    let pipe = windows_pipe::connect(NAME)?;
    let peer = Peer::verify(pipe.as_raw_handle(), false, logon)?;
    let mut stream = timeout(
        HANDSHAKE_LIMIT,
        TlsConnector::from(Arc::new(config)).connect(address, pipe),
    )
    .await??;
    peer.recheck(stream.get_ref().0.as_raw_handle(), false)?;
    require_peer(stream.get_ref().1.peer_certificates(), &approved, &gate)?;
    send(false, Reply::Approved)?;
    loop {
        // Peer EOF or unsolicited data retires this port, even while the UI is idle.
        let command =
            match select(Box::pin(tls::read_frame(&mut stream)), Box::pin(rx.recv())).await {
                Either::Left(_) => return Ok(()),
                Either::Right((command, _)) => command.ok_or(io::ErrorKind::UnexpectedEof)?,
            };
        let (op, id) = match command {
            Control::Ping {} => ("ping", "installed-ping"),
            Control::Status {} => ("status", "installed-status"),
            _ => return Err(io::ErrorKind::InvalidInput.into()),
        };
        let body =
            serde_json::to_vec(&serde_json::json!({"version":1,"id":id,"op":op,"payload":{}}))?;
        peer.recheck(stream.get_ref().0.as_raw_handle(), false)?;
        live(&gate)?;
        let response = timeout(HANDSHAKE_LIMIT, async {
            publish(&gate, tls::write_frame(&mut stream, &body)).await?;
            tls::read_frame(&mut stream).await
        })
        .await??
        .ok_or(io::ErrorKind::UnexpectedEof)?;
        let reply = match parse_response(&response) {
            Ok(Response::Success(r))
                if op == "ping" && r.id == id && matches!(r.result, SyntheticResult::Pong) =>
            {
                Reply::Result {
                    result: SyntheticResult::Pong,
                }
            }
            Ok(Response::Failure(r))
                if op == "status" && r.id == id && r.error.code == ErrorCode::VaultLocked =>
            {
                Reply::Locked
            }
            _ => return Err(io::ErrorKind::InvalidData.into()),
        };
        peer.recheck(stream.get_ref().0.as_raw_handle(), false)?;
        gate.while_active(|| send(false, reply))
            .ok_or(io::ErrorKind::PermissionDenied)??;
    }
}

fn fixed_reply(body: &[u8]) -> io::Result<Vec<u8>> {
    let request = parse_request(body).map_err(|_| io::ErrorKind::InvalidData)?;
    let id = request.id;
    let value = match request.op {
        Operation::Ping => serde_json::json!({"version":1,"id":id,"ok":true,"result":"pong"}),
        Operation::Status => {
            serde_json::json!({"version":1,"id":id,"ok":false,"error":{"code":ErrorCode::VaultLocked,"message":ErrorCode::VaultLocked.message()}})
        }
    };
    Ok(serde_json::to_vec(&value)?)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn revocation_interrupts_a_pending_write() {
        use std::task::{Context, Poll, Waker};
        let gate = Approval::new(Instant::now() + LIFETIME);
        assert!(gate.review("leaf", "issuer", Instant::now));
        assert!(gate.approve("leaf", "issuer", Instant::now));
        assert!(gate.consume("leaf", "issuer", Instant::now));
        let mut cx = Context::from_waker(Waker::noop());
        let mut first = true;
        let write = std::future::poll_fn(|_| {
            assert!(first, "revoked write was polled again");
            first = false;
            Poll::Pending
        });
        let mut pending = std::pin::pin!(publish(&gate, write));
        assert!(pending.as_mut().poll(&mut cx).is_pending());
        gate.revoke();
        assert!(
            matches!(pending.as_mut().poll(&mut cx), Poll::Ready(Err(e)) if e.kind()==io::ErrorKind::PermissionDenied)
        );
    }
    #[test]
    fn fixed_status_cannot_return_an_unlocked_result() -> io::Result<()> {
        let reply =
            fixed_reply(br#"{"version":1,"id":"installed-status","op":"status","payload":{}}"#)?;
        assert!(
            matches!(parse_response(&reply),Ok(Response::Failure(r)) if r.error.code==ErrorCode::VaultLocked && r.id=="installed-status")
        );
        assert!(fixed_reply(br#"{"version":1,"id":"bad","op":"unlock","payload":{}}"#).is_err());
        assert!(
            fixed_reply(br#"{"version":1,"id":"bad","op":"status","payload":{"extra":1}}"#)
                .is_err()
        );
        Ok(())
    }

    #[test]
    fn approval_and_certificate_boundaries() -> io::Result<()> {
        crate::enrollment_gate::checks()?;
        enrollment_identity::checks()
    }
}
