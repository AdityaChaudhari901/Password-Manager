# Architecture decisions

## ADR 001 — Local vault ownership and credential authorization

**Status** — M0.2 draft for human review. Records the architecture selected in [IMPLEMENTATION.md](../IMPLEMENTATION.md), sections 4–6 and 8. Feasibility and security evidence remain outstanding.

| Decision | Alternative considered | Consequence and evidence required |
| --- | --- | --- |
| Use SQLCipher as the sole production vault. Keep the database key wrapped as specified in section 5.2. | Plaintext SQLite exposes records on a copied disk. A second browser database adds another store to secure and reconcile. | A missing cipher blocks vault operations. M0.4 must demonstrate active encryption, successful access with the correct synthetic key and rejection with a wrong key. M2 covers key lifecycle and recovery. |
| One per-user Rust service owns keys, database connections, sessions and lock state. Browser-launched adapters route bounded, versioned requests. The desktop view uses narrowly scoped commands. | An unlocked vault per browser connection could retain access after another client locks. A general localhost API adds an unnecessary network entry point. | Service loss fails closed across clients. The browser host allowlist alone cannot authenticate a local process. Enrollment and protected IPC require a separate reviewed design before secret-bearing operations. |
| Authorize sensitive selection and save in a trusted extension popup/page or native UI. Unlock through trusted native UI. The inline page icon may request the selector. | A selector or unlock prompt inside page content can be imitated or overlaid by the site. Styling isolation cannot establish user consent. | The background must validate browser context twice, and the service must enforce scoped authorization. A navigated document or replayed grant must fail even after a legitimate selection. |

The [threat model](THREAT_MODEL.md) identifies residual risks and negative checks. This record grants no implementation or release approval for unresolved security designs.

## M1.1 — Development fixture permission

