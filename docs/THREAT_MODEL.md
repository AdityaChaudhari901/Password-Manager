# Initial threat model

**M0.2 review draft · Windows desktop and Chrome/Edge.** This models the proposed system. Runtime evidence begins with controlled synthetic fixtures and feasibility checks. The security contract is in [IMPLEMENTATION.md](../IMPLEMENTATION.md), sections 4–6, 8, 10 and 15.

## Where data crosses a boundary

```mermaid
flowchart LR
    Page["Untrusted page DOM"] --- Content["Isolated content script"]
    Content -->|Open selector| BG["Extension background"]
    UI["Trusted extension popup or page"] <-->|Origin, choices, consent| BG
    BG <-->|Local native messaging| Host["Browser-launched adapter"]
    Host <-->|Protected per-user IPC| Service["Rust vault service"]
    Desktop["Local desktop UI"] <-->|Narrow Tauri commands| Service
    Service <-->|Encrypted records and wrapped-key metadata| Vault[(Local vault)]
    Service <-->|Explicit backup or staged restore| Backup[(Encrypted backup)]
    BG -->|One selected login after checks| Content
    Content -->|Fill visible fields| Page
```

| Flow | Authority and lifetime |
| --- | --- |
| Unlock and lock | The user unlocks through trusted desktop UI. Rust validates the wrapper, database and schema before granting a session. Lock closes connections, clears keys and caches as far as possible, and revokes authorizations across clients. The worker queries status again after reconnecting. |
| Detect and select | Site permission permits inspecting form structure. Detection reads no field values. The inline icon opens trusted UI. The background obtains sender, tab, frame, document and normalized HTTPS origin from browser APIs. Only the trusted selector receives the minimum matching account metadata. |
| Fill | Trusted selection binds a one-use, expiring authorization to the session, context, operation and selected item. The service checks the session and item origin. The background rechecks navigation before delivery. The content script rechecks document, form action and visible editable fields immediately before filling. The user submits. |
| Save or update | For the initial manual save flow, read only the relevant visible fields into short-lived memory. Trusted UI displays the verified origin and asks for confirmation. The service checks the current revision before writing. Cancel, expiry, lock, tab closure, incompatible navigation or worker loss discards the candidate. |
| Backup and restore | Trusted native UI requests an encrypted snapshot with matching wrapped-key metadata. Restore validates it in separate protected staging. Only a verified, confirmed restore can replace the live vault atomically. Recovery requires a usable backup and its passphrase. |

Assets include the passphrase, keys, records, backups, browsing domains, account metadata, pending save candidates and release authorizations. The browser is authoritative for page context. The native service depends on the enrolled extension for that context. A filled value becomes readable to its destination site.

## Abuse cases and planned evidence

Each row names the expected controls and evidence. The [progress log](PROGRESS.md) records which synthetic checks have run.

| Boundary and threat | Expected control and negative check | Evidence due |
| --- | --- | --- |
| Stolen files or substituted key metadata | Require active SQLCipher, authenticated key unwrap and integrity validation. Check cipher version, reject wrong keys, swapped metadata and malformed KDF parameters, preserve existing files on failure, and check database, sidecars and backups for plaintext sentinels. Offline guessing remains possible. | M0.4 cipher spike, M2 vault tests |
| Phishing, spoofed page UI or changed form | Require trusted confirmation on the exact scheme, normalized host and effective port in the current top-level document. Refuse a sibling domain, changed port, cross-origin frame or form action, detached or hidden field, or navigation between selection and fill. A page click alone cannot authorize release. | M1 fixtures, M3 integration |
| Forged native caller, replay or stale worker | Browser host allowlist plus protected local IPC, reviewed enrollment and scoped sessions. Reject unknown peers, malformed or oversized messages, expired or reused grants and release after lock or disconnect. Test two browser clients against the same lock state. | M0.5 harmless ping and design review, M3 integration |
| Unwanted capture or overwrite | Check that cancel, worker restart and timeout discard a candidate. Check that a stale revision leaves the saved record intact. Inspect extension storage and diagnostics for synthetic sentinels. | M1 synthetic UX, M3 save integration |
| Compromised desktop view | Restrict Tauri capabilities to intended operations and deny remote navigation. Check that the view cannot invoke arbitrary shell, file or SQL operations, dump records, or reveal an item while locked. | M3 desktop integration |
| Corrupt backup, interrupted restore or lost device | Reject tampering, mismatched metadata, unsafe archive paths and excessive sizes before touching the live vault. Simulate interrupted restore and disk-full writes. Check that the prior vault still opens. Loss of the only passphrase or all usable copies can be permanent. | M2 backup and resilience |
| Diagnostic leaks or compromised dependency | Keep secrets and browsing metadata out of logs, crash uploads and CI artifacts. Verify core journeys offline and inspect bundled code, dependency changes and install scripts under the [dependency policy](DECISIONS.md). | M0.3 CI setup, M3 offline checks, M7 release evidence |

