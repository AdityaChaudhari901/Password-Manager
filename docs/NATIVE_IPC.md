# Windows native service IPC design draft

**Status** — The repository owner approved the disposable Windows mutual-authentication fixture and its denial tests. Production enrollment and persistent trust remain open. The M0.5 probe exercises browser-launched stdio with synthetic `ping` and `status`. Its disposable host registration lists one test extension origin. The production boundary is described in [IMPLEMENTATION.md](../IMPLEMENTATION.md), sections 4, 5, 6.2 and 9.

## M0.6 shared synthetic message contract

The Rust and TypeScript packages validate version 1 envelopes for `ping` and `status`. Both require empty request payloads and correlation IDs of 1–64 ASCII letters, digits, underscores or hyphens. Successful results are `pong` and `synthetic`. Error codes use fixed public messages, including the `VAULT_LOCKED` message specified in section 6.2. [Shared fixtures](../tests/fixtures/protocol.json)

Rust checks the raw UTF-8 JSON bytes and enforces a 1,024-byte limit before decoding. TypeScript checks objects already decoded by the browser's messaging API. The M0.5 lifecycle probe still uses numeric IDs and a PID because it tests a specific connection and process. Applications can adopt the shared contract when their integration milestones introduce the reviewed endpoints.

## Proposed boundaries

1. The browser resolves a host registration and applies its exact extension-origin allowlist. The installed adapter accepts bounded native messages and forwards a fixed set of versioned operations. Extension content scripts route requests through background validation. The browser-provided caller origin is context for the adapter. A process started directly can supply the same argument.
2. A Windows named pipe connects the adapter to a single per-user Rust vault service. Use a restrictive DACL, reject remote clients, and verify the actual connection peer and its Windows user/session identity using supported OS APIs. The client also needs a way to verify it reached the legitimate service and reject a pre-created pipe. Review how the design handles server impersonation and process identity changes.
3. The service owns lock state, keys and policy. Keep operation-specific limits, timeouts and caller validation at the service, even when the adapter has already checked the message. Trusted extension UI supplies explicit selection and save consent, and the service relies on the authorized extension to establish browser tab, frame, document and origin. Native UI owns unlock.

## Enrollment and lifecycle

- Start an enrollment from trusted native UI. Show the specific browser and extension identity and require explicit approval. Record the enrolled identity and narrowly scoped privileges using the reviewed OS-backed identity or credential mechanism. Store production enrollment records under app-controlled ACLs.
- Bind a session to the authenticated enrolled peer and current service instance. Restart, lock, revocation and disconnect invalidate grants. A sensitive operation consumes a short-lived, one-use authorization bound to the operation, enrolled session and browser context. Validate the current revision where an operation changes state.
- Review how the service can distinguish the real adapter from another executable running under the same user, and how the adapter can verify the service. Review enrollment bootstrap, storage, installer ownership and updates, rotation and revocation before choosing the authentication mechanism. A user SID, browser allowlist or command-line origin alone is insufficient for this check.

## Review evidence

Before secret-bearing integration, exercise unauthorized same-user and cross-user callers, remote connections, pipe squatting, forged origins, revoked enrollment, replay, malformed or oversized requests, disconnect and restart, and simultaneous browsers around a single lock state. Verify that a rejected or stale request never falls back to a separate vault owner or a broader privilege. Malware running as the same user remains a residual risk. See the [threat model](THREAT_MODEL.md).

## M3.2 technical review findings

