use std::{
    io::{self, BufRead, BufReader, Write},
    os::windows::process::CommandExt,
    process::{Child, ChildStdin, Command, Stdio},
    sync::mpsc::{self, Receiver},
    thread,
    time::{Duration, Instant},
};

use rcgen::{
    BasicConstraints, CertificateParams, CertifiedIssuer, ExtendedKeyUsagePurpose, IsCa, KeyPair,
    KeyUsagePurpose,
};
use time::{Duration as CertificateDuration, OffsetDateTime};
use windows_sys::Win32::System::Threading::CREATE_NO_WINDOW;

use crate::{
    endpoint::{Identity, SERVER_NAME, Setup},
    pipe,
};

const WAIT: Duration = Duration::from_secs(12);

pub(super) fn run() -> io::Result<()> {
    let approved = Credentials::new()?;
    exchange(&pipe::new_name(), &approved)?;
    println!("Expected peers exchanged both synthetic requests.");

    let unrelated = Credentials::new()?;
    let substituted = issue(&approved.issuer, None)?;
    deny_client(&pipe::new_name(), &approved, None, None, "handshake-denied")?;
    deny_client(
        &pipe::new_name(),
        &approved,
        Some(&unrelated.client),
        Some(&unrelated.client),
        "handshake-denied",
    )?;
    deny_client(
        &pipe::new_name(),
        &approved,
        Some(&substituted),
        None,
        "pin-denied",
    )?;
    deny_server(
        &approved,
        issue(&approved.issuer, Some(SERVER_NAME))?,
        false,
        "pin-denied",
    )?;
    deny_server(
        &approved,
        issue(&unrelated.issuer, Some(SERVER_NAME))?,
        true,
        "handshake-denied",
    )?;
    deny_server(
        &approved,
        issue(&approved.issuer, Some("other-vault-fixture.invalid"))?,
        true,
        "handshake-denied",
    )?;
    println!(
        "Missing client identity, untrusted issuers, substituted certificates and a wrong server name were denied."
    );

    handshake_deadline(&approved)?;
    revoke_and_restart(&approved)?;
    println!(
        "Handshake timeout, revocation and restart closed stale channels and rejected stale trust."
    );
    Ok(())
}

fn exchange(name: &str, approved: &Credentials) -> io::Result<()> {
    let mut server = Fixture::start("server", &approved.server_setup(name))?;
    server.expect("listening")?;
    let mut client = Fixture::start(
        "client",
        &approved.client_setup(name, Some(&approved.client)),
    )?;
    client.expect("reply")?;
    client.expect("reply")?;
    client.expect("exchanged")?;
    client.finish()?;
    server.expect("ping")?;
    server.expect("status")?;
    server.expect("closed")?;
    server.finish()
}

fn deny_client(
    name: &str,
    approved: &Credentials,
    identity: Option<&Identity>,
    expected: Option<&Identity>,
    denial: &str,
) -> io::Result<()> {
    let mut setup = approved.server_setup(name);
    if let Some(expected) = expected {
        setup.peer = expected.certificate.clone();
    }
    let mut server = Fixture::start("server", &setup)?;
    server.expect("listening")?;
    let mut client = Fixture::start("client", &approved.client_setup(name, identity))?;
    server.expect(denial)?;
    client.expect_one_of(&["handshake-denied", "denied"])?;
    server.finish()?;
    client.finish()
}

fn deny_server(
    approved: &Credentials,
    identity: Identity,
    pin: bool,
    denial: &str,
) -> io::Result<()> {
    let name = pipe::new_name();
    let mut server_setup = approved.server_setup(&name);
    let mut client_setup = approved.client_setup(&name, Some(&approved.client));
    if pin {
        client_setup.peer = identity.certificate.clone();
    }
    server_setup.identity = Some(identity);
    let mut server = Fixture::start("server", &server_setup)?;
    server.expect("listening")?;
    let mut client = Fixture::start("client", &client_setup)?;
    client.expect(denial)?;
    server.expect_one_of(&["closed", "handshake-denied"])?;
    client.finish()?;
    server.finish()
}

fn handshake_deadline(approved: &Credentials) -> io::Result<()> {
    let name = pipe::new_name();
    let mut server = Fixture::start("server", &approved.server_setup(&name))?;
    server.expect("listening")?;
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?;
    let _idle_pipe = runtime.block_on(async { pipe::connect(&name) })?;
    server.expect("expired")?;
    server.finish()
}

fn revoke_and_restart(approved: &Credentials) -> io::Result<()> {
    let name = pipe::new_name();
    let mut server = Fixture::start("server", &approved.server_setup(&name))?;
    server.expect("listening")?;
    let mut client = Fixture::start(
        "hold",
        &approved.client_setup(&name, Some(&approved.client)),
    )?;
    client.expect("reply")?;
    client.expect("reply")?;
    client.expect("exchanged")?;
    server.expect("ping")?;
    server.expect("status")?;
    drop(server.control.take());
    server.expect("revoked")?;
    client.expect("closed")?;
    server.finish()?;
    client.finish()?;

    let fresh = Credentials::new()?;
    deny_client(
        &name,
        &fresh,
        Some(&approved.client),
        Some(&approved.client),
        "handshake-denied",
    )?;
    exchange(&name, &fresh)
}