## Residual risks and review gates

A compromised OS, browser, keyboard or same-user process can observe secrets during use. Clipboard history, paging, external backups and SSD behavior limit erasure guarantees. A stolen encrypted backup remains subject to offline guessing even when interactive unlock attempts are rate limited.

The repository user approved the [M2.1 key-wrap contract](KEY_WRAP_REVIEW.md) and [M2.2 storage design](VAULT_STORAGE_REVIEW.md) for standalone synthetic implementation. The selected ID must match both the wrapper and the encrypted database identity. A valid older pair for the same ID can still pass. The storage checks rely on an access-restricted application root and cooperating writers. Before integration, verify root ACL provisioning and path behavior on supported Windows configurations. Human review remains pending for recovery, enrollment and peer authentication, and credential capture and release. M0.5 exercises only harmless status traffic. Mobile and sync require their own threat reviews before implementation. Real credentials and public release require independent assessment, remediation and explicit human authorization.

The repository user authorized the [M2.3 lifecycle contract](VAULT_LIFECYCLE_REVIEW.md) for synthetic implementation. The standalone native owner serializes revocation and result publication. Offline guesses and complete rollback of an older matching pair remain possible. Platform notification delivery, power-loss durability and client integration require separate evidence.

The repository user approved the [M2.4 recovery contract](BACKUP_RESTORE_REVIEW.md) for synthetic implementation. The format authenticates the complete backup pair. Activation retains the prior encrypted generation and requires a current verified preview. A valid older backup remains restorable with its passphrase and explicit confirmation. Production Windows ACL provisioning and restart durability remain review requirements.

