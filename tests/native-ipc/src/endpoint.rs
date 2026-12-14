use std::{
    future::{Future, ready},
    io::{self, Read, Write},
    sync::Arc,
    thread,
    time::Duration,
};

use futures_util::future::{Either, select};
use password_manager_protocol::{
    Operation, Response, Success, SyntheticResult, VERSION, native_frame, parse_request,
    parse_response,
};
use rustls::{
    ClientConfig, RootCertStore, ServerConfig,
    client::Resumption,
    crypto::{CryptoProvider, ring},
    pki_types::{CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer},
    server::WebPkiClientVerifier,
    version::TLS13,
};
use serde::{Deserialize, Serialize};
use tokio::{
    io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt},
    sync::watch,
    time::timeout,
};
use tokio_rustls::{TlsAcceptor, TlsConnector};
use zeroize::{Zeroize, Zeroizing};

use crate::pipe;

pub(super) const SERVER_NAME: &str = "vault-fixture.invalid";
pub(super) const HANDSHAKE_LIMIT: Duration = Duration::from_secs(3);
const IO_LIMIT: Duration = Duration::from_secs(5);
const MAX_CONTROL_BYTES: usize = 16 * 1024;

#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Identity {
    pub(super) certificate: Vec<u8>,
    pub(super) key: Vec<u8>,
}

impl Drop for Identity {
    fn drop(&mut self) {
        self.key.zeroize();
    }
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Setup {
    pub(super) pipe: String,
    pub(super) root: Vec<u8>,
    pub(super) identity: Option<Identity>,
    pub(super) peer: Vec<u8>,
}

impl Setup {
    pub(super) fn write(&self, output: &mut impl Write) -> io::Result<()> {
        let bytes = Zeroizing::new(serde_json::to_vec(self).map_err(invalid)?);
        if bytes.len() > MAX_CONTROL_BYTES {
            return Err(io::ErrorKind::InvalidData.into());
        }
        output.write_all(&(bytes.len() as u32).to_le_bytes())?;
        output.write_all(&bytes)
    }

    fn read(input: &mut impl Read) -> io::Result<Self> {
        let mut prefix = [0; 4];
        input.read_exact(&mut prefix)?;
        let length = u32::from_le_bytes(prefix) as usize;
        if !(1..=MAX_CONTROL_BYTES).contains(&length) {
            return Err(io::ErrorKind::InvalidData.into());
        }
        let mut bytes = Zeroizing::new(vec![0; length]);
        input.read_exact(&mut bytes)?;
        serde_json::from_slice(&bytes).map_err(invalid)
    }

    fn roots(&self) -> io::Result<RootCertStore> {
        let mut roots = RootCertStore::empty();
        roots
            .add(CertificateDer::from(self.root.clone()))
            .map_err(invalid)?;
        Ok(roots)
    }
}

pub(super) fn child(role: &str) -> io::Result<()> {
    let mut setup = Setup::read(&mut io::stdin().lock())?;
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?;
    runtime.block_on(async {
        if role == "server" {
            let (signal, revoked) = watch::channel(false);
            thread::spawn(move || {
                let mut byte = [0; 1];
                let _ = io::stdin().lock().read(&mut byte);
                signal.send_replace(true);
            });
            let dispatch = revoked.clone();
            emit(until_revoked(revoked, server(&mut setup, dispatch)).await?)
        } else if matches!(role, "client" | "hold") {
            emit(client(&mut setup, role == "hold").await?)
        } else {
            Err(io::ErrorKind::InvalidInput.into())
        }
    })
}

async fn until_revoked(
    mut revoked: watch::Receiver<bool>,
    work: impl Future<Output = io::Result<&'static str>>,
) -> io::Result<&'static str> {
    match select(Box::pin(revoked.changed()), Box::pin(work)).await {
        Either::Left((_, unfinished)) => {
            drop(unfinished);
            Ok("revoked")
        }
        Either::Right((result, _)) => result,
    }
}

