# IMPLEMENTATION.md — Local-First Password Manager

> Version: 1.1 | Planning baseline: 2026-12-08 | Status: proposed, not implemented or audited
>
> This is the implementation contract for the coding agent. The project is a Proton Pass-inspired password manager with a KeePass-inspired local-first architecture. Build original branding and UI; do not copy proprietary assets. The product must never require a cloud credential database or online account.

## 0. Instructions to the coding agent

Read `AGENTS.md` for persistent project instructions and sections 21–24 for the plugin execution overlay. `PRODUCT.md` and `DESIGN.md` are concise frontend context, not separate requirements. The v1.1 update preserves the v1.0 architecture, security requirements, milestones and acceptance criteria; plugin use is a development-time concern only.

1. Read this entire document before modifying code. Inspect the existing repository, preserve unrelated work, and adapt paths only if the repository already has a sensible structure. If empty, scaffold the monorepo in section 7.
2. Start with **Milestone 0**, then implement milestones sequentially. Do not attempt every platform in one change. The first usable target is Windows + Chrome/Edge with an encrypted native vault, followed by other desktop browsers and operating systems. Mobile and synchronization are separate releases.
3. For each milestone, implement small vertical slices, add tests, run the applicable checks, and update `docs/PROGRESS.md` with completed work, exact commands/results, limitations and next task. Never mark a test as passing unless actually run. Maintain `docs/DECISIONS.md` for architectural changes and `docs/THREAT_MODEL.md` for security assumptions.
4. Use only synthetic credentials and controlled local fixture websites until security release gates pass. Development builds must visibly identify themselves. No real credential collection in tests, no secrets in prompts, logs, analytics, screenshots, fixtures, Git history or CI artifacts.
5. Do not substitute a plaintext or browser-stored credential database when SQLCipher is unavailable. Stop that integration, report the blocker and continue independent work. Do not invent cryptographic protocols or silently weaken authentication to make a test pass.
6. Pin compatible dependency versions, commit lockfiles, use official documentation linked below, verify platform APIs and package licenses at implementation time. No remote scripts, third-party trackers, cloud SDKs or runtime CDN dependencies.
7. Use strict TypeScript and Rust error handling, typed boundaries, minimal privileges, clear failure states and accessible UI. Do not introduce a general-purpose native command, shell execution, file access or SQL endpoint. Prefer small modules and explicit domain types.
8. Where requirements are ambiguous, choose the conservative option, document it and keep it behind a feature flag if appropriate. Obtain human review for changes to crypto, trust boundaries, sync protocols, credential capture/release, permissions or recovery behavior. Do not publish or distribute builds without explicit authorization.

**First action:** inspect tools and repo; create the skeleton, threat model, fixture login app, test commands and CI. Implement a synthetic-only inline UI and an independent SQLCipher proof of concept before connecting the real vault. Section 17 gives the exact order and exit criteria.

## 1. Product vision and scope

Build a privacy-first, account-free, offline-first password manager for Windows, macOS, Linux, Chrome, Edge, Brave, Firefox, Android and iOS/iPadOS. Safari desktop extension is a later compatibility target. The user owns the local encrypted vault and its backups. A website need not integrate with our product. Browser content scripts detect supported forms and show an inline icon, saved account selector, password generator and a consent-based save prompt. Mobile uses OS-provided autofill rather than expecting desktop-style extensions in every mobile browser.

Product tagline: **Your passwords. Your devices. Your control. No cloud required.**

Goals: reduce reliance on centralized credential storage; make offline password managers easy to use; allow safe local backup and optional direct device synchronization. Avoid claiming that local storage is inherently safer than cloud encryption or that every website is compatible.

Non-goals: hosted credential backend; remote password recovery; scraping browser-stored passwords; importing from OS/browser secret stores without explicit supported export; tracking browsing history; collecting arbitrary input or keystrokes; automatically submitting login forms; bypassing site/browser security; passkeys, payments, sharing or background internet sync in MVP.

### 1.1 User journeys

- Install native app and extension → create vault → choose master passphrase → configure access to approved websites → unlock → add a login manually or save a login with consent.
- Visit a matching HTTPS site → detect login form → show inline icon → choose account in a trusted extension surface → verify origin and document → fill selected visible fields only. User submits.
- New account → choose generate → review and fill generated password → explicitly save/update login.
- Lock vault manually or on timeout → all credential actions fail closed → unlock in native UI.
- Back up encrypted vault → restore with correct master password on same or other device; no company recovery.
- Later: pair phone and PC using verified local connection → exchange encrypted changes → each device works offline independently.

## 2. Requirements and prioritization

P0 = first desktop MVP; P1 = subsequent desktop/mobile expansion; P2 = advanced release; P3 = future research. All security gates apply regardless of priority.

| ID | Requirement | Priority |
|---|---|---|
| FR-001 | Create local vault, first-run onboarding | P0 |
| FR-002 | Master password unlock and change | P0 |
| FR-003 | Authenticated encrypted credential storage | P0 |
| FR-004 | Credential CRUD, reveal and copy on demand | P0 |
| FR-005 | Detect supported login forms | P0 |
| FR-006 | Inline icon and account selection experience | P0 |
| FR-007 | User-approved origin-verified autofill | P0 |
| FR-008 | User-approved save/update on login | P0 |
| FR-009 | Secure password generator | P0 |
| FR-010 | Search and filtering | P0 |
| FR-011 | Manual lock and automatic lock | P0 |
| FR-012 | Encrypted backup and restore | P0 |
| FR-013 | Multiple desktop browsers and OSs | P1 |
| FR-014 | Multiple logical vaults | P1 |
| FR-015 | Optional biometric/device-bound unlock | P1 |
| FR-016 | Explicit CSV and KDBX import/export | P1 |
| FR-017 | Offline password strength analysis | P1 |
| FR-018 | Offline duplicate/reuse detection | P1 |
| FR-019 | Android AutofillService and provider integration | P1 |
| FR-020 | iOS credential provider extension | P1 |
| FR-021 | QR-assisted device pairing | P2 |
| FR-022 | Authenticated local Wi-Fi synchronization | P2 |
| FR-023 | Secure notes | P2 |
| FR-024 | Identity management | P2 |
| FR-025 | Payment card management (separate risk review) | P2 |
| FR-026 | TOTP authenticator | P2 |
| FR-027 | Optional password history | P2 |
| FR-028 | Passkey management (WebAuthn/platform review) | P3 |
| FR-029 | Encrypted credential sharing | P3 |
| FR-030 | Optional offline recovery key | P3 |

### 2.1 Nonfunctional requirements

These are proposed targets to measure on representative hardware, not current benchmarks.

| Requirement | Acceptance target |
|---|---|
| Login detection | Typical fixture forms detected within 200 ms (p95 after DOM availability) |
| Vault search | p95 < 200 ms for 10,000 synthetic entries, unlocked |
| Autofill | p95 < 300 ms after approval, unlocked, excluding user interaction |
| Capacity | 10,000 credentials minimum, tested |
| Offline | All core operations work with network blocked |
| Accessibility | WCAG 2.2 AA target; keyboard, screen reader, zoom and reduced motion |
| Auto-lock | Default 5 minutes inactivity; configurable; lock on OS session lock and suspend where supported |
| Confidentiality | No plaintext secrets in persistent files, storage, logs or telemetry outside deliberately requested plaintext export |
| Durability | Atomic transactions; tested recovery and restore; no silent overwrite or empty-vault fallback |
| Release | Independent security review, remediation and retest before real credentials/public release |

## 3. Technology stack and decisions

| Layer | Choice |
|---|---|
| Browser extension | WXT, React, TypeScript, Vite; Manifest V3 on Chromium; supported Firefox manifest target |
| UI | Tailwind CSS, selected shadcn/ui components, Lucide React; local assets only |
| State and validation | Zustand for nonsecret UI state; Zod at TypeScript message boundaries; Rust Serde and explicit validation |
| Form detection | Isolated-world content scripts, DOM APIs, MutationObserver, WXT ShadowRoot UI |
| Desktop | Tauri 2 + React; restricted capability commands |
| Native local backend | Rust, Cargo workspaces; native messaging adapter + single vault service |
| Database | SQLCipher 4 family via compatible rusqlite build; verify SQLCipher actually linked |
| Cryptography | RustCrypto Argon2id and AES-256-GCM for key wrapping; OS CSPRNG; SQLCipher native encrypted pages |
| Key/memory handling | secrecy/zeroize where useful, OS secure storage; no claim of perfect memory erasure |
| Browser IPC | WebExtensions runtime messaging, Native Messaging |
| Local desktop IPC | OS-protected named pipes on Windows; Unix domain sockets on macOS/Linux; authenticated client enrollment as described below |
| Mobile | Kotlin + Jetpack Compose + JNI; Swift + SwiftUI + Rust FFI; consider UniFFI for shared bindings |
| Sync (later) | rustls TLS 1.3, authenticated pairing, mDNS discovery, application-level revision protocol |
| Interoperability | KDBX 4.1 import/export through reviewed compatible library, not primary storage |
| Testing | Vitest, Playwright Chromium persistent context, Rust tests, property/fuzz tests, native platform tests |
| Build/CI | pnpm workspaces, Cargo workspaces, Git, GitHub Actions; signed release artifacts |
| Hosted services | None for vault operations; optional explicitly disclosed update infrastructure only |

SQLCipher is the single primary vault format. Earlier consideration of KDBX as primary is superseded; implement KDBX interoperability only after round-trip and library maturity checks. IndexedDB may hold non-sensitive preferences or synthetic test data; it is not a second production vault. No MongoDB, PostgreSQL, Firebase, Express, Flask, Docker or cloud infrastructure is required for the core product. Rust is chosen to reduce memory safety risks, not to guarantee security. Native mobile is chosen for provider APIs rather than maximizing UI reuse.

## 4. System architecture and trust boundaries

```mermaid
flowchart TD
  Web[Untrusted HTTPS website] --> CS[Isolated content script / inline icon]
  CS --> BG[Extension background: policy and routing]
  UI[Trusted extension popup or page] --> BG
  BG <--> NM[Browser native messaging adapter]
  NM <--> S[Local Rust vault service]
  Desk[Tauri desktop UI] <--> S
  S --> Core[Shared Rust vault and crypto core]
  Core --> DB[(SQLCipher vault + wrapped-key metadata)]
  Phone[Native Android / iOS app and OS provider] --> MC[Shared Rust core on phone]
  MC --> MDB[(Independent encrypted mobile vault)]
  S <-. Later: paired authenticated local sync .-> MC
```

