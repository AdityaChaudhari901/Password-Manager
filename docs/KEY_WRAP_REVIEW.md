# M2.1 vault key wrapping review

**Status** — The repository user approved the key-wrap design and the storage threat model for M2.1 implementation with synthetic data. Independent assessment remains required before real-data use or release. The baseline algorithms and lifecycle are specified in [IMPLEMENTATION.md §5.2](../IMPLEMENTATION.md#52-cryptography-and-key-lifecycle).

## v1 contract

| Decision for review | Proposed behavior |
| --- | --- |
| Key and purpose | Generate a 32-byte database encryption key (DEK) using the OS random source. Derive a separate 32-byte wrapping key (KEK) from the master passphrase. The DEK goes to the SQLCipher integration in M2.2. |
| Passphrase bytes | Accept 1–1,024 bytes of valid UTF-8. Preserve the exact bytes, including whitespace and Unicode representation. The byte cap bounds input to the core. Benchmark and review any user-facing password policy separately. |
| Argon2id policy | For v1, accept only Argon2id v19 at 65,536 KiB, 3 iterations and parallelism 1, with a fresh 16-byte salt per wrap. This is the project’s engineering benchmark profile. RFC 9106’s 64 MiB profile uses parallelism 4. Measure latency and memory on supported hardware before setting the production profile. [RFC 9106 §7.4](https://www.rfc-editor.org/rfc/rfc9106.html#section-7.4) |
| Authentication | Use AES-256-GCM with a fresh 12-byte nonce and the full 16-byte tag. Authenticate the canonical header below. Every new wrap draws an independent salt and nonce from the OS. Handle randomness failure without producing an envelope. [NIST SP 800-38D](https://csrc.nist.gov/pubs/sp/800/38/d/final) |
| Vault identity | Bind a fixed 16-byte vault ID into the authenticated header. Require the caller to provide the expected ID separately for unwrap. M2.2 must verify how stored metadata is paired with the selected vault and its authenticated database identity. Replacing both files with a valid older pair remains a separate rollback threat. |
| Failure and cleanup | Reject the wrong length, purpose, version, expected vault ID or unapproved KDF parameters before running Argon2. Release the DEK only after tag verification. Present the same authentication error for a wrong passphrase and a failed tag check. Use zeroization guards for core-owned secret buffers and review temporary library copies. |

The binary envelope is 109 bytes. Integers other than the single-byte version are unsigned 32-bit big-endian. Offsets are half-open byte ranges.

| Bytes | Field |
| --- | --- |
| `[0, 4)` | ASCII `PMWK`, the purpose marker for a wrapped vault DEK |
| `[4, 5)` | Format version `1`, selecting Argon2id v19 and AES-256-GCM |
| `[5, 21)` | Vault ID |
| `[21, 33)` | Argon2 memory in KiB, iterations and parallelism in that order |
| `[33, 49)` | Salt |
| `[49, 61)` | GCM nonce |
| `[61, 93)` | Wrapped DEK ciphertext |
| `[93, 109)` | GCM tag |

Supply bytes `[0, 61)` as associated data. Check the layout before indexing and accept exactly one fixed-length record. Format upgrades, atomic rewrap and recovery behavior belong to their existing later tasks.

## Dependencies and synthetic evidence

The core pins `argon2` 0.6.0, `aes-gcm` 0.11.1 and `zeroize` 1.9.2, and reuses `getrandom` 0.4.4 for OS entropy. The core owns and clears the Argon2 work buffer and its guarded key buffers. The caller owns its passphrase and any copies it makes from the returned database key. The pinned Argon2 version has library-local stack temporaries that lack explicit cleanup, including the final Blake2b output and first-block initialization scratch. Assess those copies before real-data use. [Argon2 work-memory API](https://docs.rs/argon2/0.6.0/argon2/struct.Argon2.html#method.hash_password_into_with_memory) · [Zeroize](https://docs.rs/crate/zeroize/1.9.2) · [Getrandom](https://docs.rs/crate/getrandom/0.4.4)

In the locally cached Argon2 0.6.0 source, `hash_password_into` allocates an internal work buffer whose destructor frees it without clearing it, even with the `zeroize` feature enabled. The caller-owned path with a `Zeroizing` buffer produced the same synthetic output. Its median was 128.8 ms, compared with 116.2 ms for the library-owned path, on one Windows x64 machine. These timings include allocation and buffer disposal. [Benchmark results](PROGRESS.md#m21--vault-key-wrapping-review)

RustSec lists the earlier AES-GCM authentication-failure advisory as patched from 0.10.3. The wrapper's negative tests verify that a failed authentication yields no key. [AES-GCM 0.11.1](https://docs.rs/crate/aes-gcm/0.11.1) · [RustSec advisory](https://rustsec.org/advisories/RUSTSEC-2023-0096.html)

The [public primitive fixtures](../tests/fixtures/crypto-primitives.json) contain the published Argon2id and AES-256-GCM vectors used by the Node and Rust tests. An independent Node-generated v1 envelope in the Rust tests checks exact encoding and unwrap interoperability. [Verification results](PROGRESS.md#m21--vault-key-wrapping)

| Test group | Evidence required |
| --- | --- |
| Known answers | Verify a published Argon2id vector and a NIST AES-256-GCM vector with associated data. Check the v1 envelope against an independently generated synthetic vector after approving the byte layout. [RFC 9106 §5.3](https://www.rfc-editor.org/rfc/rfc9106.html#section-5.3) · [NIST CAVP GCM vectors](https://csrc.nist.gov/projects/cryptographic-algorithm-validation-program/cavp-testing-block-cipher-modes) |
| Authentication | Round-trip a synthetic DEK. Reject a wrong passphrase, mismatched expected vault ID, and changes to the salt, nonce, ciphertext or tag. Check tampering in authenticated header fields independently of pre-KDF parsing. |
| Bounded input | Reject truncation, extra bytes, unknown version, altered purpose, disallowed KDF tuples, and empty, invalid UTF-8 or overlong passphrases. Verify via a test seam that rejected metadata never enters the KDF. |
| Randomness and key lifecycle | Exercise randomness failure, verify fresh salt and nonce on consecutive wraps, and check the passphrase’s exact byte handling. Benchmark the v1 profile with synthetic inputs. Review destruction of core-owned buffers on success and error. |

The standalone core requires an independently supplied expected vault ID. M2.2 must establish where the selected vault obtains that ID and verify it against the authenticated SQLCipher database. Real-data use and browser integration retain their separate review gates.