pub(super) async fn check_revocation_priority() -> io::Result<()> {
    let (signal, revoked) = watch::channel(false);
    signal.send_replace(true);
    assert_eq!(until_revoked(revoked, ready(Ok("ping"))).await?, "revoked");
    Ok(())
}

async fn server(setup: &mut Setup, revoked: watch::Receiver<bool>) -> io::Result<&'static str> {
    let roots = setup.roots()?;
    let identity = setup.identity.take().ok_or(io::ErrorKind::InvalidData)?;
    let config = server_config(roots, identity)?;
    let pipe = pipe::listen(&setup.pipe)?;
    emit("listening")?;
    match timeout(IO_LIMIT, pipe::accept(&pipe)).await {
        Ok(Ok(())) => {}
        Ok(Err(_)) => return Ok("pipe-denied"),
        Err(_) => return Ok("expired"),
    }
    let mut stream = match timeout(
        HANDSHAKE_LIMIT,
        TlsAcceptor::from(Arc::new(config)).accept(pipe),
    )
    .await
    {
        Ok(Ok(stream)) => stream,
        Ok(Err(_)) => return Ok("handshake-denied"),
        Err(_) => return Ok("expired"),
    };
    if !matches_peer(stream.get_ref().1.peer_certificates(), &setup.peer) {
        return Ok("pin-denied");
    }

    loop {
        let body = match timeout(IO_LIMIT, read_frame(&mut stream)).await {
            Ok(Ok(Some(body))) => body,
            Ok(Ok(None)) => return Ok("closed"),
            Ok(Err(error)) if closed(&error) => return Ok("closed"),
            Ok(Err(_)) => return Ok("denied"),
            Err(_) => return Ok("expired"),
        };
        let request = match parse_request(&body) {
            Ok(request) => request,
            Err(_) => return Ok("denied"),
        };
        let (event, result) = match request.op {
            Operation::Ping => ("ping", SyntheticResult::Pong),
            Operation::Status => ("status", SyntheticResult::Synthetic),
        };
        {
            let admission = revoked.borrow();
            if *admission {
                return Ok("revoked");
            }
            emit(event)?;
        }
        let response = Success {
            version: VERSION,
            id: request.id,
            ok: true,
            result,
        };
        let body = serde_json::to_vec(&response).map_err(invalid)?;
        timeout(IO_LIMIT, write_frame(&mut stream, &body)).await??;
    }
}

async fn client(setup: &mut Setup, hold: bool) -> io::Result<&'static str> {
    let config = client_config(setup.roots()?, setup.identity.take())?;
    let address = SERVER_NAME.try_into().map_err(invalid)?;
    let pipe = pipe::connect(&setup.pipe)?;
    let mut stream = match timeout(
        HANDSHAKE_LIMIT,
        TlsConnector::from(Arc::new(config)).connect(address, pipe),
    )
    .await
    {
        Ok(Ok(stream)) => stream,
        _ => return Ok("handshake-denied"),
    };
    if !matches_peer(stream.get_ref().1.peer_certificates(), &setup.peer) {
        return Ok("pin-denied");
    }

    if !matches!(timeout(IO_LIMIT, exchange(&mut stream)).await, Ok(Ok(()))) {
        return Ok("denied");
    }
    if !hold {
        timeout(IO_LIMIT, stream.shutdown()).await??;
        return Ok("exchanged");
    }

    emit("exchanged")?;
    match timeout(IO_LIMIT, read_frame(&mut stream)).await {
        Ok(Ok(None)) => Ok("closed"),
        Ok(Err(error)) if closed(&error) => Ok("closed"),
        _ => Err(io::ErrorKind::InvalidData.into()),
    }
}