- Website DOM and page scripts are untrusted. An isolated content script is not a fully trusted secret store; it only receives a selected credential for a verified fill. Shadow DOM isolates styling, not security.
- Trusted extension popup/page or native UI owns authorization, unlock prompts, save confirmation, sensitive account selection, reveal and copy. Inline icon can open the trusted selection surface. A polished inline selector showing minimal metadata may be introduced only after dedicated spoofing and authorization review. Do not collect a master password inside website DOM, iframe or content script.
- Background validates runtime sender, tab/frame/document identity, scheme, origin, request size and action. No external messaging endpoints or arbitrary page-to-background bridge. Use browser APIs for navigation context, not a URL claimed by webpage data.
- Native Messaging uses local stdio, not HTTP. Browser launches an adapter process per connection as needed. Adapter communicates with a single per-user vault service; do not instantiate independent unlocked vault owners per browser. The vault service owns database connections, lock state, key material and policy.
- Native host allowlists are necessary but do not authenticate arbitrary local executables. Protect local IPC with OS ACLs, per-installation enrollment, scoped sessions and replay-resistant request binding; do not claim this defeats malware running as the same user. Design and review the client authentication mechanism before enabling secret-bearing requests. Use explicit native consent for extension enrollment and sensitive release where required by threat model. No localhost HTTP API or listening TCP port in MVP.
- Desktop webview is a distinct boundary: narrow Tauri commands, deny remote navigation and broad file/shell/network access, use CSP and restrict capabilities. Avoid sending entire decrypted vault to JS.
- On mobile, use the same core format through reviewed FFI, private app storage and OS provider lifecycle; separate device keys. No dependence on desktop availability after vault import or pairing.

## 5. Threat model and mandatory security requirements

### 5.1 Assets and adversaries

Assets: master passphrase, derived key, database key, credentials, URLs/usernames, notes, recovery material, backups, device identities, unlock state and release authorization. Treat account metadata and browsing domains as sensitive.

| Threat | Controls / residual risk |
|---|---|
| Stolen locked device or vault file | Argon2id, random vault key, authenticated wrap, SQLCipher; weak master passwords still vulnerable to offline guessing |
| Phishing or lookalike domain | Exact normalized HTTPS origin by default, no cross-domain or suffix matches, clear origin in trusted UI |
| Malicious site / compromised renderer | Minimal messages, verified sender/document, explicit user selection, no hidden fields; filled passwords become readable to destination page |
| UI spoofing / clickjacking | Trusted authorization UI, no page master password prompt, revalidate focus and context, origin display |
| Malicious extension / same-user malware | Narrow permissions, isolated native core, OS ACLs; cannot guarantee protection against compromised OS, browser, keyboard or privileged processes |
| Local IPC spoofing / replay | Reviewed enrollment, peer checks where available, scoped authenticated sessions, nonce/request expiry and rate limits |
| Data corruption / crash / disk full | Transactions, durable writes, encrypted verified backups, recovery flow |
| Dependency compromise | Pinned dependencies, SBOM, audit, signed updates, review of install scripts |
| Lost devices and forgotten master password | Offline backups and clear recovery limitations; no hidden backdoor |
| Sync MITM / rollback / conflict | Authenticated pairing, TLS peer pinning, revisions and replay defense, later reviewed protocol |

Write a data-flow diagram, threat inventory and abuse cases in `docs/THREAT_MODEL.md`. Review against OWASP and platform security guidance before each release. Residual risk: local attackers with same-user access, administrator rights or compromised browser can potentially obtain secrets during unlock/fill; SSD wear leveling, memory paging, OS clipboard/history and external backups prevent absolute erasure guarantees.

### 5.2 Cryptography and key lifecycle

- Generate a 256-bit random database encryption key (DEK) with OS randomness. Derive a 256-bit key-encryption key (KEK) from the master passphrase using Argon2id with a random >= 16-byte salt. Initial engineering benchmark profile: 64 MiB, 3 iterations, parallelism 1; benchmark across supported hardware, document chosen parameters and minimum policy; reject unbounded or downgraded parameters. Prefer stronger settings where viable. Do not treat this as independently reviewed.
- Wrap DEK using AES-256-GCM with a fresh 96-bit random nonce for every wrap under a key; authenticate format version, vault ID, KDF parameters and purpose using deterministic versioned associated data. Use reviewed libraries and test vectors. Validate sizes and parameter bounds before KDF; reject tampered metadata and unknown versions. Never store KEK, DEK or master passphrase in plaintext on disk.
- Store only public format metadata, salt, nonce, wrapped DEK and version alongside the encrypted database. Authenticate by unwrap plus successful database validation. No separately stored fast password hash. Do not normalize, trim or truncate master passphrases silently; define encoding and input bounds consistently across platforms.
- Open SQLCipher using documented raw-key API/semantics, before any schema query; verify cipher availability (`cipher_version`) and integrity. An incorrect key/corrupted database must never cause recreation. Use parameterized queries, memory temp storage where appropriate, tested encrypted journal/WAL behavior and safe file permissions. Do not confuse SQLCipher's page cipher with AES-GCM key wrapping.
- Unlock: derive KEK, unwrap DEK, verify vault and schema, create bounded session. Lock: revoke authorizations, purge caches, close DB connections, clear key buffers where possible and notify all clients. Lock on idle, sleep/session lock where supported, explicit request, service restart; monotonic clock for idle timers. Never keep unlocked state in browser persistent storage.
- Master password change: require current master passphrase; generate fresh salt/nonce, derive new KEK and rewrap same DEK atomically; keep DB intact. Old backups may still unlock with old password. Separate DEK rotation is an explicit future operation for compromise remediation.
- Biometric unlock later: use device-bound OS key protection (Windows DPAPI with suitable user-presence mechanism, macOS/iOS Keychain access controls, Android Keystore + BiometricPrompt). Biometrics authorize use of a key; they are not a password or encryption key. No silent weaker fallback; require master passphrase after enrollment changes/revocation as appropriate.
- Rate limit interactive unlock attempts with bounded backoff; explain that offline copies bypass rate limits. Never permanently wipe a vault after failed attempts. Enforce no secret logging, no generic panic dumps or crash uploads with secret material; best-effort zeroization does not erase all JS/OS copies.

### 5.3 Local storage layout

Use platform app-data APIs, not hardcoded home paths. Example:

```text
Windows: %LOCALAPPDATA%/<Product>/
macOS:   ~/Library/Application Support/<Product>/
Linux:   $XDG_DATA_HOME/<product>/ (fallback ~/.local/share/<product>/)
  vaults/<vault-id>/vault.db       # SQLCipher
  vaults/<vault-id>/key.json       # authenticated wrapped DEK; public format metadata
  settings.json                    # non-sensitive preferences only
  backups/                         # optional encrypted backups
  runtime/                         # protected local IPC metadata as appropriate
```

Mobile: Android private no-backup storage or explicit backup exclusion rules; iOS App Group container with appropriate file protection and backup exclusion; shared Keychain access only where needed. Verify backup exclusions and no iCloud Keychain synchronization for device-only keys. Browser storage holds preferences/flags only; no passwords, DEKs, plaintext candidate buffers or account index. Avoid `storage.sync` entirely for vault data. Apply owner-only permissions/ACLs, safe file creation, no symlink/path traversal, atomic metadata replacement, directory sync where supported. Uninstall extension must not remove native vault. Uninstalling native app must present clear retention/delete behavior; don't promise forensic erasure.

## 6. Vault model and interfaces

MVP: one physical vault, one default logical vault; schema designed for multiple logical vaults later. All sensitive records reside within SQLCipher. Use UTC timestamps, UUIDs from secure randomness, foreign keys, transactions and integer revisions. Suggested schema (adjust types/migrations in code, document decisions):

| Table | Key fields |
|---|---|
| schema_migrations | version, applied_at |
| vaults | id, name, created_at, updated_at |
| credentials | id, vault_id, title, username, password, notes, favorite, created_at, updated_at, revision |
| credential_origins | id, credential_id, canonical_origin; unique pair and indexed origin |
| folders / tags / credential_tags | optional P1 organization |
| secure_notes / identities / payment_cards | deferred P2 migrations, separate typed schemas |
| password_history | deferred, opt-in retention limits |
| trusted_devices / sync_metadata / change_log | deferred P2 sync migrations |
| settings | vault-specific sensitive preferences only |

`password` above denotes a secret field inside the encrypted DB, never a plaintext disk column outside SQLCipher. Do not create tables for deferred features until required. No search index outside the encrypted vault. For MVP use exact origin index plus title/username filtering with bounded results. Search never returns password fields. Database migrations are forward-only, versioned, backed up first and tested against older synthetic fixtures. Reject future schema versions without modifying files.

### 6.1 Domain operations (Rust)

`create_vault`, `unlock`, `lock`, `status`, `change_master_password`, `list_credentials`, `get_metadata`, `create_credential`, `update_credential(expected_revision)`, `delete_credential(expected_revision)`, `find_candidates(origin)`, `authorize_fill(context, selection)`, `release_selected_credential(authorization)`, `generate_password`, `create_backup`, `restore_backup`, `import_preview`, `import_commit`.

Use `SecretString`/secret byte types, redacted Debug implementations, typed errors, bounded pagination and validated lengths; never serialize secrets unless explicitly needed for an approved operation. Separate general management commands from narrowly scoped extension commands. Do not expose raw DB access or arbitrary file paths to content scripts. Use conflict error on stale revisions.

### 6.2 IPC protocol

Versioned JSON envelope on browser native messaging (`stdin/stdout`, platform-specified 32-bit length framing; stdout is protocol only). Bound request size well below browser limits, parse defensively, reject unknown fields/ops, sanitize errors. Native adapter and vault service use independently defined protected local IPC. Use correlation IDs and finite timeouts; retry only idempotent operations, never retry a write blindly. Protocol examples contain no secrets:

```json
{"version":1,"id":"request-id","op":"status","payload":{}}
```

```json
{"version":1,"id":"request-id","ok":false,"error":{"code":"VAULT_LOCKED","message":"Unlock the vault to continue."}}
```

