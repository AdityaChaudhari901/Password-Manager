use password_manager_protocol::native_frame;
use rustls::{
    ClientConfig, RootCertStore, ServerConfig,
    client::Resumption,
    crypto::{CryptoProvider, ring},
    pki_types::{CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer},
    server::WebPkiClientVerifier,
    version::TLS13,
};
use serde::{Deserialize, Serialize};
use std::{io, sync::Arc, time::Duration};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};
use zeroize::{Zeroize, Zeroizing};
pub(super) const SERVER_NAME: &str = "vault-fixture.invalid";
pub(super) const HANDSHAKE_LIMIT: Duration = Duration::from_secs(3);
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
