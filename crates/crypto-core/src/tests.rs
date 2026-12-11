use super::*;
use argon2::{AssociatedData, ParamsBuilder};
use serde_json::Value;

const PASSPHRASE: &[u8] = "  synthetic é\0  ".as_bytes();
const VAULT_ID: [u8; 16] = 0x00112233445566778899aabbccddeeff_u128.to_be_bytes();

fn synthetic_key() -> DatabaseKey {
    DatabaseKey(Zeroizing::new(*b"0123456789:;<=>?@ABCDEFGHIJKLMNO"))
}

fn hex(input: &str) -> Vec<u8> {
    assert_eq!(input.len() % 2, 0);
    (0..input.len())
        .step_by(2)
        .map(|index| u8::from_str_radix(&input[index..index + 2], 16).unwrap())
        .collect()
}

fn primitive_vectors() -> Value {
    serde_json::from_str(include_str!(
        "../../../tests/fixtures/crypto-primitives.json"
    ))
    .unwrap()
}

fn vector_bytes(vector: &Value, field: &str) -> Vec<u8> {
    hex(vector[field].as_str().unwrap())
}

#[test]
fn argon2id_matches_rfc_9106() {
    let vectors = primitive_vectors();
    let vector = &vectors["argon2id"];
    let expected = vector_bytes(vector, "tagHex");
    let number = |field: &str| u32::try_from(vector[field].as_u64().unwrap()).unwrap();
    assert_eq!(number("version"), 19);
    let params = ParamsBuilder::new()
        .m_cost(number("memoryKiB"))
        .t_cost(number("iterations"))
        .p_cost(number("parallelism"))
        .output_len(expected.len())
        .data(AssociatedData::new(&vector_bytes(vector, "associatedDataHex")).unwrap())
        .build()
        .unwrap();
    let mut blocks = vec![Block::default(); params.block_count()];
    let secret = vector_bytes(vector, "secretHex");
    let argon =
        Argon2::new_with_secret(&secret, Algorithm::Argon2id, Version::V0x13, params).unwrap();
    let mut output = vec![0; expected.len()];
    argon
        .hash_password_into_with_memory(
            &vector_bytes(vector, "passwordHex"),
            &vector_bytes(vector, "saltHex"),
            &mut output,
            &mut blocks,
        )
        .unwrap();
    assert_eq!(output, expected);
}

#[test]
fn aes_256_gcm_matches_nist() {
    let vectors = primitive_vectors();
    let vector = &vectors["aes256Gcm"];
    let cipher = Aes256Gcm::new_from_slice(&vector_bytes(vector, "keyHex")).unwrap();
    let nonce = Nonce::try_from(vector_bytes(vector, "nonceHex").as_slice()).unwrap();
    let associated_data = vector_bytes(vector, "associatedDataHex");
    let mut buffer = vector_bytes(vector, "plaintextHex");
    let tag = cipher
        .encrypt_inout_detached(&nonce, &associated_data, buffer.as_mut_slice().into())
        .unwrap();
    assert_eq!(buffer, vector_bytes(vector, "ciphertextHex"));
    assert_eq!(tag.as_slice(), vector_bytes(vector, "tagHex"));
}

fn reference_envelope() -> [u8; 109] {
    // Generated independently using Node crypto Argon2id and AES-256-GCM.
    hex(concat!(
        "504d574b0100112233445566778899aabbccddeeff000100000000000300000001",
        "101112131415161718191a1b1c1d1e1f202122232425262728292a2b",
        "baa2c9e4269ad52f2aa96ffa8e48601ddac58364f1d805dff26c8943667a3950",
        "5f4073e21a53606198a0a67d2b17431e",
    ))
    .try_into()
    .unwrap()
}

#[test]
fn v1_wrap_matches_independent_reference() {
    let wrapped = wrap_with_entropy(PASSPHRASE, &VAULT_ID, &synthetic_key(), |destination| {
        match destination.len() {
            16 => destination.copy_from_slice(&hex("101112131415161718191a1b1c1d1e1f")),
            12 => destination.copy_from_slice(&hex("202122232425262728292a2b")),
            _ => panic!("unexpected entropy request"),
        }
        Ok(())
    })
    .expect("wrap the synthetic key");
    assert_eq!(wrapped, reference_envelope());
}

#[test]
fn v1_unwrap_preserves_the_exact_passphrase_bytes() {
    let wrapped = reference_envelope();
    let key = unwrap_key(PASSPHRASE, &VAULT_ID, &wrapped).expect("exact synthetic passphrase");
    assert_eq!(key.as_bytes(), synthetic_key().as_bytes());
    for changed in [
        "synthetic é\0",
        "  synthetic e\u{0301}\0  ",
        "  synthetic é  ",
    ] {
        assert!(matches!(
            unwrap_key(changed.as_bytes(), &VAULT_ID, &wrapped),
            Err(CryptoError::Authentication)
        ));
    }
}