| Operation | Authorized caller | Result / restriction |
|---|---|---|
| status / protocol handshake | Enrolled client | locked/unlocked state, compatible version, no secrets |
| request candidates | Background with verified context + user interaction | Minimal metadata or opaque choices, bounded list |
| authorize fill | Trusted selection surface through background | One-use, short-lived, scoped authorization |
| release fill | Background, exact context and token | One selected credential, never bulk export |
| save/update | Trusted confirmation surface through background | Accepted candidate only; current revision check |
| lock | Enrolled client | Revokes sessions/authorizations |
| unlock / change master | Native trusted UI | No master password through content script |
| CRUD / reveal / backup / restore | Native trusted UI | Explicit authorized operations, locked-state enforcement |

Context binds browser client session, tab ID, frame ID, document identity (browser document ID where available, otherwise per-navigation generation), normalized origin, selected item, operation and expiry. Background verifies sender and current navigation before approval and immediately before delivery; content script checks form/visibility and document again before fill. Native service checks scoped session and item origin. The native service cannot independently know webpage origin; it relies on the authorized extension and its enforcement. Do not let content scripts mint authorizations. No trust in user-gesture claims supplied by webpages; use trusted extension UI interaction. Error codes include `HOST_UNAVAILABLE`, `PROTOCOL_MISMATCH`, `VAULT_LOCKED`, `UNAUTHORIZED`, `ORIGIN_MISMATCH`, `STALE_CONTEXT`, `INVALID_INPUT`, `CONFLICT`, `INTEGRITY_FAILURE`, `IO_FAILURE`, `RATE_LIMITED`.

## 7. Monorepo structure

```text
password-manager/
  apps/
    browser-extension/
      entrypoints/{background.ts,content.tsx,popup/,options/}
      components/                 # icon, selector, save prompt, generator
      autofill/                    # detector, classifier, observer, origin, fill coordinator
      services/                    # validated messaging, permissions, lifecycle
      wxt.config.ts
    desktop/
      src/                         # React views, trusted desktop commands
      src-tauri/{src/,capabilities/,tauri.conf.json,Cargo.toml}
    android/                       # later
    ios/                           # later
  crates/
    vault-core/                    # domain, repository, migrations
    crypto-core/                   # KDF, wrapping, random generation
    key-management/                # lock state, platform protection
    vault-service/                 # single owner, policy, protected IPC
    native-host/                   # native messaging framing and adapter
    protocol/                      # message types and validation
    password-generator/
    import-export/
    sync-engine/                   # later
    mobile-ffi/                    # later
  packages/{ui,types,validation,messaging}/
  tests/{fixtures,unit,integration,security,e2e}/
  scripts/                         # build, host registration, smoke tests
  docs/{ARCHITECTURE.md,THREAT_MODEL.md,DECISIONS.md,PROGRESS.md,SECURITY.md}
  .github/workflows/
  Cargo.toml
  Cargo.lock
  pnpm-workspace.yaml
  pnpm-lock.yaml
  package.json
  README.md
  IMPLEMENTATION.md
  SECURITY.md
  .gitignore
```

Do not generate empty packages just for deferred scope. Use shared schemas or contract tests to ensure TS/Rust message compatibility. Document native host install paths and browser IDs per platform and environment. Use distinct development/release host names and extension IDs; do not allow wildcard caller IDs.

## 8. Browser extension implementation

### 8.1 Permissions and lifecycle

Start with a WXT React TypeScript extension targeting Chromium MV3. Declare `nativeMessaging` only when connecting the native host; request `storage` for settings if needed. Use `activeTab`/`scripting` for user-triggered access where supported; request optional HTTPS host permissions when the user enables automatic form detection on particular sites or chooses all HTTPS websites. Explain why broad access is required for automatic detection; access is optional and revocable. Verify dynamic content script registration support per browser. Do not request cookies, webRequest, history, clipboard read, downloads or all-frame access unless a specific reviewed feature requires it. No remote code, externally connectable messaging, or arbitrary webpage bridges. Disable incognito/private mode by default; review before enabling.

- MVP: top-level HTTPS documents only, with controlled localhost fixture exception in development build only. Ignore HTTP, browser internals, extension store pages, file URLs, opaque origins, sandboxed/cross-origin frames and unsupported schemes. No wildcard matching for credentials. Same-origin iframe support is later and must be tested; cross-origin frames require separately verified frame origin and an explicit policy/review.
- Register background event listeners synchronously at startup. MV3 worker can suspend/restart; do not keep authoritative unlock state there. Query native status on reconnect; invalidate pending authorizations on disconnection, navigation, tab closure or lock. Reconnect with bounded backoff. Native service owns session lifetime.
- Use browser-specific native host registration, extension manifest validation, and permission tests. Browser installation must be manual in development and through official stores in production. Do not silently install extensions or disable browser protections.

### 8.2 Form detection engine

Implement modular detector, field classifier, observer and UI positioning with unit tests. Use standardized field types and autocomplete semantics first (`username`, `email`, `current-password`, `new-password`); then use accessible labels, input names/IDs, nearby form structure and visibility. Classify login, registration, change-password and unknown contexts; ignore OTPs, search fields, payment fields and unrelated inputs. Do not read field values during detection. No generic keystroke or input recording.

Use a bounded initial scan and debounced MutationObserver on DOM changes. Track elements with weak references; deduplicate icons, clean up on detached/replaced elements, observe SPA navigation and rerender. Avoid global high-frequency polling and layout thrashing. Use visible/enabled/editable checks, meaningful geometry and correct form grouping; skip hidden, disabled, read-only, ambiguous or honeypot fields. Test open shadow roots where accessible; closed shadow roots are unsupported. Multi-step forms are a P1 enhancement with explicit context, not a reason to cache all input. If confidence is low, provide a manual fill action in trusted UI instead of guessing.

### 8.3 Inline UI

Inject a small original-branded icon near supported visible login fields using WXT `createShadowRootUi` or an equivalent isolated style container. Avoid changing form structure or site functionality. Handle scroll, resize, zoom, responsive layouts, dark mode, RTL, overlapping site eye icons and focus navigation. Accessible button label: `Open password manager`. Do not misrepresent site affiliation. Icon interaction opens a trusted browser extension selection surface for MVP (popup/extension page as supported, with a user-click fallback); page-origin UI must not request master password. Do not expose account names to an untrusted page just to draw an icon. Display verified origin, locked/no-matches/host-missing states, account selection and generate-password action. Later inline dropdown parity requires explicit threat-model review, including page spoofing and clickjacking; keep trusted confirmation for sensitive release.

### 8.4 Autofill use case and origin policy

- User initiates icon or trusted extension UI; background obtains browser-verified tab and origin context.
- Canonicalize using standard URL parser, HTTPS scheme, IDNA hostname and effective port. Exact origin equality is the default, not substring, regex, hostname suffix or eTLD+1 matching. Display canonical origin in approval UI, including port and punycode when useful. Reject opaque or invalid origins, userinfo in saved URLs and unverified contexts. Users may explicitly add additional origins per entry through trusted management UI; do not automatically infer sibling subdomains, SSO aliases or redirects.
- Native service queries only matching entries and returns minimal candidate metadata to trusted UI; content script does not receive the full candidate list by default. If locked, open native unlock flow and revalidate context afterward.
- User selects an entry; background obtains one-use scoped authorization. Verify current document and frame again before delivery. Check the intended fields are still connected, visible and in the expected form; if form action points to another origin or is ambiguous, refuse automatic fill and offer manual trusted copy with warning if appropriate.
- Fill only selected fields with browser-compatible input behavior; test React controlled inputs and native forms. Never submit the form automatically. Never fill a hidden field, iframe not approved by policy or stale document. On mismatch, abort and discard authorization.
- Keep plaintext in transit/in memory only as necessary; no console logs, DOM data attributes, local/session storage, page events containing raw credentials, or generic cache. Once filled, the website can read field values; this is an unavoidable part of autofill.

### 8.5 Consent-based save and update use case

Only detect a save opportunity on supported login/registration submissions or via explicit user invocation. The extension may temporarily hold a candidate locally for the explicit save UX; do not capture all inputs or continuously monitor values. Restrict to the relevant visible username/password fields and current approved HTTPS origin; do not infer login success from submission alone. The preferred initial implementation is manual `Save current login` invoked by user with trusted confirmation, then add an automatic offer for well-understood submissions after review. Show verified origin and masked candidate preview in trusted UI with `Save`, `Update`, `Not now` and `Never for this site`. Never persist without affirmative consent. Do not capture unlock passphrases entered into our own UI.

Keep a candidate only in narrowly scoped volatile memory for a short documented TTL (proposed maximum 60 seconds); clear on cancellation, timeout, lock, tab close or incompatible navigation. If the worker stops or a candidate cannot be preserved safely across navigation, discard it and offer manual entry; do not persist plaintext for convenience. Treat multi-step capture as deferred. Exact origin + username match can offer update; never silently overwrite. Keep previous entry unchanged if user cancels or a write fails. No monitoring of other fields or sites. Use only synthetic data during development and testing.

### 8.6 Generator and preferences

Use OS CSPRNG via native core, or Web Crypto `getRandomValues` for extension-local generation with reviewed unbiased sampling. Default proposed length 20, configurable 12–128; options for uppercase/lowercase/digits/symbols and optional exclusions. Reject impossible constraints, ensure selected categories without predictable positions, never use `Math.random`. Provide passphrase generation with a reviewed wordlist later. Generator values are not persisted until explicit save. Settings: site denylist/permission controls, theme, language, auto-lock, clipboard timeout, save prompts, diagnostics off. Store only nonsecret settings; treat denylist as sensitive browsing metadata and preferably keep it in the vault or local protected preferences with disclosure.

### 8.7 Browser compatibility matrix

| Scenario | P0 | Later / fallback |
|---|---|---|
| Plain HTML login and registration | Yes | — |
| React/Vue/Angular controlled inputs | Supported fixtures | Additional framework/site regression cases |
| SPA forms and modal dialogs | Yes | Performance tuning |
| Multi-step login | Manual selection/fill | P1 scoped state machine |
| Open shadow roots | Best effort after tests | P1 improvements |
| Closed shadow roots | Unsupported | Manual action |
| Same-origin iframes | No | P1 verified frame handling |
| Cross-origin iframes | No | Separate reviewed policy |
| HTTP, privileged pages, restricted stores | No | No silent workaround |
| CAPTCHA, MFA, passkeys | No bypass | TOTP/passkey features later |