The [M2.5 resilience evidence](PROGRESS.md#m25--vault-resilience-and-recovery-evidence) covers termination of a synthetic process during a vault transaction. The native owner rejected the interrupted pair and recovered from an authenticated backup while preserving the interrupted files. Physical power loss and production filesystem behavior still require separate verification.

The repository user approved the [M3.1 desktop trust boundary](DESKTOP_TRUST_REVIEW.md) for synthetic implementation. The Windows owner verifies the app-managed volume, directory identity, and permissions at startup and before create or unlock. The bundled `main` webview receives a per-document identifier. Unlock and record commands carry the generation from a recent status reply. Rust checks the document at dispatch, the session generation during execution, and both during record-reply submission. Lock, reload, inactivity, or Windows lifecycle notifications revoke the relevant admissions. Record IPC covers bounded metadata search, one metadata detail and revision-checked sample edits. Password and notes fields are outside the editor’s IPC, and Rust supplies the public sample passphrase and sample record password. Secret-bearing commands, selected backup paths, and physical Windows lock and suspend delivery retain separate evidence requirements. The loopback preview has no vault state or command handlers.

Desktop settings contain only theme and the bounded inactivity timeout. The bundled document can read preferences, and Rust checks a current onboarding or locked admission before saving. The protected application root owns the fixed preferences path. Rust rejects reparse points, hard links and files with unapproved access controls. The runtime uses five minutes if preferences are missing or unreadable. OS session lock and suspend remain mandatory independently of the configured inactivity timeout.

The synthetic desktop generator checks the document and unlocked admission before generating and again when submitting the reply. Only a newly generated sample crosses the bridge. Reveal checks that the same admission is still unlocked. The renderer drops the sample at expiry, on panel close, or when the desktop observes a lock. Generation leaves the vault’s idle deadline alone. Suppressing IPC body logging and keeping generation out of clipboard and persistence flows remain necessary. Renderer memory and display remain visible to a compromised host or trusted renderer. [Tauri capabilities](https://v2.tauri.app/security/capabilities/)

Synthetic desktop backup uses the closed vault and a native-selected local folder. Rust binds a private backup subfolder and its ancestors before scheduling archive work, verifies the ciphertext archive, and rechecks the locked admission and destination ACL before no-replace publication. The webview receives a status without the selected path. The operating system or another installed application may still sync a user-chosen local folder. [Desktop backup decision](DECISIONS.md#m31--synthetic-desktop-backup-destination)

Desktop restore of an existing synthetic vault uses a local read-only archive handle and the native encrypted stage. The archive ID must match the selected vault. The bundled renderer receives a summary and a single-use token while Rust still holds the stage. A fresh picker request, cancellation, expiry or session revocation clears the review. Activation checks the session again before switching the selected encrypted generation and retains the previous one. The native file dialog returns a path, so the handle binds the file from the moment Rust opens it. Confirmation always uses the already verified stage. [Desktop restore decision](DECISIONS.md#m31--restore-into-the-locked-sample-vault)

First-run restore publishes a primary vault only after the native owner authenticates a sample archive and receives confirmation for its still-current review. The encrypted stage stays under the protected application root. Manual lock, navigation, Windows lifecycle revocation and expiry remove the review. A competing creation or occupied primary path cannot be replaced by the first-run restore. [First-run recovery decision](DECISIONS.md#m31--restore-during-first-run-onboarding)

The approved browser fixture binds the current native port to in-memory certificate pins approved in both trusted surfaces. It uses synthetic `ping` and `status` only. Before TLS connects, closing a browser port removes the adapter key while the desktop review may remain visible until cancelled or expired. A replacement port needs its own adapter approval. The fixture assumes the harness owns the temporary host registration and protects both approval surfaces. The production installation identity, persistent trust, revocation and single vault owner remain review requirements. [Windows service IPC design](NATIVE_IPC.md)

Production enrollment also needs proof that the installed browser adapter alone can exercise its enrolled authentication on an approved live port. A service-side ACL protects only the resources it covers. A correctly authenticated old enrollment record can still predate revocation, so restart and recovery require current trust state. Same-user compromise of an approved component remains a residual risk. [Production IPC review](NATIVE_IPC.md#m32-production-ipc-security-review)

The approved two-browser fixture connects separately enrolled ports to a single protected synthetic `PrimaryVault`. Global lock retires both sessions and peer revocation retires only the affected port. A bounded handoff checks the current peer and owner admission before publishing an unlocked result. Already submitted bytes may still arrive. The native console drives injected Windows lock and suspend transitions. Physical notification delivery and installed browser identity remain open. [Shared-owner fixture](NATIVE_IPC.md#approved-two-browser-synthetic-owner-fixture)

The M3.3 fixture binds a one-use synthetic fill grant to the approved native port, current owner admission, selected record revision and exact browser context. The worker checks popup lifetime and the same native port before delivering to the approved document. The isolated script checks the original form again before writing. Invalidation before native handoff suppresses values there. Later observed invalidation suppresses browser delivery. Synthetic values live in the disposable fixture, and the standard build excludes the fixture release operations. [Synthetic fill contract](NATIVE_IPC.md#approved-m33-synthetic-selection-and-fill)

The approved M3.4 fixture adds an explicit capture click and a separate confirmation. The worker holds the candidate only during review and sends the password only for a confirmed write. Native admission and the expected revision guard the transaction. Cancellation before admission prevents the write. An admitted commit can finish while locking, and loss of the reply can leave the outcome unknown. The popup requires a fresh review before another attempt. [Manual save contract](NATIVE_IPC.md#approved-m34-manual-synthetic-save-and-update)

The approved M3.4 submission offer treats a fixture form event as a potentially attacker-controlled, value-free hint. A spoofed or stale hint can at most affect a toolbar indicator. The verified popup still requires a capture click and a separate confirmation under the existing native admission rules. [Submission offer review](NATIVE_IPC.md#approved-m34-submission-triggered-save-offer)

The approved identifier-first launcher is limited to the fixture's exact top-level `/identifier` document and the existing optional loopback grant. The isolated script checks field metadata and the background compares the sender's document with the current top frame before opening the toolbar. The toolbar shows navigation guidance and no account data. Continue opens the separate login route without carrying the email field. [Identifier-first launcher contract](NATIVE_IPC.md#approved-identifier-first-launcher-slice) · [Browser scripting API](https://developer.chrome.com/docs/extensions/reference/api/scripting)

### Installed synthetic status boundary

The [installed-status experiment](NATIVE_IPC.md#proposed-m35-installed-status-experiment) uses a single local pipe instance. Its protected ACL grants limited client rights to the logon and package SIDs. Separate allow entries do not prove that a process has both identities. Require matching session, token logon, package family and full version, AppContainer SID, executable and live process on both ends. Query peer IDs from the connected pipe, hold the process handles and recheck before admission and each reply. [Windows client process query](https://learn.microsoft.com/en-us/windows/win32/api/winbase/nf-winbase-getnamedpipeclientprocessid) · [Windows server process query](https://learn.microsoft.com/en-us/windows/win32/api/winbase/nf-winbase-getnamedpipeserverprocessid)

The fixed extension ID is public and its origin argument can be copied. The controlled guest, trusted approval displays and independent public-chain comparison remain essential. TLS 1.3 with exact peer certificates distinguishes the approved instances. Package identity alone cannot establish browser provenance or role. A competing process can still cause denial of service. Deny pre-admission operations, serialize each nonblocking response write poll with revocation, and check approval at browser publication. Revocation cannot withdraw bytes already delivered. Approval expires after two minutes and is never stored. No durable revocation or rollback protection is claimed.