| Boundary | Required design evidence |
| --- | --- |
| Browser to adapter | The browser enforces the manifest allowlist for its own launches. The origin supplied to the executable is context. Approval needs a defined basis for trusting an enrolled browser instance and rejecting an unrelated local process before it can act on that enrollment. [Chromium security FAQ](https://chromium.googlesource.com/chromium/src/+/refs/heads/main/extensions/docs/security_faq.md#what-security-does-the-native-messaging-api-provide) |
| Adapter to service | Specify what each endpoint verifies on the live connection and how the trusted identity is provisioned and protected from other processes in the same Windows logon. The design must reject remote connections and fail closed if the service cannot claim its endpoint. Use a deliberate pipe DACL with individual rights for clients. Generic write permission also grants the right to create a pipe instance. [Pipe creation](https://learn.microsoft.com/en-us/windows/win32/api/namedpipeapi/nf-namedpipeapi-createnamedpipew) · [Pipe access rights](https://learn.microsoft.com/en-us/windows/win32/ipc/named-pipe-security-and-access-rights) |
| Enrollment and recovery | Specify first trust, what the native user confirms, the privileges stored for each browser, and how updates, revocation, and restart affect trust. Distinguish an unrelated same-user process from compromise inside an approved process. Record the remaining risk explicitly. Demonstrate that rejected peers observe neither vault state nor credential metadata. |
| Service ownership | The Tauri app currently instantiates `PrimaryVault` directly. A service transition must retain one owner, keep native unlock, and prevent fallback to a second owner on disconnect. Demonstrate that both synthetic clients observe the same lock state and that restart, revocation, and disconnect invalidate their grants. |

The fixed Chromium stdio framing can be verified independently with the synthetic probe. It uses a native-order 32-bit length prefix, the existing 1,024-byte cap, and the existing public replies. This evidence covers framing and stream handling. Windows named-pipe peer authentication and enrollment require their own approved contract. [Chrome native messaging protocol](https://developer.chrome.com/docs/extensions/develop/concepts/native-messaging#native-messaging-protocol)

## Proposed M3.2 mutual-authentication fixture

Start with two disposable Windows processes exchanging the existing synthetic `ping` and `status` messages. Use TLS 1.3 with mutual certificate authentication over one local named pipe. Take forward the named-pipe and single-owner architecture in the implementation plan. A passing fixture would demonstrate that both endpoints can verify the identity approved for that run before processing requests. It would supply evidence for the production enrollment review.

### Choice and limits

- Use rustls with its standard certificate verifiers as the candidate for the synthetic fixture. Windows access controls restrict the pipe's reach, while each TLS endpoint independently proves possession of the key selected for that run. Windows user or logon identity can also restrict access to the pipe, with the application identity established by the certificate. Schannel is the Windows-native TLS option if rustls cannot be adopted. It would need an explicit certificate, trust and stream-handling review. [Rustls configuration builder](https://docs.rs/rustls/latest/rustls/struct.ConfigBuilder.html) · [Named pipe access rights](https://learn.microsoft.com/en-us/windows/win32/ipc/named-pipe-security-and-access-rights)
- Use a test-controlled issuer and separate short-lived client and server certificates with distinct roles. Keep private keys in memory. The fixture launcher supplies the expected public identities to its children over inherited private handles, independently of the pipe they will test. Require normal certificate chain and server name validation, plus a match to the exact expected peer certificate before admitting application messages. The fixture's server name is used solely for certificate validation and requires no DNS lookup. Turn off TLS resumption and early data so every connection must prove its identity again. [Rustls client certificate verifier](https://docs.rs/rustls/latest/rustls/server/struct.WebPkiClientVerifier.html) · [TLS 1.3 specification](https://www.rfc-editor.org/info/rfc9846/)
- Give the pipe an explicit logon-scoped DACL with individual access rights, reject remote clients, and fail if the first instance cannot be claimed. The client limits the server's impersonation level to identification. Bound connection attempts, handshake time and application frames. The Windows and TLS checks must both succeed before a request reaches the dispatcher. The fixture starts in the test process tree and uses only the local pipe. [Windows pipe creation](https://learn.microsoft.com/en-us/windows/win32/api/namedpipeapi/nf-namedpipeapi-createnamedpipew) · [Windows named pipe impersonation](https://learn.microsoft.com/en-us/windows/win32/ipc/impersonating-a-named-pipe-client)

### Acceptance checks

| Case | Required result |
| --- | --- |
| Expected peers | Both validate the expected certificate and complete a full handshake. The existing bounded codec carries two ordered synthetic replies. |
| Incorrect or missing identity at either endpoint | An unknown client, a different valid certificate from the fixture issuer, a missing client certificate, and a mismatched server identity all fail before the dispatcher. The same-user test process receives no application reply. |
| Pipe boundary and failure | A conflicting first instance prevents the service fixture from starting. The Windows controls, handshake deadlines and disconnect handling terminate failed connections without an alternate transport or owner. |
| Lifetime | Closing the pipe ends its session. Revoking a fixture admission closes its active channel and prevents subsequent use. Restart establishes new fixture identities and rejects the prior identity. |
| Scope | The fixture has no path to `PrimaryVault`, installed host registration, browser permissions, credential data or persisted trust records. |

### Production decision after the fixture

The launcher supplies trust in the fixture. A production connection needs an independent way to approve the exact browser adapter and service keys, even if another process runs as the same Windows user. The candidate for an initial browser-connected demonstration is explicit native approval of keys compared with fingerprints shown in trusted extension UI, bound to the exact live adapter and service. Persistent enrollment needs a separate decision about OS-backed identity, updates and revocation across restart. Compromise inside an approved process or of its approval UI remains outside this model. Production credential operations still require the subsequent IPC and release approvals.

**Approved scope** — The disposable Rust fixture and its denial tests. Review the project-local dependencies and licenses before lockfile changes. Browser approval, production credential requests and persistent enrollment retain their separate review requirements.

**Fixture evidence** — The Windows process pair completed mutual TLS before accepting both synthetic messages. The focused tests independently exercised chain validation, exact peer pinning and the expected server name. They also covered pipe-instance collision, refusal of generic write access, handshake timeout, revocation, disconnect and fresh authentication after restart. The approved inputs and trust anchors came from the fixture launcher. The tests ran within one local Windows logon. Remote transport and cross-logon behavior remain outside this runtime evidence. [Commands and results](PROGRESS.md#m32--verified-synthetic-windows-mutual-tls)