Real-site compatibility checks for GitHub, Google, Microsoft, Amazon, LinkedIn and other popular services may be performed manually with authorized synthetic/test accounts after review; never automate credential collection from real users. Do not promise universal support. Provide a per-site disable control and manual copy fallback.

## 9. Desktop application implementation

Use Tauri 2 with bundled React UI. The desktop app provides trusted onboarding, vault unlock and CRUD; the Rust vault service owns the database. Define a single owner per OS user and vault, with protected local IPC, graceful shutdown and a lock state on restart. Build a native host executable as an adapter, not a second vault. Installer registers the host manifest with exact permitted production extension IDs (Chromium `allowed_origins`, Firefox `allowed_extensions`), correct absolute executable path and per-browser OS-specific registration. Use a stable app identifier and sign installer/host; remove registration safely on uninstall while preserving encrypted user data unless explicitly deleted. Review how updates preserve host registration and data.

### 9.1 Screens and UI requirements

| Screen | Required behavior |
|---|---|
| Welcome/onboarding | Explain local-only storage, loss risk, create/restore options and extension connection |
| Create vault | Master passphrase + confirmation, strength guidance, no cloud account |
| Unlock | Masked master field, clear errors, optional biometrics later |
| Main vault | Sidebar, search, list, detail view, favorites, add item, lock button |
| Credential editor | Title, username, password, allowed origins, notes, generated password option |
| Security dashboard | Lock state, offline weakness/reuse checks later, no remote password submissions |
| Backup/restore | File picker, encrypted backup status, preview, confirmation and verification |
| Settings | Auto-lock timeout, clipboard handling, site permissions, theme, privacy, paired devices later |
| Extension connection | Install help, host status, browser enrollment/revocation and version mismatch guidance |

Use accessible labels, keyboard navigation, focus management and reduced motion. Password reveal/copy is explicit and time-limited; clear clipboard on timeout only if it still contains the value we placed (best effort, OS clipboard history and other apps may retain copies). Clear UI secrets on lock/navigation; avoid secret values in state devtools, persisted stores, analytics or crash reports. Lock when OS session locks/suspends where platform APIs permit. Avoid loading remote web pages in privileged Tauri webviews; define scoped commands and capability tests. Use tray/background mode only after reviewing its lock and service lifecycle.

## 10. Backup, restore, import, export and recovery

P0 backup is encrypted only. Create a consistent SQLCipher snapshot with documented encrypted backup/export mechanisms or a quiesced database snapshot; do not copy a live WAL database blindly. Include corresponding wrapped-key metadata and format version in a bounded backup container, with authenticated manifest or equivalent verified consistency; no plaintext temporary DB, metadata containing secret records, or unencrypted staging. Write to protected temp file, fsync as supported, verify open with the expected key and integrity checks, atomically finalize. Document where backups go and that manually choosing a cloud-synced folder may upload ciphertext to the user's own cloud provider. Never silently sync.

Restore into a separate protected staging location; reject invalid archive paths, malformed/oversized files, unsupported versions, wrong passphrase and integrity failures before modifying live data. Validate DB and metadata pairing, migrate only after backup, show restore summary, require confirmation, then perform atomic switch with rollback. Keep old encrypted vault until user explicitly deletes it. Test disk-full, interrupted write, stale backup, wrong password, tampered archive and migration recovery. A backup created before master password change can require the old passphrase.

P1 CSV import: user selects a file from trusted native UI; parse locally with robust size/row/field limits, map columns, preview counts and duplicates, validate origins, commit transaction only with consent. CSV export is inherently plaintext: deferred, explicit warning and reauthentication, user-selected destination, no implicit temp files, no logging or claim of safe erasure. Consider spreadsheet formula risks if exporting CSV. Prefer encrypted export. KDBX import/export must use a reviewed library, test with real KeePass-compatible synthetic files, verify supported versions and algorithms; never silently drop entries. Browser and Proton/Bitwarden exports may have different formats; support adapters with fixtures after specification review.

P0 recovery = user-provided encrypted backup + correct master passphrase. No reset-by-email, developer recovery secret or master bypass. If the user loses all devices/backups or forgets the only unlock secret, data is unrecoverable. Optional offline recovery key is a P3 feature with separate threat model and key wrapping review. Explain loss risk during onboarding; encourage tested offline backup.

## 11. Mobile applications (P1)

### 11.1 Shared Rust core and FFI

Build mobile static/dynamic libraries from the shared crypto/vault core. Evaluate UniFFI versus minimal explicit JNI/Swift FFI. Keep ownership, lifetimes, cancellation, concurrency and secret buffers clear; never let Rust panic cross FFI. Use versioned typed APIs, redacted errors, bounded input and deterministic tests across platforms. Verify SQLCipher linkage and licenses on each architecture. Shared file format must be portable; device-bound unlock wrappers are separate from master-password portability. Test encrypted backup transfer from desktop to mobile and vice versa before implementing sync.

### 11.2 Android

Use Kotlin, Jetpack Compose, Android Keystore and BiometricPrompt. Use AutofillService (Android 8/API 26+) for supported browser/app forms; add Credential Manager provider support for Android 14/API 34+ after separate compatibility tests. User explicitly enables provider through OS settings. Implement `onFillRequest` with minimal metadata, verify calling application signing certificates and web origin/domain association using platform guidance, require unlock/selection for sensitive fills, return approved datasets only. Use `onSaveRequest` with consent and matching policy; do not rely only on package name or self-reported domain. Fail closed when origin or app identity cannot be established. Do not use accessibility service as a credential capture workaround. Store in private no-backup directory, protect keys using hardware-backed Keystore when available; confirm backup exclusion and process-death handling. Test emulator plus physical devices and supported browsers; system UI varies.

### 11.3 iOS/iPadOS

Use Swift, SwiftUI, AuthenticationServices and `ASCredentialProviderViewController`. Configure AutoFill Credential Provider entitlement, App Groups and necessary shared Keychain access for containing app and provider extension. User enables provider in Settings. Use system-provided service identifiers, verify exact approved identity, require local unlock/selection and provide only selected credential. Identity-store metadata may be surfaced by OS; minimize data and obtain consent before enabling suggestions. Handle locked state, cancellation, memory limits and extension termination. Use appropriate file protection, device-only Keychain entries for device-bound keys and backup exclusion. Do not promise that mobile inline UI looks identical to desktop; OS controls presentation. Build/test iOS on macOS/Xcode and physical devices; Windows cannot complete native iOS signing/build. Review provisioning and entitlements before distribution.

### 11.4 Mobile acceptance criteria

Create/unlock/edit/lock offline; import a verified desktop backup; system provider fills only approved identity; untrusted app/site cannot obtain an unrelated entry; provider disabled/locked/canceled states work; biometric invalidation falls back to master passphrase; no sensitive OS backup or crash telemetry; app/extension process death does not leave unlocked credentials persisted. Platform-specific limitations documented.

## 12. Local device synchronization (P2; disabled until reviewed)

Goal: allow PC and phone to exchange updates on the same network without a cloud credential database, then work independently offline. Do not require sync for initial launch. First provide encrypted manual backup/restore; automatic local sync is a separate protocol project, not just copying `vault.db`.

### 12.1 Pairing and transport

User explicitly starts pairing in both trusted native apps. Discovery via mDNS or manual address only when sync enabled, advertise non-sensitive service information and stop discovery/listener afterward or per explicit settings. QR contains ephemeral pairing info/public key fingerprint and short-lived session identifier, never master password or DEK. Use a reviewed pairing design (authenticated key agreement/TLS with out-of-band peer verification), verify fingerprint or short authentication string on both devices, reject expired/reused invitations and MITM. Use rustls TLS 1.3 with explicitly enrolled peer keys/certificates, no trust-all verifier, authenticated peer sessions and revocation. Persist trusted device identity in encrypted vault; device-specific private keys protected by OS storage. Confirm OS local-network permission/firewall behavior. No default open internet listener or relay; remote P2P, NAT traversal, STUN/TURN are future scope and would require privacy disclosure.

### 12.2 Data and conflicts

Design a versioned change-log protocol with unique operation ID, vault ID, record ID, device ID, base revision and causal version metadata (review version-vector or equivalent approach). Authenticate changes, enforce vault membership, validate schemas and bound batch size. Transfer logical records through encrypted authenticated transport; for durable queued messages use reviewed authenticated encryption and separate purpose-specific keys. Never persist plaintext sync queue. Each device encrypts its own database with its local key. Initial enrollment includes verified snapshot or logical import, not implicit sharing of master passphrase. A clear documented key distribution and recovery design is required before enabling sync.

Apply changes transactionally; acknowledgments occur only after durable commit. Repeated operation IDs are idempotent; reject replayed/stale/unauthorized messages. Track deletions with tombstones and retention until acknowledged by peers; don't resurrect deleted credentials. Resolve nonconflicting updates automatically where safe; concurrent password changes or delete/edit conflicts require explicit user resolution, never silently last-writer-wins. Test skewed clocks, offline edits, dropped connections, duplicates, partial batches, removed device and rollback attempts. Device revocation stops future sync, but cannot erase previously copied secrets on a lost device; advise changing affected website passwords. Pairing and sync features require external protocol/security review and negative tests before release.

## 13. Additional features and exclusions

- Multiple logical vaults, folders, tags, favorites: within encrypted DB, not an assumed separate security boundary. Independent keys/permissions are a separate design if needed.
- Offline security dashboard: password strength estimation (local library), duplicate/reuse checks without transmitting passwords, stale credentials and user-directed review. No network breach checks by default; any opt-in future check needs privacy design and review.
- Secure notes/identities/payment cards: typed fields, masked reveal, no automatic sensitive form fill until separately reviewed; do not claim PCI compliance. Consider excluding card security codes entirely.
- TOTP: locally stored encrypted seeds, RFC 6238 compatible library, explicit provisioning QR import, no secret logging; warn that storing TOTP and password together reduces separation of factors. Never bypass MFA.
- Passkeys: future dedicated WebAuthn/OS provider work, relying-party validation, key lifecycle and interoperability. Do not emulate or intercept authentication to bypass relying-party requirements.
- Sharing: future reviewed end-to-end encryption and explicit recipients, separate trust model; no public plaintext links. Recovery key and emergency access are separate features, not backdoors.

## 14. Development environment and commands

