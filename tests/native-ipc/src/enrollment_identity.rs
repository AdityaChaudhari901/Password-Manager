use std::{fmt::Write as _, io, str::Lines};

use base64::{Engine as _, engine::general_purpose::STANDARD};
use rcgen::{
    BasicConstraints, CertificateParams, CertifiedIssuer, ExtendedKeyUsagePurpose, IsCa, KeyPair,
    KeyUsagePurpose,
};
use rustls::pki_types::{CertificateDer, UnixTime};
use sha2::{Digest, Sha256};
use time::{Duration, OffsetDateTime};
use webpki::{EndEntityCert, ExtendedKeyUsageValidator, KeyPurposeIdIter, KeyUsage};
use zeroize::Zeroizing;

use crate::fixture_tls::{Identity, SERVER_NAME, fixture_provider};

const MAX_PEM_BYTES: usize = 4096;
const PEM_BEGIN: &str = "-----BEGIN CERTIFICATE-----";
const PEM_END: &str = "-----END CERTIFICATE-----";

#[derive(Clone, Copy, Debug, Eq, PartialEq, serde::Serialize)]
#[serde(rename_all = "lowercase")]
pub(super) enum Role {
    Adapter,
    Service,
}

impl ExtendedKeyUsageValidator for Role {
    fn validate(&self, mut usages: KeyPurposeIdIter<'_, '_>) -> Result<(), webpki::Error> {
        let expected = match self {
            Self::Adapter => KeyUsage::CLIENT_AUTH_REPR,
            Self::Service => KeyUsage::SERVER_AUTH_REPR,
        };
        match usages.next().transpose()? {
            Some(usage) if usage.to_decoded_oid() == expected && usages.next().is_none() => Ok(()),
            _ => Err(webpki::Error::ExtensionValueInvalid),
        }
    }
}

#[derive(Clone)]
pub(super) struct Peer {
    pub(super) leaf: Vec<u8>,
    pub(super) issuer: Vec<u8>,
    pub(super) leaf_fingerprint: String,
    pub(super) issuer_fingerprint: String,
}

impl Peer {
    fn from_der(leaf: Vec<u8>, issuer: Vec<u8>) -> Self {
        Self {
            leaf_fingerprint: fingerprint(&leaf),
            issuer_fingerprint: fingerprint(&issuer),
            leaf,
            issuer,
        }
    }

    pub(super) fn pem(&self) -> String {
        let mut pem = String::new();
        for der in [&self.leaf, &self.issuer] {
            pem.push_str(PEM_BEGIN);
            pem.push('\n');
            let encoded = STANDARD.encode(der);
            for start in (0..encoded.len()).step_by(64) {
                pem.push_str(&encoded[start..(start + 64).min(encoded.len())]);
                pem.push('\n');
            }
            pem.push_str(PEM_END);
            pem.push('\n');
        }
        pem
    }
}

pub(super) fn generate(role: Role) -> io::Result<(Identity, Peer)> {
    let (names, usage) = match role {
        Role::Adapter => (Vec::new(), ExtendedKeyUsagePurpose::ClientAuth),
        Role::Service => (
            vec![SERVER_NAME.to_owned()],
            ExtendedKeyUsagePurpose::ServerAuth,
        ),
    };
    issue(names, vec![usage])
}

fn issue(names: Vec<String>, usages: Vec<ExtendedKeyUsagePurpose>) -> io::Result<(Identity, Peer)> {
    let now = OffsetDateTime::now_utc();
    let certificate_params = |names: Vec<String>| -> Result<CertificateParams, rcgen::Error> {
        let mut params = CertificateParams::new(names)?;
        params.not_before = now - Duration::minutes(1);
        params.not_after = now + Duration::minutes(10);
        Ok(params)
    };
    let mut issuer_params = certificate_params(Vec::new()).map_err(generation_error)?;
    issuer_params.is_ca = IsCa::Ca(BasicConstraints::Constrained(0));
    issuer_params.key_usages = vec![KeyUsagePurpose::KeyCertSign];
    let issuer_key = Zeroizing::new(KeyPair::generate().map_err(generation_error)?);
    let issuer =
        CertifiedIssuer::self_signed(issuer_params, &*issuer_key).map_err(generation_error)?;

    let mut leaf_params = certificate_params(names).map_err(generation_error)?;
    leaf_params.key_usages = vec![KeyUsagePurpose::DigitalSignature];
    leaf_params.extended_key_usages = usages;
    let key = Zeroizing::new(KeyPair::generate().map_err(generation_error)?);
    let leaf = leaf_params
        .signed_by(&*key, &issuer)
        .map_err(generation_error)?;
    let peer = Peer::from_der(leaf.der().to_vec(), issuer.der().to_vec());
    let identity = Identity {
        certificate: peer.leaf.clone(),
        key: key.serialize_der(),
    };
    Ok((identity, peer))
}