async fn exchange(stream: &mut (impl AsyncRead + AsyncWrite + Unpin)) -> io::Result<()> {
    let requests = [
        (
            br#"{"version":1,"id":"fixture-ping","op":"ping","payload":{}}"#.as_slice(),
            "fixture-ping",
        ),
        (
            br#"{"version":1,"id":"fixture-status","op":"status","payload":{}}"#.as_slice(),
            "fixture-status",
        ),
    ];
    for (body, id) in requests {
        write_frame(stream, body).await?;
        let reply = read_frame(stream)
            .await?
            .ok_or(io::ErrorKind::UnexpectedEof)?;
        emit("reply")?;
        match parse_response(&reply) {
            Ok(Response::Success(value))
                if value.id == id
                    && matches!(
                        (id, &value.result),
                        ("fixture-ping", SyntheticResult::Pong)
                            | ("fixture-status", SyntheticResult::Synthetic)
                    ) => {}
            _ => return Err(io::ErrorKind::InvalidData.into()),
        }
    }
    Ok(())
}

pub(super) async fn read_frame(
    input: &mut (impl AsyncRead + Unpin),
) -> io::Result<Option<Vec<u8>>> {
    let mut prefix = [0; 4];
    if input.read(&mut prefix[..1]).await? == 0 {
        return Ok(None);
    }
    input.read_exact(&mut prefix[1..]).await?;
    let length = native_frame::body_length(prefix)?;
    let mut body = vec![0; length];
    input.read_exact(&mut body).await?;
    Ok(Some(body))
}

pub(super) async fn write_frame(
    output: &mut (impl AsyncWrite + Unpin),
    body: &[u8],
) -> io::Result<()> {
    let mut frame = Zeroizing::new(Vec::new());
    native_frame::write(&mut *frame, body)?;
    output.write_all(&frame).await?;
    output.flush().await
}

impl Identity {
    fn into_tls(mut self) -> (Vec<CertificateDer<'static>>, PrivateKeyDer<'static>) {
        let chain = vec![CertificateDer::from(std::mem::take(&mut self.certificate))];
        let key = PrivatePkcs8KeyDer::from(std::mem::take(&mut self.key));
        (chain, key.into())
    }
}

pub(super) fn matches_peer(presented: Option<&[CertificateDer<'_>]>, expected: &[u8]) -> bool {
    presented
        .and_then(|chain| chain.first())
        .is_some_and(|certificate| certificate.as_ref() == expected)
}

pub(super) fn fixture_provider() -> Arc<CryptoProvider> {
    #[allow(
        deprecated,
        reason = "Ring is the classical provider chosen for this disposable fixture"
    )]
    let provider = ring::default_provider();
    Arc::new(provider)
}

pub(super) fn closed(error: &io::Error) -> bool {
    matches!(
        error.kind(),
        io::ErrorKind::UnexpectedEof | io::ErrorKind::BrokenPipe | io::ErrorKind::ConnectionReset
    )
}

pub(super) fn server_config(roots: RootCertStore, identity: Identity) -> io::Result<ServerConfig> {
    let provider = fixture_provider();
    let verifier =
        WebPkiClientVerifier::builder_with_provider(Arc::new(roots), Arc::clone(&provider))
            .build()
            .map_err(invalid)?;
    let (chain, key) = identity.into_tls();
    let mut config = ServerConfig::builder_with_provider(provider)
        .with_protocol_versions(&[&TLS13])
        .map_err(invalid)?
        .with_client_cert_verifier(verifier)
        .with_single_cert(chain, key)
        .map_err(invalid)?;
    config.send_tls13_tickets = 0;
    config.max_early_data_size = 0;
    Ok(config)
}

pub(super) fn client_config(
    roots: RootCertStore,
    identity: Option<Identity>,
) -> io::Result<ClientConfig> {
    let config = ClientConfig::builder_with_provider(fixture_provider())
        .with_protocol_versions(&[&TLS13])
        .map_err(invalid)?
        .with_root_certificates(roots);
    let mut config = match identity {
        Some(identity) => {
            let (chain, key) = identity.into_tls();
            config.with_client_auth_cert(chain, key).map_err(invalid)?
        }
        None => config.with_no_client_auth(),
    };
    config.resumption = Resumption::disabled();
    config.enable_early_data = false;
    Ok(config)
}

fn invalid(_: impl Sized) -> io::Error {
    io::ErrorKind::InvalidData.into()
}

fn emit(event: &str) -> io::Result<()> {
    let mut output = io::stdout().lock();
    writeln!(output, "{event}")?;
    output.flush()
}