Initial platform Windows. Install Git, VS Code, compatible Node.js LTS, pnpm, Rust via rustup (stable MSVC target), Visual Studio Build Tools with Desktop development with C++ and Windows SDK, Edge WebView2 runtime, Chrome/Edge, Firefox later. Confirm SQLCipher build prerequisites and crypto provider configuration. Android Studio + supported JDK/NDK later; Xcode/macOS for iOS and macOS signing. Linux Tauri dependencies per distribution. No Docker or hosted database needed for initial setup.

Verify tools before scaffolding (commands are intended for the agent to run, not pre-executed here):

```sh
node --version
pnpm --version
rustc --version
cargo --version
git --version
```

Use WXT and Tauri official scaffolding with compatible pinned versions, select React + TypeScript, avoid global toolchain changes without approval. Set `packageManager` and engine constraints, strict TypeScript, lint/format config, Rust workspace resolver and pinned stable toolchain as appropriate. Prefer package scripts that run locally on Windows and Unix. Add these root-level interfaces (implement them during milestones; commands are illustrative until scripts exist):

```sh
pnpm install --frozen-lockfile
pnpm dev:fixtures
pnpm dev:extension
pnpm dev:desktop
pnpm lint
pnpm typecheck
pnpm test
pnpm test:e2e
pnpm build
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace --locked
```

Document exact first-run setup, WXT output directories, loading unpacked development extension, native host registration/unregistration and test DB locations. Use dedicated browser profiles and temporary test vaults. Never run destructive commands on existing user vaults. Build flags must make development fixture/localhost allowance impossible in release builds. Avoid real credentials in `.env`; core app requires no API keys. `.gitignore`: build outputs, local settings, vault files and sidecars, backups, private keys, signing files, local test profiles and crash dumps. Synthetic fixtures explicitly named and reviewed.

## 15. Testing strategy and quality gates

### 15.1 Test layers

| Layer | Coverage |
|---|---|
| Unit: Vitest | Form classification, origin canonicalization, UI state, message validation, permission rules |
| Unit: Rust | KDF/wrapping vectors, wrong password, nonce usage policy, generator, revisions, validation, lock/session lifecycle |
| Integration | SQLCipher actual linkage and encrypted files, transactions, migrations, backups, host framing/IPC authorization |
| E2E | Playwright persistent Chromium profile with extension and controlled fixtures; native app flow with separate test harness |
| Security | Negative origin/context, malformed messages, unauthorized clients, local file permissions, no persistence/log leaks |
| Robustness | Property tests/fuzz parsers, file formats and protocol; crash, disk full, race and restart tests |
| Mobile | Android instrumentation/emulator/physical tests; iOS XCTest/device provider flows |
| Manual | Browser/OS compatibility, screen readers, keyboard, zoom, installer/update/uninstall and offline workflow |

### 15.2 Required automated acceptance cases

- [ ] First-run creates encrypted vault and correct metadata; ordinary SQLite cannot read it; SQLCipher reports active version. Synthetic sentinel passwords/usernames not present in DB, journal/WAL, backup, settings, logs or test artifacts as plaintext. Such checks are regression evidence, not proof of full security.
- [ ] Correct master unlocks; wrong master, tampered wrapper, swapped metadata, malformed KDF, unknown schema and corrupted DB fail without data modification. Argon2id and AEAD match known vectors; password generator satisfies constraints without insecure RNG.
- [ ] CRUD, list and search operate while unlocked; list never returns passwords. Lock/restart revokes all sessions and rejects reads/writes. Stale revisions fail. Master password change preserves entries and new password works; old password fails on current metadata.
- [ ] Login icon appears once on valid fixtures; no icon on unrelated/hidden inputs, denied origins or disabled extension; dynamic forms rerender cleanly. Manual selection and keyboard navigation work.
- [ ] Fill only after trusted selection, exact approved origin, current tab/frame/document, visible appropriate field. Negative cases: lookalike domains, subdomain/sibling domain, wrong port/scheme, hidden field, cross-origin frame, navigation race, removed form, replayed authorization, forged sender and stale session. No automatic form submit.
- [ ] Save candidate not persisted before explicit approval; cancel/timeout/lock/tab close discard; no arbitrary-field collection; update conflicts are surfaced. Submission is not falsely reported as successful login.
- [ ] Native host missing/unregistered/wrong version/closed connection gives safe actionable UI; unauthorized local IPC caller rejected according to documented threat model. Worker suspension/restart and multiple browser clients do not bypass lock or create separate unlocked vault owners.
- [ ] Encrypted backup restores on clean installation; wrong password/tampered archive/path traversal/oversized archive fails; interrupted backup or restore never destroys live data. Migrations tested and atomic. Browser extension uninstall leaves native vault intact.
- [ ] Network-disabled tests pass for create/unlock/CRUD/search/generator/fill/save/backup/restore; no external calls from app or extension while performing core tasks. Fixture traffic is local only. Browser/OS update traffic is outside app test scope.
- [ ] Performance targets measured with synthetic 10k entries; accessibility checks and manual review completed; all supported platforms and limitations documented.

Maintain `tests/fixtures` for login, signup, password change, SPA route change, React controlled form, hidden field, spoofed origin, iframe, shadow root, duplicate form, detached node and navigation races. Use controlled local domains and test TLS or approved development-only localhost. Do not enable certificate bypass in production. Add property tests and fuzz corpora with synthetic data; limit resources for untrusted archive/IPC parsing.

### 15.3 CI and supply chain

On PR: format, lint, typecheck, unit tests, Rust clippy/test, build extension/desktop, contract checks, dependency advisories (`cargo audit`/`cargo deny` or equivalent, JS audit), secret scanning, license checks. Pin CI actions to reviewed commit SHAs, least-privilege workflow tokens, no untrusted PR access to signing secrets. Matrix Windows first, then macOS/Linux; mobile jobs after relevant milestones. Generate SBOM and provenance for release, retain only nonsecret artifacts. Release requires human approval and signing via protected CI environment; avoid arbitrary auto-updater commands and remote code injection. Treat automated audits as partial checks, not independent security review.

## 16. Distribution, privacy and operational readiness

- Desktop: signed Windows installer and native host registration; signed/notarized macOS installer; Linux package/installation documentation. Test install/upgrade/rollback/uninstall, migration and signature checks. Ship host and extension compatible protocol versions; safe failure for mismatches. Preserve vault by default on extension uninstall and app update.
- Browser: Chrome Web Store, Edge Add-ons, Firefox Add-ons; Brave via supported Chromium store path. Verify current store rules, single purpose, minimum permissions, privacy disclosures, no remotely hosted code and stable IDs. Safari separately requires Apple packaging and review. Do not claim store approval in advance.
- Mobile: Google Play and Apple App Store with current provider, privacy, signing and entitlement requirements; review release policies at time of submission. Native iOS development needs macOS.
- No account or online authentication server. Optional update checks only with clear privacy disclosure; no telemetry/crash uploads by default. If licensing or monetization introduced, keep credential vault independent of subscription or network availability. No ads or third-party trackers. Product website and support may be hosted but never accept vault contents or master passwords.
- Privacy policy: exact data stored, local paths, permission purpose, user-initiated backup/export, optional local network traffic, OS-level backup limitations, no credential collection, deletion limitations and recovery model. Explain origin restrictions and that filled credentials become visible to destination sites. Review applicable privacy and consumer obligations before commercial release; this document is not legal certification.
- `SECURITY.md`: supported versions, private vulnerability reporting channel, response process, disclosure policy, supported update path. Support instructions must not ask for real vault files, passwords or unredacted logs. Maintain incident response plan for compromised signing keys/dependencies and severe vulnerabilities.
- Independent security review must cover crypto format, native IPC, browser injection/authorization, backup/restore, OS key storage and later mobile/sync. Fix and retest findings. No claim of being audited until actual audit complete. No real-user launch before release gates pass.

## 17. Phased implementation roadmap and agent backlog

Time ranges are illustrative solo-developer planning estimates, not deadlines. Security work and mobile platform integration may take substantially longer. Each milestone requires a clean build, tests, documentation and progress update before proceeding. Security gates may block real-data use even when functionality is complete.

### M0 — Foundation and feasibility (start here; week 1)

- [ ] M0.1 Inspect repository and tools; record platform/tool versions and blockers. Initialize pnpm and Cargo workspaces, Git ignore, README and docs.
- [ ] M0.2 Draft initial threat model/data-flow, ADR for SQLCipher + single vault service + trusted authorization surface; define dependency/license policy.
- [ ] M0.3 Scaffold WXT React TS extension and Tauri app separately; configure lint/typecheck/tests. Create controlled fixture pages and CI skeleton.
- [ ] M0.4 Spike Rust SQLCipher build on Windows: create/read an encrypted synthetic database, verify cipher version and reject wrong key. Document chosen build/link method and platform blockers.
- [ ] M0.5 Spike browser native messaging with harmless `ping/status` only; verify registered caller and host lifecycle. Draft protected service IPC/enrollment design for human review before any secret payloads.
- [ ] M0.6 Add shared protocol types/errors, test fixtures and progress report.

**Exit:** runnable scaffolds, reproducible fixture and test commands, verified SQLCipher feasibility (or clearly documented blocker), harmless native host round trip, threat model and ADRs. No actual password capture, storage or autofill in this phase.

### M1 — Synthetic browser experience (weeks 2–4)

- [ ] M1.1 Implement permission/onboarding UI and explicit site enablement; test denylist and disabled state.
- [ ] M1.2 Implement detector/classifier/observer, inline icon and trusted selector using synthetic provider only.
- [ ] M1.3 Implement origin/context checks and explicit fill on fixture pages, no auto submit; add negative E2E cases.
- [ ] M1.4 Build extension popup/options, generator UI, lock/host status states and save-confirmation UI using synthetic entries only.
- [ ] M1.5 Test SPA, dynamic fields, accessibility and performance; document unsupported cases.

**Exit:** reproducible Proton Pass-inspired UX on controlled fixtures; no real-credential support, no broad permissions by default, all negative tests pass. Synthetic backend is development-only and cannot ship as fallback.

### M2 — Encrypted Rust vault (weeks 5–8)