#[test]
fn unwrap_rejects_modified_salt_nonce_ciphertext_and_tag() {
    for index in [33, 49, 61, 108] {
        let mut modified = reference_envelope();
        modified[index] ^= 1;
        assert!(matches!(
            unwrap_key(PASSPHRASE, &VAULT_ID, &modified),
            Err(CryptoError::Authentication)
        ));
    }
}

#[test]
fn vault_identity_is_authenticated_even_if_the_modified_id_is_expected() {
    let mut modified = reference_envelope();
    let mut modified_id = VAULT_ID;
    modified_id[0] ^= 1;
    modified[5] ^= 1;
    assert!(matches!(
        unwrap_key(PASSPHRASE, &modified_id, &modified),
        Err(CryptoError::Authentication)
    ));
}

#[test]
fn malformed_envelopes_and_wrong_vaults_are_rejected_before_derivation() {
    let wrapped = reference_envelope();
    let assert_rejected = |envelope: &[u8], id: &[u8; 16]| {
        let result = unwrap_with_kdf(PASSPHRASE, id, envelope, |_, _| {
            panic!("invalid envelope reached Argon2")
        });
        assert!(matches!(result, Err(CryptoError::InvalidEnvelope)));
    };
    for length in 0..wrapped.len() {
        assert_rejected(&wrapped[..length], &VAULT_ID);
    }
    let mut oversized = wrapped.to_vec();
    oversized.push(0);
    assert_rejected(&oversized, &VAULT_ID);
    let mut wrong_vault = VAULT_ID;
    wrong_vault[15] ^= 1;
    assert_rejected(&wrapped, &wrong_vault);
    // Purpose, format version, and both downgraded and inflated KDF tuples.
    for (offset, value) in [(0, 0), (4, 2), (22, 0), (21, 255), (28, 2), (32, 2)] {
        let mut modified = wrapped;
        modified[offset] = value;
        assert_rejected(&modified, &VAULT_ID);
    }
}

#[test]
fn passphrase_bounds_apply_before_randomness_or_derivation() {
    let entropy = |_: &mut [u8]| panic!("invalid passphrase drew entropy");
    let envelope = reference_envelope();
    for input in [b"".as_slice(), &[0xff], &[b'a'; 1025]] {
        assert!(matches!(
            wrap_with_entropy(input, &VAULT_ID, &synthetic_key(), entropy),
            Err(CryptoError::InvalidPassphrase)
        ));
        assert!(matches!(
            unwrap_with_kdf(input, &VAULT_ID, &envelope, |_, _| panic!(
                "invalid passphrase reached Argon2"
            )),
            Err(CryptoError::InvalidPassphrase)
        ));
    }
    for input in [b"a".as_slice(), &[b'a'; 1024]] {
        assert!(matches!(
            unwrap_with_kdf(input, &VAULT_ID, &envelope, |received, _| {
                assert_eq!(received, input);
                Err(CryptoError::KeyDerivation)
            }),
            Err(CryptoError::KeyDerivation)
        ));
    }
}

#[test]
fn random_failure_releases_neither_key_nor_envelope() {
    assert!(matches!(
        generate_with_entropy(|output| {
            output[0] = 1;
            Err(CryptoError::Entropy)
        }),
        Err(CryptoError::Entropy)
    ));
    for failed_draw in [1, 2] {
        let mut draws = 0;
        let result = wrap_with_entropy(PASSPHRASE, &VAULT_ID, &synthetic_key(), |output| {
            draws += 1;
            output.fill(7);
            if draws == failed_draw {
                Err(CryptoError::Entropy)
            } else {
                Ok(())
            }
        });
        assert!(matches!(result, Err(CryptoError::Entropy)));
        assert_eq!(draws, failed_draw);
    }
}

#[test]
fn os_randomness_produces_fresh_keys_salts_and_nonces() {
    let first = generate_database_key().expect("first key");
    let second = generate_database_key().expect("second key");
    assert!(first.as_bytes() != second.as_bytes());
    let first_wrap = wrap_key(PASSPHRASE, &VAULT_ID, &first).expect("first wrap");
    let second_wrap = wrap_key(PASSPHRASE, &VAULT_ID, &first).expect("second wrap");
    assert!(first_wrap[33..49] != second_wrap[33..49]);
    assert!(first_wrap[49..61] != second_wrap[49..61]);
    let recovered = unwrap_key(PASSPHRASE, &VAULT_ID, &second_wrap).expect("round trip");
    assert!(recovered.as_bytes() == first.as_bytes());
}