The approved localhost fixture exception uses the optional Chromium match `http://127.0.0.1:4174/*` in development mode. The browser grants access only on an explicit popup request. A stored synthetic site mode and current browser grant are both required for enablement. Blocking takes precedence and attempts revocation. Unblocking leaves the site disabled. The single preference describes a fixed test fixture and contains no browsing history or form data. The standard build omits the fixture entry point and all permission declarations. [Chromium match patterns](https://developer.chrome.com/docs/extensions/develop/concepts/match-patterns)

## M1.2 — Development detector registration

The development manifest uses Chromium's `scripting` API with the existing optional fixture host grant. The worker registers the detector for the fixture's two exact routes and top-level documents only when explicit site enablement is effective. It unregisters the detector when access is disabled or revoked. The standard build excludes the worker, script and permission. The inline launcher can request the trusted popup. The same sender check restricts that request to a fixture document in the active tab. [Chromium scripting API](https://developer.chrome.com/docs/extensions/reference/api/scripting)

## M1.3 — Explicit synthetic fill

The development toolbar popup is the only approval surface for the bundled sample login. It uses the existing fixture permission and `scripting` capability to identify the active top-level login document. A short-lived in-memory approval binds the popup document, active tab, verified URL and browser document ID to that sample and is consumed before delivery. The isolated script remembers the intended form and field elements, invalidates the snapshot on navigation, and rechecks them and the submission destination before writing the two sample values. Signup remains detection-only. This fixture route uses no native IPC or persisted fill state. [Chromium scripting API](https://developer.chrome.com/docs/extensions/reference/api/scripting)

Edge can omit the sender document ID for a toolbar popup. The worker verifies the sender extension and exact popup URL, rejects ordinary tab senders, and binds the approval to one browser-reported popup context. When the sender document ID is present, it must match that context. Missing or ambiguous popup contexts fail closed. [Chromium runtime contexts](https://developer.chrome.com/docs/extensions/reference/api/runtime#method-getContexts)

## M1.4 — Development preview tools

The popup and extension options simulate vault and host status for the existing loopback fixture. Only the selected simulation and the fixed fixture's save-prompt preference are written to local extension settings. Options writes only edited preferences so an older tab cannot restore a disabled save prompt by changing the simulation. The background checks simulated readiness before preparing and committing a sample fill. Save and update are previews of a bundled sample, gated on the enabled fixture, and expire after 30 seconds or when the popup closes. The extension-local generator uses Web Crypto and rejection sampling. Its output stays in the trusted popup until it is cleared or closed. The standard build excludes the developer options and sample tools. [Web Crypto random values](https://developer.mozilla.org/en-US/docs/Web/API/Crypto/getRandomValues)

## M1.5 — Dynamic fixture launcher and save-review focus

The launcher observes changes to the metadata used for detection and follows its field into an open native dialog. The launcher remains a request to open the browser toolbar popup. Save reviews move focus to their heading and restore it to the review trigger on dismissal. These changes apply to the existing development fixtures and leave the fill authorization checks in place.

## M2.1 — Vault key wrapping

The repository user approved the [v1 key-wrap design](KEY_WRAP_REVIEW.md) and storage threat model for synthetic M2.1 implementation. The standalone Rust core compares the envelope with the caller's expected vault ID before derivation and also authenticates that ID as associated data. Pin the tested primitives and use caller-owned Argon2 work memory guarded by `Zeroizing`. M2.2 must establish the expected ID source for selected vaults and verify the database identity before granting access.

## M2.2 — SQLCipher storage review

The repository user approved the [storage design](VAULT_STORAGE_REVIEW.md) for synthetic implementation. A typed vault ID from trusted native selection must match both the fixed binary key-wrap file and the encrypted physical-identity row. The design specifies separate open and create flows, encrypted journaling and a verified pre-migration copy. Windows publication uses a same-volume move without replacement. An application lock file serializes cooperating native repository instances. Platform app-data root resolution and ACL provisioning stay at the native integration boundary.

## M2.3 — Native lifecycle review and password generator

The repository user authorized [M2.3 lifecycle and passphrase changes](VAULT_LIFECYCLE_REVIEW.md) for synthetic implementation and end-to-end verification. Use one synchronized ordering point for lock, authentication admission and result publication. Verify a staged wrapper against the current encrypted database before replacing the original. The standalone generator follows the existing section 8.6 character groups, lengths and rejection sampling with the pinned `getrandom` and `zeroize` crates.

## M2.4 — Backup and restore review

The repository user approved the [backup and restore contract](BACKUP_RESTORE_REVIEW.md) for synthetic implementation. Use RustCrypto HKDF and HMAC 0.13.0 with the existing pinned SHA-256 crate to authenticate the quiesced encrypted pair. The standalone restore preview holds exclusive selection ownership until it is activated or dropped. A managed session holds the same selection lock for its lifetime. Recovery uses one same-volume generation selection and retains the prior vault.

## M3.1 — Windows vault directory

The repository user approved the [desktop trust boundary](DESKTOP_TRUST_REVIEW.md) for synthetic implementation. The app-managed vault directory is restricted to the process account, SYSTEM and local Administrators with an explicit protected DACL that applies to its children. Use the existing `windows-sys` 0.61.2 pin (MIT or Apache-2.0) and native Windows ACL APIs to provision the root and check existing owners and DACLs. A mismatch leaves the existing directory intact. Restrict the root to a fixed local volume with persistent ACLs. Bind path-based I/O to the validated volume GUID and retain the directory and ancestor handles while using that path. [Windows file security](https://learn.microsoft.com/en-us/windows/win32/fileio/file-security-and-access-rights) · [Windows security descriptors](https://learn.microsoft.com/en-us/windows/win32/secauthz/security-descriptor-string-format) · [Volume-qualified paths](https://learn.microsoft.com/en-us/windows/win32/api/fileapi/nf-fileapi-getfinalpathnamebyhandlew)

The bundled Windows app resolves an isolated synthetic vault root through Tauri’s local app-data API. The `main` webview can request a fixed storage readiness result. Tauri’s command manifest grants exactly that permission. The loopback development runtime skips provisioning and handler registration. A startup readiness result is a snapshot. Check relevant storage again at an operation’s use boundary before adding commands that handle credentials. [Tauri capabilities](https://v2.tauri.app/security/capabilities/)

## M3.1 — Synthetic desktop ownership and revocation

The protected desktop root holds one native owner lease. On create, publish a fresh random vault ID and its encrypted repository together in a single staged `primary` directory. Read the bounded ID on restart and open the selection locked. A damaged selection is reported as unavailable. The bundled development app uses a public fixture passphrase held in Rust and has no passphrase input. The sample root is for synthetic data only.

Manual lock, reload, window close, Windows session changes, and suspend or resume revoke pending unlock admission. Tauri checks the bundled webview and its current native-issued document ID before scheduling work. An unlock also carries the generation last displayed by the UI. The owner checks it under the Rust session lock that admits authentication. The Windows notification receiver must register before the desktop enables fixture unlock. [Desktop trust contract](DESKTOP_TRUST_REVIEW.md) · [Windows session notifications](https://learn.microsoft.com/en-us/windows/win32/termserv/wm-wtssession-change) · [Windows power notifications](https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-registersuspendresumenotification)

## M3.1 — Synthetic desktop record editing

Use the approved bundled document and session checks for a paged metadata list, one selected record, and create or revision-checked edit. Unlock advances the session generation. Rust checks admission before scheduling and executing a record command, then synchronizes submission of the reply with document and session revocation. The desktop fixture editor accepts title, username, favorite state and reserved HTTPS `.test` origins. Rust supplies the public sample password on create. Editor updates preserve the existing password and notes. List and detail replies omit both fields. A vault lock or document replacement clears the renderer’s list and draft. A save that commits during lock can acknowledge the commit without returning record data. [Desktop trust contract](DESKTOP_TRUST_REVIEW.md) · [IANA reservation for `.test`](https://www.iana.org/domains/root/db/test)

Use the existing locked Serde 1.0.229 package directly in the desktop crate to serialize typed metadata replies. This adds one direct dependency declaration with the derive feature and retains the versions already resolved for Tauri. Serde is available under MIT or Apache-2.0. [Serde source and license](https://docs.rs/crate/serde/1.0.229/source/Cargo.toml)

## M3.1 — Synthetic desktop password generator

Link the existing workspace password generator into the bundled Windows app. Use the same document and unlocked-session admission for the generation request and its response. Accept only bounded length and character options. Generation has no vault activity and does not refresh idle lock. The standalone sample tool masks the new value until explicit reveal and clears it after 30 seconds, when the panel closes or when the session is revoked. Its value stays out of persisted settings, the vault record editor, and clipboard commands. [Desktop trust contract](DESKTOP_TRUST_REVIEW.md) · [Lifecycle contract](VAULT_LIFECYCLE_REVIEW.md)

## M3.1 — Synthetic desktop backup destination

Offer backup from the locked sample vault. Use the Windows Common Item Dialog to select a local folder and create or validate an access-restricted `Password Manager Backups` child. Rust chooses a fresh `.pmbk` filename and retains the selected directory handles. The renderer sends the current document and locked admission and receives a fixed status. Reuse the verified archive writer and no-replace publication. Recheck destination permissions and the locked admission at publication. Use the Windows bindings already pinned in the workspace. [Recovery contract](BACKUP_RESTORE_REVIEW.md) · [Desktop trust contract](DESKTOP_TRUST_REVIEW.md) · [Windows folder picker](https://learn.microsoft.com/en-us/windows/win32/api/shobjidl_core/ne-shobjidl_core-_fileopendialogoptions)

Declare the existing `windows` 0.62.2 package directly for its COM and Shell bindings. The resolved version and transitive packages remain the same. The package is available under MIT or Apache-2.0. [Package metadata](https://docs.rs/crate/windows/0.62.2/source/Cargo.toml)

## M3.1 — Restore into the locked sample vault

Open one local `.pmbk` file through the Windows picker. Pin and open it read-only before background verification. Stage ciphertext with the existing reader and compare the archive vault ID against the selected vault ID. Rust owns one verified stage and issues one opaque confirmation token for the current locked admission. The webview sees the token, authenticated date, vault ID, login count and remaining review time. Preview expires after five minutes and clears on cancellation, session revocation or acceptance of another file-selection request. Explicit confirmation consumes the stage and atomically switches the encrypted generation while retaining the previous generation. The sample app uses the built-in fixture passphrase for this existing-vault flow. [Recovery contract](BACKUP_RESTORE_REVIEW.md) · [Desktop trust contract](DESKTOP_TRUST_REVIEW.md) · [Windows file sharing and reparse flags](https://learn.microsoft.com/en-us/windows/win32/api/fileapi/nf-fileapi-createfilew)

## M3.1 — Restore during first-run onboarding

Use the existing Windows picker, archive verifier and explicit restore review when no primary vault exists. The native owner holds the encrypted stage under its protected root and binds the reviewed archive ID, confirmation token and five-minute expiry to the current first-run admission. The archive supplies the ID only after archive authentication and SQLCipher identity verification. Confirmation prepares the selected generation privately, then publishes the new primary directory without replacement. The owner checks that it is still empty, current and unexpired at that boundary. Only a confirmed archive becomes the locked primary vault. [Recovery contract](BACKUP_RESTORE_REVIEW.md) · [Desktop trust contract](DESKTOP_TRUST_REVIEW.md) · [Windows move semantics](https://learn.microsoft.com/en-us/windows/win32/api/winbase/nf-winbase-movefileexw)

## M0.4 — Windows SQLCipher build trial

Use rusqlite 0.43.0 with `bundled-sqlcipher-vendored-openssl` in a test-only workspace member. This lets Cargo pin the SQLCipher sources and OpenSSL together and avoids a separately provisioned SQLCipher or OpenSSL installation. The Windows build uses the MSVC toolset and Perl. The desktop and extension do not depend on the test crate. [rusqlite build options](https://docs.rs/crate/rusqlite/0.43.0/source/README.md)

The locked archives include MIT licenses for rusqlite, libsqlite3-sys and openssl-sys, MIT or Apache-2.0 for the OpenSSL build wrapper and tempfile, and Apache-2.0 for OpenSSL itself. Zetetic's SQLCipher sources carry BSD-3-Clause terms that require retaining the attribution, conditions and disclaimer in source or accompanying binary materials. The sqlcipher-src archive also contains material for other build targets under separate terms. Review the actual linked components and notices before any distribution. [SQLCipher license](https://github.com/sqlcipher/sqlcipher/blob/master/LICENSE.md) · [OpenSSL license](https://openssl-library.org/source/license/)

## M3.1 — Local desktop settings

Store only the theme and the inactivity timeout in the protected application root's `settings.json`. The existing bundled main-document guard allows reads. Saving also requires a current admission from onboarding or the locked vault. Rust applies the saved timeout on successful unlock, within the reviewed 1–60-minute range. The default stays at five minutes, including when the file cannot be read. Windows session lock and suspend remain mandatory. Preferences stay outside the encrypted vault and its backup. The settings screen describes local storage. Clipboard copying and browser permission controls follow their existing review gates. [Desktop trust](DESKTOP_TRUST_REVIEW.md) · [Vault lifecycle](VAULT_LIFECYCLE_REVIEW.md)

Use the already locked Serde and serde_json versions to read and write a bounded JSON object. Save via the existing same-volume publication with a flushed staged file. The preferences file contains no vault data. These dependencies already ship in the desktop graph and have MIT or Apache-2.0 licenses. [Serde](https://github.com/serde-rs/serde) · [serde_json](https://github.com/serde-rs/json)

## M3.2 — Disposable Windows TLS fixture

The owner approved a test-only pair of Windows processes exchanging synthetic `ping` and `status` over a local named pipe. Reuse the protocol crate for bounded messages, Windows access controls for the current logon, and Tokio for bounded pipe I/O. Use rustls 0.23.49, tokio-rustls 0.26.6 and rcgen 0.14.12 for standard mutual TLS and short-lived fixture certificates. Use their Ring backend with default features disabled. Rustls deprecates the Ring provider because it lacks post-quantum algorithms. The test launcher uses it for disposable local sessions and leaves the production provider choice open. Keep the added dependencies under the Windows fixture's dev-dependency surface. The pinned archives and published registry hashes were checked. Rustls offers Apache-2.0, ISC or MIT terms. Tokio-rustls and rcgen offer MIT or Apache-2.0 terms. [Approved fixture](NATIVE_IPC.md#proposed-m32-mutual-authentication-fixture) · [Rustls](https://docs.rs/crate/rustls/0.23.49) · [Tokio-rustls](https://docs.rs/crate/tokio-rustls/0.26.6) · [rcgen](https://docs.rs/crate/rcgen/0.14.12)

## M3.2 — Synthetic approval from a browser port

The owner approved the browser-connected synthetic enrollment demonstration. Reuse the Windows test executable for a trusted native console and a browser-launched adapter. Keep the extension page and its temporary browser registration inside the test harness. Each process owns its private key and one role-specific public chain. The user explicitly approves the public chain in each surface. Rust verifies the certificate chain, exclusive client or server authentication usage, server name and exact leaf pin. The live approval is consumed once before accepting synthetic `ping` or `status`. Both endpoints retire the fixture after two minutes. Disconnect, cancellation and process replacement can retire the approval sooner. [Reviewed browser enrollment](NATIVE_IPC.md#approved-m32-synthetic-browser-enrollment)

The fixture references three already locked packages directly as Windows dev dependencies. Base64 0.23.1 (MIT or Apache-2.0) reads and writes PEM, SHA-2 0.11.3 (MIT or Apache-2.0) computes the public fingerprints, and rustls-webpki 0.103.17 (ISC) verifies the exact role at import using the existing TLS provider. [Base64](https://docs.rs/crate/base64/0.23.1) · [SHA-2](https://docs.rs/crate/sha2/0.11.3) · [rustls-webpki](https://docs.rs/crate/rustls-webpki/0.103.17)

## M3.2 — Shared owner fixture

The owner approved the synthetic two-browser fixture. Use one existing `PrimaryVault` on a disposable encrypted root. An isolated native console drives the owner, and two independently approved ports retain the existing TLS 1.3 and certificate checks. The fixture alone returns the existing `VAULT_LOCKED` envelope for an authenticated status request. Global invalidation retires both ports. Peer revocation retires only the affected port. Check the current owner admission at bounded reply handoff and keep pipe I/O outside the owner lock. Use the workspace vault crate and the already locked `tempfile` crate as Windows fixture dev dependencies. [Approved scope](NATIVE_IPC.md#approved-two-browser-synthetic-owner-fixture)

## M3.3 — Native synthetic sample fill

The owner approved an explicit disposable WXT build that binds one native port to the existing two-sided certificate enrollment. Candidate metadata comes from one seeded SQLCipher record. The fixture keeps that record's generated sample in memory for a one-use release while the real vault owner remains unlocked. The background rechecks its trusted popup, target document, permission, form snapshot, and same-port owner status before handing the sample to the isolated script. The standard build excludes the native fixture permission and commands. The standalone development preview keeps its prior local sample flow. The fixture reuses workspace dependencies. [Approved contract](NATIVE_IPC.md#approved-m33-synthetic-selection-and-fill)

## M3.4 — Manual synthetic save and update

The owner approved two explicit toolbar actions for one harness-generated login on the existing loopback fixture. Retain the reviewed pair in browser worker memory for one short-lived review. The peer sends metadata for preview and the protected pair only for confirmed commit. The single SQLCipher owner checks the current owner admission, account match, one-use token and expected revision. Use the existing transaction and cancellation behavior. The browser requires a fresh review after an unknown outcome. The dedicated owner accepts a public per-run marker and the fixture caps itself to one record for this exercise. [Approved contract](NATIVE_IPC.md#approved-m34-manual-synthetic-save-and-update)

## M3.4 — Fixture submission-triggered offer

The owner approved a value-free, expiring toolbar hint after an explicit gesture on the disposable fixture's sign-in button. Reuse the verified toolbar capture and confirmation steps. The hint can indicate an opportunity to review. It holds no credential values. Only the opt-in native fixture build can produce it. [Approved submission contract](NATIVE_IPC.md#approved-m34-submission-triggered-save-offer)

## M3.5 — Windows development artifacts

Build the synthetic desktop installer through a separate, opt-in Tauri NSIS configuration. Keep current-user installation and use the Windows machine's existing WebView2 runtime. Stage the native browser fixture and generated extension together under one fresh host name. The disposable browser runner owns registration and cleanup. Persistent host registration, production signing and shared installed vault ownership follow their review gates. [Windows development setup](WINDOWS_DEV.md)

Use that same disposable browser runner for an interactive developer demo. It accepts a matching stage package, keeps its own temporary profile and vault lifetime, and prepopulates only the harness-generated login. The developer triggers the visible sign-in, review and save actions.

## M3.5 — Identifier-first fixture launcher

The owner approved a launcher on the exact disposable identifier route. Use the existing loopback grant and launcher surface. Require one visible editable identifier field and verify that its top-level document is still active before opening the popup. The popup offers guidance for continuing to the existing login page. The link carries no field values. [Approved launcher slice](NATIVE_IPC.md#approved-identifier-first-launcher-slice)

## M3.5 — Installed host identity baseline

The owner approved the first isolated launch measurement. Reuse the existing fixed-response probe and disposable browser registration. Hold the probe connection open while a separate process queries the matching executable's live Windows process handle. Record presence of package identity and AppContainer status as Boolean values. Treat the result as launch evidence only. The vault remains outside the experiment. [Installed vault connection gate](NATIVE_IPC.md#installed-vault-connection-decision-gate)

## M3.5 — AppContainer package candidate

Select a capability-free MSIX AppContainer for the next synthetic identity experiment. The package declares one console execution alias for the existing fixed-response probe. Start with a build-only artifact that uses a separate development package identity. The alias's behavior under native messaging, the exact Windows principal, and its binding to the live channel require evidence after a review of the installation plan. [Candidate review](NATIVE_IPC.md#appcontainer-package-candidate)

## Dependency and license policy

- For each new or upgraded dependency, record its purpose, upstream source, pinned version and license in the change review. Inspect transitive additions, enabled features, install/build scripts, native binaries and network behavior. Prefer an existing dependency or platform API when it meets the same requirements.
- Keep pnpm and Cargo lockfiles under version control once generated. Review resolution changes, provenance and integrity data. Verify the actual SQLCipher library, crypto backend, linkage and redistribution terms for the chosen Windows build at M0.4.
- Check the license text and required notices for the shipped versions, including transitive libraries and bundled assets. Record required attribution and redistribution obligations. Hold adoption or distribution for human review if license evidence is missing or compatibility is unclear.
- Run advisory, license and secret checks when CI exists. Review findings and remediation for the affected versions. Pin CI actions by reviewed commit SHA and use least-privilege tokens. Before distribution, produce the release SBOM, notices and provenance for the actual artifacts and satisfy the independent review and human release gates.

## M3.5 — Installed synthetic status experiment

The owner approved the offline [fixed-status proof](NATIVE_IPC.md#proposed-m35-installed-status-experiment). Keep the original launch diagnostic as the default build. The opt-in `installed-status` build connects two instances of one signed AppContainer fixture and shares the existing pipe, enrollment and TLS modules without linking vault-core. The probe reuses pinned workspace dependencies. No new package versions, capabilities, real vault connection or production registration are authorized.

Inside the AppContainer, reopening the image for filesystem canonicalization failed with Windows error 5. Compare the exact Win32 process image with the Windows-reported current package directory joined to the sole expected executable. Check the complete package name including version separately. The external observer retains its canonical path check. [Process image query](https://learn.microsoft.com/en-us/windows/win32/api/winbase/nf-winbase-queryfullprocessimagenamew) · [Package path](https://learn.microsoft.com/en-us/windows/win32/api/appmodel/nf-appmodel-getcurrentpackagepath)

## M3.5 Windows storage prerequisite

Use a separate `owner-compatibility` fixture build for the [storage prerequisite](NATIVE_IPC.md#reproduce-the-storage-prerequisite). Only this build needs the optional workspace vault dependency. The command accepts no path or input and verifies the signed package context before requesting redirected local app data. Keep all existing directory and lease requirements. Failure stops the experiment before connecting any browser. The desktop watcher regression runs separately against a disposable sample.