struct Credentials {
    issuer: CertifiedIssuer<'static, KeyPair>,
    server: Identity,
    client: Identity,
}

impl Credentials {
    fn new() -> io::Result<Self> {
        let mut params = certificate_params(Vec::new())?;
        params.is_ca = IsCa::Ca(BasicConstraints::Constrained(0));
        params.key_usages = vec![KeyUsagePurpose::KeyCertSign];
        let issuer = CertifiedIssuer::self_signed(params, key_pair()?).map_err(cert_error)?;
        let server = issue(&issuer, Some(SERVER_NAME))?;
        let client = issue(&issuer, None)?;
        Ok(Self {
            issuer,
            server,
            client,
        })
    }

    fn server_setup(&self, pipe: &str) -> Setup {
        Setup {
            pipe: pipe.into(),
            root: self.issuer.der().to_vec(),
            identity: Some(self.server.clone()),
            peer: self.client.certificate.clone(),
        }
    }

    fn client_setup(&self, pipe: &str, identity: Option<&Identity>) -> Setup {
        Setup {
            pipe: pipe.into(),
            root: self.issuer.der().to_vec(),
            identity: identity.cloned(),
            peer: self.server.certificate.clone(),
        }
    }
}

fn certificate_params(names: Vec<String>) -> io::Result<CertificateParams> {
    let mut params = CertificateParams::new(names).map_err(cert_error)?;
    let now = OffsetDateTime::now_utc();
    params.not_before = now - CertificateDuration::minutes(1);
    params.not_after = now + CertificateDuration::minutes(10);
    Ok(params)
}

fn key_pair() -> io::Result<KeyPair> {
    KeyPair::generate().map_err(cert_error)
}

fn issue(issuer: &CertifiedIssuer<'_, KeyPair>, server_name: Option<&str>) -> io::Result<Identity> {
    let (names, usage) = match server_name {
        Some(name) => (vec![name.to_owned()], ExtendedKeyUsagePurpose::ServerAuth),
        None => (Vec::new(), ExtendedKeyUsagePurpose::ClientAuth),
    };
    let mut params = certificate_params(names)?;
    params.key_usages = vec![KeyUsagePurpose::DigitalSignature];
    params.extended_key_usages = vec![usage];
    let key = key_pair()?;
    let certificate = params.signed_by(&key, issuer).map_err(cert_error)?;
    Ok(Identity {
        certificate: certificate.der().to_vec(),
        key: key.serialize_der(),
    })
}

fn cert_error(_: rcgen::Error) -> io::Error {
    io::Error::other("synthetic certificate generation failed")
}

struct Fixture {
    child: Child,
    control: Option<ChildStdin>,
    events: Receiver<String>,
}

impl Fixture {
    fn start(role: &str, setup: &Setup) -> io::Result<Self> {
        let mut child = Command::new(std::env::current_exe()?)
            .arg("--native-ipc-child")
            .arg(role)
            .creation_flags(CREATE_NO_WINDOW)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()?;
        let control = child.stdin.take();
        let output = child.stdout.take().expect("fixture stdout is piped");
        let (send, events) = mpsc::channel();
        let mut fixture = Self {
            child,
            control,
            events,
        };
        thread::spawn(move || {
            for line in BufReader::new(output).lines().map_while(Result::ok) {
                if send.send(line).is_err() {
                    break;
                }
            }
        });
        let control = fixture.control.as_mut().expect("fixture stdin is piped");
        setup.write(control)?;
        control.flush()?;
        Ok(fixture)
    }

    fn expect(&self, expected: &str) -> io::Result<()> {
        self.expect_one_of(&[expected])
    }

    fn expect_one_of(&self, expected: &[&str]) -> io::Result<()> {
        let event = self.events.recv_timeout(WAIT).map_err(io::Error::other)?;
        if expected.contains(&event.as_str()) {
            Ok(())
        } else {
            Err(io::Error::other(format!(
                "expected {expected:?}, observed {event:?}"
            )))
        }
    }

    fn finish(&mut self) -> io::Result<()> {
        let until = Instant::now() + WAIT;
        loop {
            if let Some(status) = self.child.try_wait()? {
                return if status.success() {
                    Ok(())
                } else {
                    Err(io::Error::other(status.to_string()))
                };
            }
            if Instant::now() >= until {
                return Err(io::ErrorKind::TimedOut.into());
            }
            thread::sleep(Duration::from_millis(10));
        }
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        if matches!(self.child.try_wait(), Ok(None)) {
            let _ = self.child.kill();
            let _ = self.child.wait();
        }
    }
}