- [ ] M2.1 Implement crypto-core (random keys, Argon2id, authenticated wrap, test vectors, bounded parameters).
- [ ] M2.2 Implement SQLCipher repository, schema, migrations and domain CRUD/search with actual encryption checks.
- [ ] M2.3 Implement unlock/lock/timeout, master password change, revisions and secure generator.
- [ ] M2.4 Implement encrypted backup/restore with failure injection and cross-install round-trip.
- [ ] M2.5 Test corruption, tampering, wrong password, race conditions, disk full, data leakage and recovery.

**Exit:** independent native vault passes security/unit/integration tests with synthetic credentials; no browser access to secrets yet. Crypto design reviewed before integration.

### M3 — Desktop and browser integration (weeks 9–12)

- [ ] M3.1 Implement Tauri trusted onboarding, unlock, vault dashboard/editor, search, generator, backup/restore and settings.
- [ ] M3.2 Implement single vault service, protected IPC, native adapter, scoped enrollment and sessions; review and test unauthorized/replay scenarios.
- [ ] M3.3 Connect WXT background to native host, implement scoped candidate/fill approval, fail-closed lifecycle and context validation.
- [ ] M3.4 Implement consent-based manual save then supported submission save offer, revision-aware updates and prompt cancellation tests.
- [ ] M3.5 Add Windows dev installer/registration, offline integration tests, lock events, host errors and end-to-end fixture workflows.
- [ ] M3.6 Test Chrome and Edge; document production store permissions and host manifests. Review M3 threat model and open issues.

**Exit:** first complete desktop MVP, Windows + Chrome/Edge, encrypted offline create/unlock/CRUD/save/fill/backup/restore with synthetic data, all P0 acceptance tests. Independent security review still required before real user credentials. Desktop and extension are separate installable components.

### M4 — Desktop hardening and compatibility (weeks 13–16 or later)

- [ ] Add macOS/Linux native service, installers, host registration; verify Brave and Firefox build targets.
- [ ] Add optional device-bound biometric unlock after threat review; test enrollment invalidation.
- [ ] Add KDBX/CSV interoperability, folders/tags, multi-step forms and selected frame support with dedicated review.
- [ ] Implement offline password health checks; test signed updates and migration rollback.
- [ ] Expand compatibility/accessibility tests and privacy documentation.

**Exit:** supported desktop OS/browser matrix validated; no silent insecure fallback. P1 desktop features tested; review release readiness separately.

### M5 — Mobile apps (weeks 17–24 or later)

- [ ] Build shared Rust mobile bindings/SQLCipher integration and encrypted portable backup interoperability.
- [ ] Implement Android native app, AutofillService, identity validation, Keystore and physical-device tests.
- [ ] Implement iOS native app, credential provider extension, entitlements, file protection and physical-device tests on macOS.
- [ ] Verify OS backup exclusions, lock lifecycle, app identity and offline behavior.

**Exit:** Android/iOS can independently create/import/unlock/manage and fill supported credentials offline; mobile platform limitations documented. No automatic device sync yet.

### M6 — Device sync and advanced features (separate release)

- [ ] Write pairing/sync protocol spec and threat model; obtain review before implementation.
- [ ] Implement explicit pairing, peer verification, encrypted transport, bounded change log and transactional replication.
- [ ] Implement conflict UI, deletion/tombstones, replay defense, revocation and offline recovery tests.
- [ ] Add advanced feature modules only after individual risk reviews: notes, identities, TOTP, optional card management. Passkeys/sharing/recovery keys remain P3.

**Exit:** authenticated sync with tested failure/conflict scenarios, independent protocol review and security regression tests; no cloud required.

### M7 — Release readiness (applies before each public release, not only at end)

- [ ] Independent security review and remediation/retest; unresolved critical/high-risk findings block release.
- [ ] Verify signed binaries, store packages, update mechanism, reproducibility/provenance, licenses/SBOM and dependency advisories.
- [ ] Complete privacy policy, user guide, compatibility list, recovery instructions, security reporting and incident response.
- [ ] Run full target-platform test matrix, offline behavior and performance/accessibility checks; record exact results.
- [ ] Human release approval and controlled rollout; no public release automatically from agent changes.

**Exit:** documented release candidate with evidence, known limitations and human approval. Feature development may continue independently while review pending; real credentials/public use remain gated.

## 18. Definition of done and coding conventions

A task is done only when implementation is present, tests exercise success/failure paths, applicable commands actually ran, docs/decision log updated and no secrets or insecure defaults introduced. Use explicit types, small pure functions, dependency injection for test doubles, parameterized DB operations and narrow interfaces. Never use mock crypto in production. Avoid broad catch-and-ignore or fallback to insecure modes. Handle errors with user-actionable text and redacted technical codes. Security-sensitive changes require review and tests; document residual risks rather than promising absolute security.

For every agent work session output:

```text
Milestone / task IDs:
Changes made (files and rationale):
Commands run and actual results:
Security considerations and negative tests:
Known limitations / blockers:
Next task:
```

Keep `docs/PROGRESS.md` as durable source of truth, not this plan's proposed checkbox states. Do not treat a completed mock UI as complete password manager. If existing code differs, produce an ADR explaining migration or compatibility rather than discarding work. If environment lacks a platform toolchain, do not fake successful builds; continue platform-independent tasks and record exact limitation.

## 19. Official references for the agent

Use current official docs at implementation time; exact dependency versions and platform policies must be verified, not inferred from this plan.

- WXT: https://wxt.dev/ and https://wxt.dev/guide/essentials/content-scripts
- Chrome extensions: https://developer.chrome.com/docs/extensions/
- Chrome native messaging: https://developer.chrome.com/docs/extensions/develop/concepts/native-messaging
- Chrome message security: https://developer.chrome.com/docs/extensions/develop/concepts/messaging
- Chrome permissions: https://developer.chrome.com/docs/extensions/develop/concepts/declare-permissions
- Chrome service worker lifecycle: https://developer.chrome.com/docs/extensions/develop/concepts/service-workers/lifecycle
- Chromium extension security FAQ (native messaging trust limitations): https://chromium.googlesource.com/chromium/src/+/refs/heads/main/extensions/docs/security_faq.md
- Firefox native messaging: https://developer.mozilla.org/en-US/docs/Mozilla/Add-ons/WebExtensions/Native_messaging
- Tauri security: https://v2.tauri.app/security/ and https://v2.tauri.app/security/capabilities/
- Rust: https://doc.rust-lang.org/book/ and https://rustup.rs/
- SQLCipher API: https://www.zetetic.net/sqlcipher/sqlcipher-api/
- SQLCipher design: https://www.zetetic.net/sqlcipher/design/
- SQLCipher raw key guidance: https://www.zetetic.net/blog/2019/06/07/technical-guidance-using-random-values-as-sqlcipher-keys/
- KeePass KDBX format: https://keepass.info/help/kb/kdbx.html
- OWASP password storage (KDF guidance; not a substitute for reversible vault encryption): https://cheatsheetseries.owasp.org/cheatsheets/Password_Storage_Cheat_Sheet.html
- OWASP cryptographic storage: https://cheatsheetseries.owasp.org/cheatsheets/Cryptographic_Storage_Cheat_Sheet.html
- OWASP mobile security: https://cheatsheetseries.owasp.org/cheatsheets/Mobile_Application_Security_Cheat_Sheet.html
- Android AutofillService: https://developer.android.com/identity/autofill/autofill-services and https://developer.android.com/reference/android/service/autofill/AutofillService
- Android Credential Manager provider: https://developer.android.com/identity/sign-in/credential-provider
- Apple Password AutoFill: https://developer.apple.com/documentation/security/password-autofill
- Apple provider controller: https://developer.apple.com/documentation/AuthenticationServices/ASCredentialProviderViewController
- Playwright: https://playwright.dev/
- pnpm: https://pnpm.io/workspaces
- RFC 9106 (Argon2): https://www.rfc-editor.org/rfc/rfc9106
- RFC 6238 (TOTP): https://www.rfc-editor.org/rfc/rfc6238

## 20. Final implementation directive

Build the simplest secure vertical slice first: Windows + WXT Chrome/Edge + Tauri + Rust + SQLCipher, with a local native host and trusted confirmation. Keep all sensitive data local and encrypted. Use synthetic credentials until reviewed. Do not implement mobile, sync, payment cards, passkeys or sharing before the P0 vault and browser integration are sound. Prefer a safe unsupported state over unsafe convenience. Start now with M0.1 and record progress in `docs/PROGRESS.md`.

---

## 21. Codex plugin and skill integration (v1.1)

This overlay is based on the supplied Codex CLI inventory: Superpowers 7.0.1, Andrej Karpathy Skills 1.0.0, Engineering Suite Ponytail 2.0.0, Impeccable 4.3.1, Graphify (reported 23 MCP tools; needs_repository), and Reverse Engineering Anything (reported 10 skills; names not provided). These are reported versions/capabilities, not verified on the developer's PC. Discover actual session tools, names, namespace, SKILL.md contents, permissions and prerequisites before using them. Plugins are development aids, not runtime dependencies or a replacement for security review. Do not change the approved product architecture just to use a plugin.

### 21.1 Ownership and explicit versus automatic selection

| Plugin | Role | Automatic when applicable | Explicit triggers / skip conditions |
|---|---|---|---|
| Superpowers | Primary structured workflow | Skill discovery, scoped implementation, debugging, reviews and completion checks | Explicitly request TDD, systematic debugging or verification for significant changes; planning only when unresolved. |
| Karpathy | Persistent coding discipline | Assumptions, simplicity, surgical changes and verifiable goals for code changes | `$karpathy-guidelines` at kickoff or if important changes need reinforcement. No duplicate plan. |
| Ponytail | Simplicity specialist | May route genuine complexity/dependency tasks | `$entry-ponytail` for review, audit or simplification; ask by intent. Do not simplify security controls or run broad cleanup. |
| Impeccable | UI/UX specialist | Frontend tasks when skill description matches | Explicit `shape`, `harden`, `audit`, `polish` at relevant UI gates. Skip crypto, SQLCipher, IPC and CI-only tasks. |
| Graphify | Repository intelligence | Never assume enabled or safe; approved, configured index only | Request change-impact analysis after repo exists and owner approves scope. Local inspection fallback. |
| REA | Existing-system analysis | No default activation | Only authorized public/open-source/reference analysis with verified skill names; skip greenfield implementation. |

A skill can be explicitly mentioned in a Codex prompt as `$skill-name` if exposed by the installed client. Type `$` to discover names or use the client's skills listing if available. If a plugin has namespaced names, use those exact names. Plain-language task requests may trigger relevant skills without explicit syntax. Do not paste all skill instructions into AGENTS.md or chain all skills into every prompt. Verify availability in the current session and obey the actual skill workflow including approval gates.