pub(super) fn import(pem: &str, expected: Role) -> io::Result<Peer> {
    if pem.len() > MAX_PEM_BYTES {
        return Err(io::ErrorKind::InvalidData.into());
    }
    let mut lines = pem.lines();
    let leaf = read_certificate(&mut lines)?;
    let issuer = read_certificate(&mut lines)?;
    if lines.any(|line| !line.trim_ascii().is_empty()) || leaf == issuer {
        return Err(io::ErrorKind::InvalidData.into());
    }

    let issuer_der = CertificateDer::from(issuer.as_slice());
    let anchor = webpki::anchor_from_trusted_cert(&issuer_der).map_err(invalid)?;
    let leaf_der = CertificateDer::from(leaf.as_slice());
    let certificate = EndEntityCert::try_from(&leaf_der).map_err(invalid)?;
    certificate
        .verify_for_usage(
            fixture_provider().signature_verification_algorithms.all,
            &[anchor],
            &[],
            UnixTime::now(),
            expected,
            None,
            None,
        )
        .map_err(invalid)?;
    if expected == Role::Service {
        let name = SERVER_NAME.try_into().map_err(invalid)?;
        certificate
            .verify_is_valid_for_subject_name(&name)
            .map_err(invalid)?;
    }
    Ok(Peer::from_der(leaf, issuer))
}

fn read_certificate(lines: &mut Lines<'_>) -> io::Result<Vec<u8>> {
    if lines.find(|line| !line.trim_ascii().is_empty()) != Some(PEM_BEGIN) {
        return Err(io::ErrorKind::InvalidData.into());
    }
    let mut encoded = String::new();
    for line in lines {
        if line == PEM_END {
            return STANDARD.decode(encoded).map_err(invalid);
        }
        encoded.push_str(line);
    }
    Err(io::ErrorKind::InvalidData.into())
}

fn fingerprint(der: &[u8]) -> String {
    let mut fingerprint = String::with_capacity(64);
    for byte in Sha256::digest(der) {
        write!(fingerprint, "{byte:02x}").expect("writing to a String cannot fail");
    }
    fingerprint
}

fn generation_error(_: rcgen::Error) -> io::Error {
    io::Error::other("synthetic enrollment certificate generation failed")
}

fn invalid(_: impl Sized) -> io::Error {
    io::ErrorKind::InvalidData.into()
}

#[cfg(test)]
pub(super) fn checks() -> io::Result<()> {
    let (_, adapter) = generate(Role::Adapter)?;
    let (_, service) = generate(Role::Service)?;
    let adapter_pem = adapter.pem();
    let service_pem = service.pem();
    let imported = import(&adapter_pem.replace('\n', "\r\n"), Role::Adapter)?;
    assert_eq!(imported.leaf, adapter.leaf);
    assert_eq!(imported.issuer, adapter.issuer);
    assert_eq!(imported.leaf_fingerprint, adapter.leaf_fingerprint);
    assert_eq!(imported.issuer_fingerprint, adapter.issuer_fingerprint);
    assert_ne!(adapter.issuer_fingerprint, service.issuer_fingerprint);
    let exact_limit = format!("{service_pem}{}", " ".repeat(4096 - service_pem.len()));
    assert_eq!(import(&exact_limit, Role::Service)?.leaf, service.leaf);
    assert!(import(&format!("{exact_limit} "), Role::Service).is_err());
    assert!(import(&adapter_pem, Role::Service).is_err());
    assert!(import(&service_pem, Role::Adapter).is_err());
    let (_, wrong_name) = issue(
        vec!["wrong-service.fixture.invalid".into()],
        vec![ExtendedKeyUsagePurpose::ServerAuth],
    )?;
    assert!(import(&wrong_name.pem(), Role::Service).is_err());
    for usages in [
        vec![],
        vec![
            ExtendedKeyUsagePurpose::ClientAuth,
            ExtendedKeyUsagePurpose::ServerAuth,
        ],
    ] {
        let (_, unrestricted) = issue(vec![SERVER_NAME.into()], usages)?;
        assert!(import(&unrestricted.pem(), Role::Service).is_err());
        assert!(import(&unrestricted.pem(), Role::Adapter).is_err());
    }

    let mixed = Peer {
        issuer: service.issuer,
        ..adapter.clone()
    };
    assert!(import(&mixed.pem(), Role::Adapter).is_err());
    let first_end = adapter_pem.find(PEM_END).expect("exported leaf end") + PEM_END.len();
    let first_block = &adapter_pem[..first_end];
    let issuer_block = &adapter_pem[first_end..];
    for malformed in [
        first_block.to_owned(),
        format!("{adapter_pem}{first_block}"),
        format!("{issuer_block}\n{first_block}"),
        format!("{first_block}\n{first_block}"),
        format!("{adapter_pem}trailing text"),
        adapter_pem.replacen("CERTIFICATE", "PRIVATE KEY", 1),
        format!("{PEM_BEGIN}\nAAAA\n{PEM_END}{issuer_block}"),
    ] {
        assert!(import(&malformed, Role::Adapter).is_err());
    }
    assert_eq!(
        fingerprint(b"hello world"),
        "b94d27b9934d3e08a52e52d7da7dabfac484efe37a5380ee9088f7ace2efcde9"
    );
    Ok(())
}
