# Windows native service IPC design draft

**Status** — Awaiting human security design review. The M0.5 probe exercises the browser-launched adapter over stdio with synthetic `ping` and `status` messages. Its disposable host registration lists one test extension origin. The production boundary is described in [IMPLEMENTATION.md](../IMPLEMENTATION.md), sections 4, 5, 6.2 and 9.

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