### 21.2 Superpowers skill selection

| Reported skill | Project use and trigger |
|---|---|
| `$using-superpowers` | First session or uncertain workflow routing; discovery only. |
| `$brainstorming` | New unresolved product or security design decision (e.g. M6 sync); skip when baseline is sufficient, do not reopen approved decisions. |
| `$writing-plans` | Multi-step unresolved implementation slice with dependencies; reference original milestone IDs, not a new master plan. |
| `$using-git-worktrees` | Optional isolation for concurrent independent work; only after clean ownership boundaries and approval, never required for M0. |
| `$executing-plans` | Sequential implementation with checkpoints. |
| `$subagent-driven-development` | Optional scoped independent work plus review if subagents actually available and authorized; alternative to sequential execution. |
| `$dispatching-parallel-agents` | Optional independent investigations or tasks; not simultaneous edits to shared crypto/schema/IPC contracts. |
| `$test-driven-development` | Behavioral slices, fixtures and regression fixes; write failing test before fix when feasible. |
| `$systematic-debugging` | Reproduce, isolate, diagnose and verify failures; do not repeatedly guess at fixes. |
| `$requesting-code-review` | Meaningful changes, security boundaries, milestone exit. One combined review pass with other specialists. |
| `$receiving-code-review` | Evaluate actual feedback, resolve valid findings, document dissent with evidence. |
| `$verification-before-completion` | Fresh evidence before any done claim; milestone completion gate. |
| `$finishing-a-development-branch` | Optional when a branch is actually ready; no automatic merge/push/release without authorization. |
| `$diagnosing-superpowers` | Only when the workflow itself malfunctions. |
| `$writing-skills` | Not needed initially; only if repeated project-specific workflow warrants a new custom skill. |

### 21.3 Ponytail, Karpathy and Impeccable coordination

Karpathy is the baseline discipline for every code change. Ponytail is a targeted specialist, not a competing planner: invoke its reported public `$entry-ponytail` router and request its internal workflow by intent. Use `ponytail` for simplicity during substantive implementation, `ponytail-review` for changed-code complexity review, `code-simplification` for a working tested module, `ponytail-audit` for report-only broad review near release, and `ponytail-debt` to document actual deferred complexity. `ponytail-help` is troubleshooting/learning only, `ponytail-gain` is benchmark information and unnecessary for the product. Default Full mode per inventory is enough; Lite only where appropriate, Ultra not needed by default. Do not assume internal workflows are directly invokable. The router must not remove validation, authenticated sessions, encryption, atomicity, consent, negative tests or release gates. If its recommendation conflicts, preserve the security contract and record the reason.

Impeccable uses `PRODUCT.md`, `DESIGN.md` and scoped surface briefs (only create additional briefs for complex surfaces). Use reported `$impeccable shape` before M1/M3/M5 UI design; `init` only if required to establish or reconcile existing design context (do not overwrite supplied docs); `document` after meaningful design decisions; `extract` only after proven reusable patterns. Use `harden`, `clarify`, `onboard`, `adapt`, `audit`, `optimize`, `critique` and `polish` when their concrete tasks are relevant. `typeset`, `layout`, `colorize`, `quieter`, `distill` and `animate` are optional targeted refinements; prefer restrained motion and preserve accessibility. `bolder`, `delight`, `overdrive` and `live` are not default workflows for a trust-centric password manager, though specific safe needs may justify them. `hooks` and `doctor` are configuration/troubleshooting only. Never enable unreviewed hooks or treat visual audits as security verification. Preserve trusted authorization UI even if a website-inline design looks more seamless.

### 21.4 Graphify and REA configuration and safeguards

Graphify reportedly needs a repository. Initialize local Git and scaffold first. Do not require a GitHub remote, push or indexing to complete M0. When source exists, assess actual provider setup, tool schemas, authorization, privacy policy, indexing location, retention and exclusion support. Obtain explicit permission before remote repository registration/indexing or transmission of source. Restrict approved analysis to code and synthetic fixtures; exclude vault files, database sidecars, wrapped-key metadata, backups, real credentials, browsing records, logs, profiles, signing material, private keys, local settings and secrets. If exclusion or authorization cannot be established, do not use the service. Use local `rg`, editor symbol navigation, `git diff`, Cargo/pnpm dependency tools and test search instead. Never treat stale graph findings as authoritative; confirm against working tree. When configured and safe, use for dependency paths, static call chains, impact and linked tests before complex modifications. It is not a vulnerability scanner or a security proof.

REA skill names were not supplied. Discover its actual installed catalog only when an authorized existing-system analysis task arises. Prefer official documentation and authorized open-source examples, e.g. supported extension API patterns or KDBX interoperability references. Respect licenses, avoid proprietary code/assets, do not analyze live secrets, intercept credentials, bypass access controls or upload private binaries without permission. A design inspired by Proton Pass does not require reverse-engineering Proton Pass. No REA dependency for MVP, no assumed MCP server.

### 21.5 Common workflow, overlap and parallelism

1. Read project instructions, current progress and affected contracts; inspect working tree. Identify next task, scope, acceptance criteria, risks and installed skill availability.
2. Superpowers owns workflow. If design unresolved, use a focused brainstorming/plan slice and get required human approval. Otherwise execute existing task directly. Karpathy governs minimal changes and tests.
3. Pick at most one specialist for a particular need (Ponytail complexity, Impeccable UI, approved Graphify impact, REA reference investigation); use more only for genuinely distinct needs. Do not restart planning for every specialist. Security constraints win on conflict.
4. Use TDD for behavior, small diffs and verified commands. If checks fail, reproduce with systematic debugging. Review meaningful changes in one combined pass, apply justified feedback, rerun relevant tests after modifications.
5. Verify fresh results; report blockers honestly; update progress and ADR/threat model as needed. No automatic release or progression past blocked prerequisites.

Parallel work is optional, not a requirement. M0 fixture setup and harmless SQLCipher feasibility can be investigated independently after workspace scaffolding; coordinate package manifests centrally. M1 synthetic UX and M2 vault work can run concurrently only after M0 feasibility and reviewed shared message contracts, with separate ownership and no real credential plumbing. M3 UI shell and reviewed native IPC implementation can be prepared independently against fixed contracts, but integration is sequential after M1/M2 gates. M4 OS-specific adapters and M5 Android/iOS may be parallel after shared core/FFI contracts are stable and platform tooling exists. M6 protocol review precedes any parallel transport/conflict UI work. Avoid parallel edits to shared migrations, protocol, cryptography or security policy. Use worktrees/subagents only if available, approved and justified; integrate through contract tests and one final reviewer. Keep agent inputs synthetic and scoped. The sequential default is simplest for a solo developer.

## 22. Phase-wise plugin execution overlay

The task IDs, functional requirements, acceptance criteria, original exit conditions and proposed commands in sections 14–18 remain binding. This table/phase guidance adds routing, dependency and verification detail without changing the backlog. Invocation examples are prompts to Codex, not shell commands. Do not run an example if its skill is not exposed. All commands are proposed until implemented; record actual tool output and platform limitations. Human security-review gates are not satisfied by any skill or automated review.

### M0 — Foundation and feasibility

- Objective / prerequisite: new or existing project root; inspect Git/toolchain. Establish reproducible skeleton, threat model, controlled fixtures and prove SQLCipher/native messaging feasibility. M0.1 first; M0.2 precedes secret-bearing design; M0.3 scaffolding precedes M0.4/M0.5; M0.6 finalizes shared types. No real credentials.
- Lead: Superpowers (using-superpowers, executing-plans, TDD for spikes, verification); supporting Karpathy and optional Ponytail dependency evaluation. Impeccable/REA not needed; Graphify remains optional after repo exists.
- Example: `$using-superpowers Execute M0.1 from IMPLEMENTATION.md only; inspect tools and repo, record actual results and minimal scaffolding.` For dependency choice: `$entry-ponytail Review the SQLCipher build dependency choice without weakening encryption.`
- Deliverables: pnpm/Cargo workspace, docs/PROGRESS.md, threat model and ADRs, WXT/Tauri scaffolds, fixture server, harmless host ping, encrypted synthetic database feasibility proof, CI skeleton and shared contract types. Follow M0.1–M0.6.
- Verification: `git status --short`, `node --version`, `pnpm --version`, `rustc --version`, `cargo --version`, `codex --version`; after scripts exist, root lint/typecheck/test and Cargo checks; actual cipher version, wrong-key rejection, ordinary SQLite failure, harmless native ping. Confirm no real-data paths, no cloud runtime dependencies. No remote registration without approval.
- Completion: original M0 exit; record missing SQLCipher/host/toolchain as blocker for dependent tasks, not success. M1 synthetic fixture work may continue if independent.

### M1 — Synthetic browser experience

- Prerequisite: M0 fixture and extension scaffolding, approved boundaries. M1.1 permission UI before detector integration; M1.2 classifier/inline UI before M1.3 fill; M1.4 popup/generator/save states before M1.5 regression review. Only synthetic provider.
- Lead: Superpowers TDD/executing-plans; supporting Karpathy, Impeccable shape/harden/audit, optional Ponytail review. Graphify only approved and useful for existing modules.
- Examples: `$impeccable shape Plan the inline icon and trusted selector using PRODUCT.md and DESIGN.md; no secrets in page UI.` `$test-driven-development Implement M1.2 on controlled synthetic fixtures, including hidden and dynamic form cases.`
- Deliverables: site permission controls, detector/observer/classifier, inline icon, trusted selector, synthetic fill, popup/settings/generator/lock status/save confirmation, fixture coverage and accessibility notes.
- Verification: `pnpm lint`, `pnpm typecheck`, `pnpm test`, `pnpm test:e2e`, `pnpm build` when defined; manual Chrome/Edge dev-profile UI checks, denied sites, hidden fields, stale navigation, dynamic forms, keyboard and screen reader. Measure p95 detection, document unsupported cases. Verify no broad capture, automatic submit or real-data provider.
- Completion: original M1 exit and negative cases pass; no development fixture fallback can ship.

### M2 — Encrypted Rust vault

- Prerequisite: M0.4 proven SQLCipher build, reviewed storage/key design and threat model. M2.1 crypto wrapping before M2.2 DB and M2.3 lifecycle; M2.4 backup depends on working vault; M2.5 resilience tests. M1 UI can be independent but never connected yet.
- Lead: Superpowers TDD, debugging, review, verification; supporting Karpathy, targeted Ponytail review after correctness. No Impeccable. Graphify optional for approved call paths; REA only for authorized documented library analysis if needed.
- Examples: `$test-driven-development Implement M2.1 with established crypto libraries, known vectors and bounded parameters; no custom crypto.` `$requesting-code-review Review M2 vault key lifecycle and failure cases against section 5; flag human-review requirements.`
- Deliverables: crypto and vault crates, actual SQLCipher linkage, migrations, CRUD/search, lock state, master-password change, backup/restore and resilience tests. All inputs synthetic.
- Verification: `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace --locked`; cipher version, wrong password/key, corrupt/tampered metadata, malformed KDF, migration, atomic restore and leak regression checks; no plaintext fallback. Record test evidence, review crypto design before connecting browser.
- Completion: original M2 exit; no browser secret access. Human security design review remains mandatory before integration.

### M3 — Desktop/browser integration

- Prerequisite: M1 synthetic experience, M2 working vault, reviewed IPC/authentication design; M3.1 trusted desktop UI and M3.2 service/adapter can use approved fixed contracts; M3.3 connects scoped requests; M3.4 consent save; M3.5 installation/E2E; M3.6 browser checks/review.
- Lead: Superpowers executing-plans, TDD and code review; supporting Karpathy, Impeccable onboard/harden/audit, targeted Ponytail and approved Graphify impact for service and extension boundaries.
- Examples: `$impeccable harden Review locked, missing-host and failed-backup UI states; preserve trusted authorization.` `$test-driven-development Implement the approved M3.3 scoped request flow and negative origin/context tests on fixtures.`
- Deliverables: Tauri vault UI, single Rust vault service, reviewed authenticated IPC, native messaging host, scoped consent and lifecycle integration, dev installer and Chrome/Edge setup docs. No cloud backend.
- Verification: all root pnpm and Cargo checks in section 14; actual host registration/ping and authorized/unauthorized integration harness, replay/navigation/lock/restart tests, manual installer/uninstaller, offline E2E and full P0 matrix in section 15.2. Independent security review still required before real credentials.
- Completion: original M3 exit, working synthetic-only Windows desktop MVP. Document residual risks and open findings, no silent failure or unsafe fallback.

### M4 — Desktop hardening/compatibility

- Prerequisite: M3 P0 acceptance; review new platform/biometric/import/origin policies before affected implementation. Platform adapters depend on stable core and packaging; compatibility tests precede claiming support.
- Lead: Superpowers scoped planning/TDD/debugging/review; supporting Karpathy, Ponytail review, Impeccable audit/adapt for UI changes, optional approved Graphify. REA only for authorized interoperability analysis.
- Example: `$systematic-debugging Investigate Firefox native host registration failure with a reproducible synthetic case before changing code.` `$entry-ponytail Review the new OS adapter for unnecessary dependencies without weakening OS security.`
- Deliverables: macOS/Linux native service/installers, Brave/Firefox targets, reviewed biometric unlock, tested KDBX/CSV imports/exports, multi-step/frame support under dedicated review, offline health checks, migration/update/rollback documentation.
- Verification: platform-specific builds and host setup, root checks, actual device/OS biometric invalidation, import round-trip and malformed files, negative origin/frame tests, accessibility and migration rollback. No unsupported platform marked complete; record exact environment and known limitations.
- Completion: original M4 exit and platform matrix verified; release gates separate for each supported platform.

### M5 — Native mobile applications

- Prerequisite: stable reviewed Rust vault/core and portable backup format; Android SDK and physical-device access as appropriate; Xcode/macOS required for iOS. Shared FFI design before native provider implementation. Android/iOS can be independent after contract approval.
- Lead: Superpowers scoped planning, TDD and verification; supporting Karpathy, Impeccable shape/adapt/audit for UX, optional approved Graphify for shared bindings, Ponytail dependency/FFI review.
- Example: `$impeccable adapt Plan Android provider and iOS credential-provider onboarding, including locked and no-match states, using native OS conventions.` `$test-driven-development Implement the reviewed shared FFI contract with synthetic data and error/lifecycle tests.`
- Deliverables: Android Kotlin/Compose app, AutofillService/provider support as appropriate, iOS SwiftUI/provider extension, reviewed shared Rust bindings, encrypted backup portability, secure storage and platform backup exclusions.
- Verification: Rust contract tests, Android Gradle unit/instrumentation/build commands via actual wrapper (e.g. `./gradlew test` and `connectedAndroidTest` when configured; `gradlew.bat` on Windows), actual iOS project/scheme XCTest via Xcode/xcodebuild on macOS, physical provider lifecycle/identity tests, offline behavior, app backup exclusion and negative tests. Do not invent scheme names or claim iOS built on Windows.
- Completion: original M5 exit; offline standalone mobile flows verified. No automatic sync yet.

### M6 — Device sync and advanced features

- Prerequisite: stable desktop/mobile local vaults and reviewed sync design. Pairing/security specification and human approval before transport/protocol code. Replication transactions precede conflicts/deletion/revocation UI. Separate risk reviews for advanced modules.
- Lead: Superpowers brainstorming/writing-plans only for genuinely unresolved protocol design, then TDD/review/verification; supporting Karpathy, targeted Ponytail, Impeccable for pairing/conflict UI, optional approved Graphify. REA not required.
- Example: `$brainstorming Scope M6 pairing and threat model only; compare established authenticated transport options; do not implement before human protocol approval.` `$test-driven-development Verify replay, tamper, revoked device and concurrent-edit behavior on synthetic vaults.`
- Deliverables: protocol ADR, reviewed pairing/peer verification and authenticated transport, bounded replication, conflicts/tombstones, revocation/recovery, selected approved advanced features only. No hosted credential sync or unapproved protocol shortcuts.
- Verification: Cargo and platform integration checks; controlled multi-device LAN tests including MITM rejection, wrong peer, replay, rollback, disconnection, conflict/deletion, revoke/re-pair and crash consistency. Verify secret-free logs and no external network dependency. Independent protocol review before real-data support.
- Completion: original M6 exit; optional advanced features separately gated; P3 remains future unless approved.

### M7 — Release readiness (before every public release)

- Prerequisite: intended platform/feature milestone complete; all design reviews done; actual independent security assessment scheduled/completed by human-approved process, not substituted by agent review. No publication until human authorization.
- Lead: Superpowers requesting/receiving-code-review and verification-before-completion; supporting Karpathy, Ponytail report-only audit/targeted fixes, Impeccable audit/polish, optional approved Graphify for impact and test gaps.
- Examples: `$entry-ponytail Perform a report-only complexity audit of the release scope; preserve security controls and do not edit unrelated code.` `$verification-before-completion Run fresh release-scope checks and report all blockers, including the independent audit status; do not publish.`
- Deliverables: signed candidate packages, evidence matrix, SBOM/licenses/provenance, privacy/security reporting and recovery docs, remediation/retest records, documented limitations and human release decision.
- Verification: section 15 CI, full platform test matrix, secret scans and advisory/license checks, actual installer/signature/update verification, offline and accessibility/performance evidence, audit findings and retests. Verify artifacts match intended source and no development bypass/mock provider ships.
- Completion: original M7 exit. Unresolved critical/high findings, missing independent review, broken release tests or missing human approval block public release and real credential use. Optional finishing-a-development-branch may prepare a handoff, not push or publish automatically.

## 23. Project context files and documentation ownership

| File | Timing | Single responsibility |
|---|---|---|
| AGENTS.md | Now | Concise persistent agent policy, routing and safety; link to detailed plan. |
| IMPLEMENTATION.md | Now | Authoritative product requirements, architecture, task IDs, test/release gates and plugin overlay. |
| PRODUCT.md | Now | Impeccable audience, product intent and user jobs; no duplicate requirement table. |
| DESIGN.md | Now | Initial UX standards and trust constraints; update actual tokens/design decisions as they emerge. |
| README.md | Now, evolve in M0 | Human setup/use instructions and document index, commands verified when available. |
| START_CODEX.md | Now | First session instructions and copyable initial prompt; optional after onboarding. |
| docs/PROGRESS.md | M0.1 | Actual completed/blocked tasks, verification commands/results and next task. |
| docs/DECISIONS.md | M0.2 onward | ADRs for reviewed changes, alternatives and consequences. |
| docs/THREAT_MODEL.md | M0.2 onward | Living threats, trust boundaries, residual risks and review evidence. |
| Focused architecture/test documentation | M0 onward, as needed | Actual interfaces, native installation, test fixtures and runbooks; reference sections 4–15 rather than copying them. |
| SECURITY.md | Before distribution | Responsible disclosure and supported versions/reporting; no fake contact address. |

Do not create a custom skill, agent registry, project plugin or MCP config solely because the global plugins are installed. Do not duplicate AGENTS.md in every folder. Add scoped AGENTS.md only if a subtree genuinely needs distinct commands/conventions without contradicting root security policy. A large implementation document is explicitly read on demand instead of embedding it all in automatic instructions. Use actual CLI skill discovery and configuration documentation: https://developers.openai.com/plugins/concepts/skills and https://developers.openai.com/cookbook/examples/gpt-5/codex_prompting_guide. No need to copy installed plugin caches into the repository.

## 24. Initial execution and final validation protocol

Open the project root in VS Code and start Codex CLI there. Follow START_CODEX.md. Begin M0.1 only. After each task, report the selected skills and why they were relevant, actual files changed, commands and results, security checks and negative tests, decisions, blockers and next task. Report unavailable skills and fallbacks only if relevant. No claims of success without fresh evidence. A task is verified only when applicable checks pass; a release is ready only when all original security and human gates pass. Maintain phase statuses as not started/in progress/verified/blocked/awaiting review in docs/PROGRESS.md; do not fabricate progress for scaffolds or optional plugins.

Final validation must map all in-scope FR IDs and NFR targets to evidence, platform compatibility and known exceptions, negative security tests, offline operation, encrypted backup restore, supply-chain checks, independent audit/remediation and human approval. Use one combined review pass, not six repeated reviews. No real credentials in review artifacts or external indexing. The entire plugin system is optional at runtime; end users need only the appropriate product applications. No product code is implemented by this documentation update.
