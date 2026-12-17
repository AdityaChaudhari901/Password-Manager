# Development progress

## M0.1 — Workspace foundation, 2026-12-08

**Status** — Manifests and documentation implemented. Node and Git checks verified. Native workspace verification is blocked on pnpm and Cargo. M0 remains in progress.

The initial `git status --short --branch` reported `main...origin/main`, a modified README, and untracked AGENTS.md, DESIGN.md, IMPLEMENTATION.md, PRODUCT.md and START_CODEX.md. README.md was the only tracked file. The planning files were preserved and the existing README was updated in place.

### Scope and acceptance

- Establish a private, dependency-free pnpm root for the Section 7 app and package paths. Pin pnpm to 11.28.13 and target the locally available Node major. Compatibility with the future app toolchains still needs testing.
- Establish a virtual Cargo workspace with resolver 3 and an explicit empty member list. Add the first member and pin the Rust toolchain when a real target can be checked. Generate lockfiles with their respective tools.
- Check that Git ignores representative local outputs and sensitive artifacts while allowing manifests, lockfiles and fixture source. Use path names only.
- Document the usable commands, missing tools and next task. There is no application behavior, build target or test suite in this slice.

### Tool inventory

| Probe | Result |
| --- | --- |
| `[Environment]::OSVersion.VersionString`, `[Environment]::Is64BitOperatingSystem` | Microsoft Windows NT 10.0.26300.0, 64-bit |
| `$PSVersionTable.PSVersion.ToString()` | 5.1.26100.9818 |
| `git --version` | git version 2.56.1.windows.2 |
| `node --version`, `npm.cmd --version` | v26.14.0, 11.21.3 |
| `codex.cmd --version` | codex-cli 0.174.0 |
| PowerShell `Get-Command` | pnpm, Corepack, rustup, rustc and cargo unavailable on PATH. cl, msbuild, cmake and sqlcipher also unavailable on PATH. Windows native build prerequisites remain unverified. |
| `npm.cmd cache ls pnpm` | Exit 1, EPERM reading the npm cache index. Cache contents unknown. |

### Verification

| Check | Observed result |
| --- | --- |
| `node -p "require('./package.json').packageManager"` | Exit 0, `pnpm@11.28.13` |
| Node strict assertions on the loaded manifest | Exit 0. Private root, exact pnpm pin, Node 26.x engine, absent dependency and devDependency lists. |
| `Get-Content pnpm-workspace.yaml,Cargo.toml` | Exit 0. Reviewed the two package globs, empty Cargo member list and resolver value. Native parser checks pending. |
| `git check-ignore -v -- <path>`, once per ignored path below | All 13 returned exit 0 and identified a repository ignore rule. |
| `git check-ignore -q -- <path>`, once per trackable path below | All six returned exit 1 (eligible for tracking). |
| `git diff --check` | Exit 0 for the tracked README diff. Git issued an LF-to-CRLF working-copy notice. |

Ignored probes: `node_modules/a`, `target/debug/a`, `apps/browser-extension/.output/a`, `.env.local`, `vaults/example/key.json`, `example.db-wal`, `example.db-shm`, `example.db-journal`, `backups/example`, `example.key`, `example.pfx`, `test-profiles/example`, `example.dmp`.

Trackable probes: `Cargo.toml`, `package.json`, `pnpm-workspace.yaml`, `Cargo.lock`, `pnpm-lock.yaml`, `tests/fixtures/login.html`.

### Handoff

When the tools are available, check root discovery with `pnpm -w exec node -p "process.cwd()"` and inspect Cargo's workspace root and members with `cargo metadata --offline --no-deps --format-version 1`. Neither command ran in this session. Dependency resolution, lockfile generation and app builds remain unverified.

**Next after review — M0.2** (not started). Draft the threat model and data flow, document the SQLCipher, single vault service and trusted authorization decisions, and define the dependency and license policy.

## M0.2 — Security design documentation, 2026-12-08

**Status** — Drafts complete and awaiting human review. The M0.1 workspace verification blocker persists. This documentation task required neither pnpm nor Cargo.

- [Threat model](THREAT_MODEL.md) traces unlock, selection, fill, save and backup across the browser, adapter, native service and local storage. Seven abuse cases identify expected controls, future synthetic checks and the milestone responsible for evidence.
- [ADR 001 and dependency policy](DECISIONS.md) record the three baseline architecture decisions, rejected alternatives, consequences, and how dependency provenance and license obligations will be reviewed.

| Verification | Result |
| --- | --- |
| `Get-Command pnpm,cargo,rustup -ErrorAction SilentlyContinue` | No commands resolved on PATH. |
| Compared the drafts with implementation sections 4–6, 8, 10, 15 and the M0.2 backlog entry | Found all three required decisions, the data flow, residual risks, review gates and dependency/license policy. |
| PowerShell link-target and trailing-whitespace checks on both new drafts | Exit 0. All four relative links resolved and neither draft contained trailing whitespace. |
| `git diff --check` | Exit 0 for the tracked diff, with the existing README line-ending notice. |

Negative security tests are specified for later milestones. Runtime behavior and security controls remain untested. Review the documented boundaries before dependent security work. Next planned task after review is M0.3, the WXT/Tauri scaffolds, controlled fixtures and CI setup. Its pnpm and Rust build checks still require the missing toolchains.

## M0.3 — Application shells and fixture infrastructure, 2026-12-08

**Status** — Extension and desktop frontend built. Fixture tests and workspace checks passed. Windows native build and execution are blocked on the MSVC linker. The Windows pull-request workflow is present locally and has not run remotely.

The popup and desktop window are separate React/TypeScript entry points labeled for synthetic testing. The popup requests zero permissions. The Tauri shell declares an explicit CSP, restricts navigation to the Windows app origin or its debug development server, and registers no application IPC commands. Native enforcement still needs a working Windows build. Two static loopback fixtures cover login and signup. The server reads only these files, rejects submissions and does not log request data. No native host, vault or credential flow was added.

### Dependency choices

- The popup follows the [WXT React starter](https://github.com/wxt-dev/wxt/tree/main/templates/react). WXT 0.21.5 and its React module 1.2.2 supply the MV3 build. The desktop scaffold derives from the [official Tauri generator](https://github.com/tauri-apps/create-tauri-app) 4.6.2, including its development icon. The starter greeting command and opener plugin were omitted.
- Both apps pin React and React DOM 19.3.1, their type declarations, Vite 8.4.1 and TypeScript 7.0.2. The desktop uses the Vite React plugin 6.3.1 and Tauri CLI 2.13.0. The only direct Rust crates are Tauri 2.13.0 and tauri-build 2.8.0. The lockfiles record transitive resolutions for both workspaces.
- Biome 2.6.10 supplies lint and formatting. Node's HTTP server and test runner cover fixtures. Registry metadata listed MIT for the web stack, Apache-2.0 for TypeScript, and MIT or Apache-2.0 for Biome and the Tauri packages. A local manifest check matched exact versions and found license declarations for all 17 direct JavaScript dependency entries across the three workspace manifests. Release notices and the full transitive license/advisory review remain outstanding.
- The first pnpm resolution automatically exempted Vite 8.4.2 from its minimum release age. That exception was removed, Vite was pinned to 8.4.1 and strict release-age handling was enabled. The final workspace has no age exclusions. Dependency lifecycle scripts were disabled throughout.

### Local verification

pnpm 11.28.13 and the official Rust 1.100.1 components were obtained in project-specific temporary directories. Rust archive hashes matched the official channel manifest. Tool paths were set for the verification processes only. M0.1's pending workspace discovery and lockfile checks now have evidence.

| Command or check | Actual result |
| --- | --- |
| `pnpm -w exec node -p "process.cwd()"` | Exit 0, repository root. pnpm install recognized three workspace projects. |
| `pnpm install --offline --frozen-lockfile --ignore-scripts` with the populated temporary store | Exit 0, already up to date. |
| `cargo generate-lockfile`, then `cargo metadata --locked --offline --no-deps --format-version 1` | Exit 0. Cargo locked 405 packages and identified the single desktop workspace member. |
| `pnpm lint`, `pnpm typecheck` | Both exit 0. Biome checked seven files. Both app type checks completed. An earlier lint run identified formatting in biome.json, corrected before the final run. |
| `node --test tests/fixtures/server.test.mjs`, then `pnpm test` | Initial run exited 1 with the server module missing. Final run passed all three HTTP tests, zero skipped. Verified IPv4 loopback binding, both fixture routes, form-action policy, POST 405 and unknown route 404. |
| `pnpm --filter browser-extension build` and generated manifest assertions | Exit 0. Chrome MV3 popup emitted. No permissions, optional permissions, host permissions, content scripts or external messaging declarations. Manual browser loading remains unverified. |
| Edge 158.0.4370.61 headless, new synthetic profile, unpacked build and popup DOM check | Browser and check exited 0. React rendered the heading and synthetic-testing notice from the extension URL. External name resolution was disabled. The first PowerShell probe stopped on an Edge background diagnostic, so the repeat check read stdout and the process exit code directly. |
| `pnpm --filter desktop build`, `cargo fmt --all -- --check` | Both exit 0. Desktop web assets emitted and Rust formatting passed. |
| `pnpm build`, `cargo test --workspace --locked --quiet` with Cargo offline | Both exit 1. Windows compilation stopped at missing `link.exe` while linking dependency build scripts. The native executable and Rust tests did not run. Clippy was not run locally. |
| `git diff --check` and `git check-ignore -v` on generated outputs | Exit 0. Existing README line-ending notice. Extension output, desktop dist, Cargo target and node_modules are ignored. |

**Next task remains M0.3 verification.** On Windows with the Visual Studio C++ toolset, Windows SDK and WebView2, run the native build, Clippy and Rust tests, then launch the desktop shell. The Edge smoke check covered the extension popup. M0.4 (the SQLCipher feasibility spike) has not started. M0.2's human security review remains open.

### M0.3 verification follow-up, 2026-12-09

- With temporary pnpm 11.28.13 and Rust 1.100.1, `pnpm build` rebuilt the Chrome MV3 extension and desktop frontend. The command exited 1 during native dependency compilation because Rust could not find `link.exe`. Compiling a standalone `fn main() {}` with the same compiler also exited 1 with the same error, isolating the blocker to the local toolchain.
- The Visual Studio installer probe, usual Visual Studio and Windows SDK directories, and checked machine registry entries returned no installation. WebView2 158.0.4370.61 was present. The supported Windows build still needs the Microsoft C++ Build Tools with Desktop development with C++ and a Windows SDK. [Tauri Windows prerequisites](https://v2.tauri.app/start/prerequisites/#windows)
- Fresh `pnpm lint`, `pnpm typecheck`, `pnpm test` and `cargo fmt --all -- --check` all exited 0. Seven files passed lint, both app type checks completed and all three fixture tests passed. Native build, Clippy, Rust tests and desktop launch remain open. M0.4 remains pending.

### M0.3 Windows verification completed, 2026-12-09

**Status** — Verified locally on Windows. The pull-request workflow has yet to run remotely.

Installed Microsoft Visual Studio Build Tools 2022 17.14.46 with the x64/x86 C++ toolset and Windows SDK 10.0.26100. The Microsoft-signed bootstrapper returned 1602 on the first attempt. The elevated retry completed with exit 0. A minimal Rust executable compiled and ran with MSVC linker 14.44.35230.0.

After the linker was available, compilation exposed an incomplete temporary Cargo source cache and a Tauri type-inference error. Rebuilt the cache from the existing crate archives and verified the affected archive against its lockfile checksum. Specified the unit configuration type for the navigation plugin. The navigation policy and dependency pins were preserved. The pinned Clippy 0.1.100 archive matched the official Rust manifest checksum.

| Check | Final result |
| --- | --- |
| `pnpm build` with Cargo offline | Exit 0. Built the Chrome MV3 extension, the desktop frontend and `target/release/desktop.exe`. |
| Desktop launch and WebView2 smoke check | Exit 0. The development window rendered the synthetic-testing notice in a fresh temporary WebView2 profile. External name resolution was disabled. |
| `cargo fmt --all -- --check` | Exit 0. |
| `cargo clippy --workspace --all-targets --locked -- -D warnings` | Exit 0 with no warnings. |
| `cargo test --workspace --locked` | Exit 0. Built and ran the test harness with zero Rust test cases. |
| `pnpm lint`, `pnpm typecheck`, `pnpm test` | All exit 0. Seven files passed lint, both app type checks passed and all three fixture tests passed. |
| Generated extension manifest assertions | Exit 0. MV3 with zero permissions, host permissions or content scripts and no external messaging declaration. |

**Next task — M0.4.** Verify SQLCipher on Windows using only synthetic data. M0.2's human security review remains open.

## M0.4 — SQLCipher feasibility, 2026-12-09

**Status** — Verified locally on Windows x64 (MSVC).

The test-only Cargo member uses rusqlite with bundled SQLCipher and vendored OpenSSL. The desktop application does not depend on the probe.

Cargo resolved the workspace lockfile through the crates.io CloudFront index after the default endpoint timed out. The added archives and the previously unfetched `pkg-config` archive matched their Cargo.lock checksums. The Windows build uses the existing MSVC toolset and a checksum-verified temporary native Perl 5.44.0. The first Strawberry Perl download stalled. No Perl installation or Cargo registry configuration was added to the system.

The first compile reached the expected missing test helper error (E0583). With the helper in place, `cargo test -p sqlcipher-probe --offline --locked -- --nocapture` exited 0 with one test passed. It reported **SQLCipher 4.20.0 Community** and **OpenSSL 3.6.3**. The test reopened the synthetic database with the correct raw key, rejected the wrong key and no key with `NotADatabase`, and verified that the rejected reads left the file unchanged. The file had neither the plain SQLite header nor the synthetic sentinel bytes. The wrong-key attempt produced the expected SQLCipher HMAC diagnostic.

MSVC's `dumpbin /dependents` confirmed the probe imports no SQLCipher, SQLite or OpenSSL DLLs. The debug link emitted MSVC LNK4099 for the vendored OpenSSL debug-symbol database (`ossl_static.pdb`). Linking and execution succeeded. The spike used the standard bundled build with `OPENSSL_RUST_USE_NASM=0`. The [decision record](DECISIONS.md) documents the pinned dependencies and license review.

`cargo fmt --all -- --check`, `cargo test --workspace --locked` and `cargo clippy --workspace --all-targets --locked -- -D warnings` all exited 0 with Cargo offline. The workspace ran one Rust test, with zero failures. `cargo tree -p desktop --offline --locked` excluded the probe, rusqlite, SQLCipher and openssl-sys. `pnpm test` passed all three loopback fixture tests. `git diff --check` exited 0 with the existing README line-ending notice.

**Next task — M0.5.** Verify native messaging with harmless ping/status payloads. Production vault and IPC security design still require human review.

## M0.5 — Native messaging feasibility, 2026-12-09

**Status** — Verified locally with Edge 158.0.4370.61 on Windows x64. The [Windows service IPC draft](NATIVE_IPC.md) awaits human security review.

The isolated Cargo binary uses the serde and serde_json versions already present in the lockfile. It reads 32-bit native-endian length prefixes, bounds requests at 1,024 bytes, and accepts only versioned synthetic `ping` and `status` messages with empty payloads. The PID in the probe response lets the smoke test observe process lifecycle. Standard output contains only framed responses. Malformed requests terminate the probe with an error and no reply.

| Check | Observed result |
| --- | --- |
| `cargo test -p native-messaging-probe --offline` before the handler | Exit 101. Both new tests failed as expected due to absent replies and validation. |
| `cargo test -p native-messaging-probe --offline --locked` and `cargo build -p native-messaging-probe --offline --locked` | Both exit 0. Two framed requests succeeded on one stream. Nine malformed or unsupported inputs were rejected without a reply. |
| `node tests/native-messaging/edge-smoke.mjs` | Exit 0. A listed extension received both replies from one live host. Disconnect stopped that process. A second, unlisted extension received the browser's access rejection. After the runner removed its temporary Edge HKCU entry, the listed extension received a host-unavailable error. The fresh browser profile was removed. Chrome-specific registration remains unverified. |
| `cargo fmt --all -- --check`, `cargo test --workspace --locked`, `cargo clippy --workspace --all-targets --locked -- -D warnings` with Cargo offline | All exit 0. Three Rust tests passed. The SQLCipher test link repeated its known LNK4099 vendored OpenSSL debug-symbol warning. |
| `pnpm lint`, `pnpm test`, `pnpm typecheck`, `pnpm --filter browser-extension build` | All exit 0. Eight files checked by Biome, three fixture tests passed, both app type checks passed, and the product extension build declared zero permissions. |

The browser allowlist result covers the browser-launched fixture only. Windows service and client authentication remain open design decisions, including peer identity, server verification, enrollment and revocation. See the [threat model](THREAT_MODEL.md) and [Edge native messaging documentation](https://learn.microsoft.com/en-us/microsoft-edge/extensions/developer-guide/native-messaging).

**Next task — M0.6.** Define and test shared protocol types and errors with synthetic fixtures. Secret-bearing IPC remains gated on human review.

## M0.6 — Shared protocol contract, 2026-12-09

**Status** — Verified locally on Windows. The M0 foundation and feasibility checks have local evidence. Remote CI and Chrome-specific host registration remain unverified.

Added the Rust `password-manager-protocol` crate and TypeScript `@password-manager/types` package. They model version 1 synthetic `ping` and `status` calls, successful replies and the 11 documented error codes. Both validate exact object shapes and string correlation IDs. The Rust decoder also rejects malformed UTF-8/JSON, duplicate fields and bodies over 1,024 bytes. The TypeScript checks consume browser-decoded objects. The M0.5 binary remains a separate lifecycle probe with numeric IDs and a PID. [Contract scope](NATIVE_IPC.md)

The same fixture corpus exercises both implementations with four successful envelopes, all 11 fixed error replies, 27 malformed shapes and two unsupported-version messages. An intermediate Rust run exposed Serde's acceptance of positional arrays. The final decoder requires objects at the envelope and nested payload boundaries. The Rust byte tests verify the exact limit by padding a valid message.

| Check | Observed result |
| --- | --- |
| `node --test packages/types/protocol.test.mjs` and `cargo test -p password-manager-protocol` before validators | Exit 1 and 101 respectively. The valid request and reply cases failed with the stubs in each language. |
| `pnpm install --offline --frozen-lockfile --ignore-scripts` with the populated store | Exit 0. Four workspace projects, including the new types package. |
| `pnpm lint`, `pnpm typecheck`, `pnpm test` | All exit 0. Ten files passed lint, three packages passed type checking and all five tests passed. |
| `cargo fmt --all -- --check`, `cargo test --workspace --locked --quiet`, `cargo clippy --workspace --all-targets --locked -- -D warnings` with Cargo offline | All exit 0. Six Rust tests passed. The SQLCipher test link repeated its known OpenSSL debug-symbol warning. |

**Next planned task — M1.1.** Review site permission and enrollment boundaries, then implement permission and onboarding controls for explicit synthetic site enablement. Production IPC and real-data use remain subject to the existing review gates.

## M1.1 — Synthetic site permission controls

**Status** — Verified locally with Edge 158.0.4370.61 on Windows. The trusted popup supports explicit access, revocation, blocking and unblocking for the fixed synthetic origin. Browser consent and the saved mode are both required for enablement. Unblocking leaves the fixture disabled. The [permission decision](DECISIONS.md) records the scope.

| Check | Observed result |
| --- | --- |
| `node --test tests/fixtures/site-access.test.mjs` before the implementation | Exit 1. All five cases failed against the stubs. |
| `pnpm lint`, `pnpm typecheck`, `pnpm test` | All exit 0. Biome checked 14 files, three packages type-checked and all 10 tests passed. Cases cover missing or declined grants, exact fixture URLs, revocation, denylist precedence and failed preference writes. |
| `pnpm --filter browser-extension build --mode development`, `pnpm build` | Both exit 0. The development manifest declares `storage` and one optional host permission for `http://127.0.0.1:4174/*`. The standard manifest has zero permissions and its bundle omits the fixture code. Both builds disallow incognito and declare no content scripts. The locked native desktop build succeeded. |
| Edge smoke checks in disposable profiles | Exit 0. At 280 px in light mode and 336 px in dark mode there was no horizontal overflow. Tab reached Enable access with visible focus. Block persisted across reload, and Unblock returned to disabled. Visible Edge granted port 4174, kept port 4175 denied and revoked the grant on Disable access. Both temporary profiles were removed. |

The Impeccable context launcher could not create its engine cache. The popup used the checked-in product and design guidance and was inspected in the isolated Edge runs. Chrome and screen-reader checks remain open.

**Next task — M1.2.** Add the detector, classifier and inline launcher for enabled synthetic fixtures. Review any new browser capability before introducing it.

## M1.2 — Synthetic form detection and account selector

**Status** — Verified locally in Edge 158.0.4370.61 on Windows. The development extension classifies form metadata, observes changes and places a keyboard-accessible launcher beside a visible password field on the two explicitly enabled loopback fixtures. The launcher opens the browser toolbar popup, where the sample account can be selected. Detection reads field metadata and geometry. Selecting the sample leaves the form values intact. The [registration decision](DECISIONS.md#m12--development-detector-registration) records the scope of the development permission.

| Check | Observed result |
| --- | --- |
| `node --test tests/fixtures/form-classifier.test.mjs` before the classifier | Exit 1. Both new tests failed against the stub. |
| `pnpm lint`, `pnpm typecheck`, `pnpm test` | All exit 0. Biome checked 21 files, three packages passed type checking and all 12 tests passed. The classifier cases include hidden, one-time-code, unrelated and ambiguous fields. |
| `pnpm --filter browser-extension build --mode development`, `pnpm --filter browser-extension build` | Both exit 0. Generated manifest assertions confirmed that only development declares `storage`, `scripting` and the single optional loopback host. Neither build declares required host permissions or static content scripts. The standard bundle omits the worker, detector and fixture selector. |
| Disposable Edge smoke test | Exit 0. Confirmed explicit enablement, exact route registration, hidden and dynamically replaced fields, launcher removal on leaving the fixture route and recovery on Back, no launcher on port 4175, the launcher name and button role in the accessibility tree, a 336 CSS px toolbar popup, sample selection without field changes, and launcher and registration removal after blocking. The launcher did not overlap the fixture submit button. |

The browser test exercised top-level fixtures and one same-document history transition. Chrome, screen-reader use and broader dynamic layout and performance coverage remain open. The synthetic launcher uses the committed Navigation API event to recheck the route after history changes. [Navigation event reference](https://developer.mozilla.org/en-US/docs/Web/API/Navigation/currententrychange_event)

**Next task — M1.3.** Review the origin and document authorization boundary before adding explicit synthetic fill and negative end-to-end checks. Production credential release remains subject to human security review.

## M1.3 — Explicit synthetic fill

**Status** — Verified locally in disposable Edge 158.0.4370.61 on Windows using synthetic fixtures.

The development toolbar popup offers **Fill sample login** on the exact synthetic login page. One-use approval is scoped to the popup document, active tab and verified browser document for up to 30 seconds. The isolated script checks the original form and field elements, current visibility and submission destinations before it writes the sample. Signup stays detection-only. The [decision record](DECISIONS.md#m13--explicit-synthetic-fill) describes the boundary and the existing optional grant.

| Check | Observed result |
| --- | --- |
| `node --test tests/fixtures/fill-policy.test.mjs` against the policy stubs | Exit 1 with all three tests failing as expected. A follow-up scheme regression also failed before the HTTP destination check. |
| Popup context regression | The new policy test failed with exit 1 before the fix. Edge supplied the extension ID and popup URL but omitted the sender document ID. The fix binds approvals to a unique browser-reported popup context and rejects ambiguous or mismatched contexts. |
| `pnpm lint`, `pnpm typecheck`, `pnpm test` | All exit 0. Biome checked 25 files, three packages passed type checking and all 16 tests passed. |
| `pnpm --filter browser-extension build --mode development`, `pnpm --filter browser-extension build` | Both exit 0. Generated manifest and bundle assertions confirmed the existing single optional loopback grant and exclusion of the sample and fill path from the standard build. |
| Edge DOM integration check | Exit 0. The bundled fill module wrote only the two sample fields, dispatched two input events and did not submit. It refused hidden, disabled, offscreen and replaced fields, a cross-origin action, and a cross-origin override on an associated image submit control. |
| `pnpm test:e2e` | Exit 0 with the normal loopback grant in a fresh Edge profile. The toolbar filled both sample fields without submitting, ignored a scripted click and refused an ordinary extension tab's request. It rejected hidden, offscreen and replaced fields, cross-origin form actions and submitter overrides, same-URL reload, approval replay and a blocked site. The fixture on port 4175 had no launcher and stayed empty. The runner removed the disposable profile. |

The first live run exposed the missing popup sender document ID. Later runs exposed a race in reopening the popup and timed out waiting for the optional loopback grant. The successful run exercised the popup-context fix and the updated runner's launcher and popup-close checks. Chrome verification remains open.

**Next task — M1.4.** Build the popup/options, generator, lock and host status states, and save-confirmation UI with synthetic entries. Real-data use and production credential release still require their separate human review.

## M1.4 — Synthetic popup, options and save preview

**Status** — Verified locally in disposable Edge 158.0.4370.61 on Windows, 2026-12-10.

The development popup includes a masked password generator and a timed save/update preview for the bundled sample account. Extension Options controls simulated ready, locked, host-unavailable and host-incompatible states and the fixture's save-prompt preference. The worker checks simulated readiness at both fill steps. The standard build excludes the development options and preview tools. [Decision record](DECISIONS.md#m14--development-preview-tools)

| Check | Observed result |
| --- | --- |
| `node --test tests/fixtures/preview-tools.test.mjs` | The six preview tests failed against the stubs. A seventh regression failed before limiting Options writes to edited fields. The final workspace run passed all seven. |
| `pnpm lint`, `pnpm typecheck`, `pnpm test` | All exit 0. Biome checked 31 files, three packages passed type checking and all 23 tests passed. |
| `pnpm --filter browser-extension build --mode development`, `pnpm build` | Both exit 0. The default shell could not find Cargo. The retry used the installed Visual Studio x64 developer command prompt and the pinned temporary Rust toolchain with Cargo offline. The root build produced the standard extension and `target/release/desktop.exe`. Manifest and bundle assertions passed without additional extension permissions. |
| `pnpm test:e2e` | Exit 0 after normal loopback consent. Verified masking, reveal and clear, preview cancellation, save and update, simulated lock and host states, and that a stale Options tab cannot undo **Never for this site**. Storage contained only the three fixture preference keys. The existing explicit-fill and negative fixture cases still passed. |
| Edge visual and keyboard check | Exit 0. The 280 px dark popup and 760 px light Options view had no horizontal overflow. Tab reached Options with a visible focus outline. The disposable profiles and captures were removed. |

Impeccable's context loader exited 127 because its engine cache was unavailable. The repository's product and design guidance, screenshots and browser checks were used directly. Generation and save/update remain development previews. Chrome and full screen-reader verification remain open.

**Next task — M1.5.** Verify SPA and dynamic-form behavior, broaden accessibility checks, measure detection performance and record unsupported scenarios.

## M1.5 — Browser fixture regressions and accessibility

**Status** — The Edge fixture suite passed on Windows with Edge 158.0.4370.61, 2026-12-10. Validation in installed Chrome and a live screen reader remains open.

Added repeatable checks for same-document route departure and Back, field replacement and relabelling, native dialogs, stale authorizations, keyboard activation and popup accessibility. Fixed launcher placement and updates inside ordinary native dialogs and restored focus when a save review closes. [Decision record](DECISIONS.md#m15--dynamic-fixture-launcher-and-save-review-focus)

| Check | Observed result |
| --- | --- |
| `pnpm test:e2e` before the fixes | Exit 1. Relabelling alone and opening a native dialog failed to show a usable launcher. Opening and dismissing save review also lost focus. A separate test assertion required a 2 CSS px focus outline; Edge reported a visible solid 1.6 px outline under forced colors, so the final check tests for a visible outline. |
| `pnpm lint`, `pnpm typecheck`, `pnpm test`, development extension build | All exit 0. Biome checked 32 files, three packages type-checked, and all 23 unit and fixture tests passed. |
| `pnpm build` | Exit 0 using the installed x64 MSVC developer shell and Cargo offline. Earlier attempts found incomplete extracted sources for `alloc-no-stdlib` and `alloc-stdlib`. Rebuilding in a fresh temporary Cargo cache from the existing index and archives produced the standard extension and `target/release/desktop.exe`. Dependency pins remained unchanged. |
| Generated manifest and bundle checks | Exit 0. The development build kept the single optional loopback grant. The standard build excluded fixture scripts, sample data and developer options. |
| `pnpm test:e2e` in Edge | Exit 0 after normal loopback consent. All new SPA, modal, keyboard and focus checks passed. An approval did not survive departure and Back, or fill a form behind a modal. The existing origin, hidden-field, replay and blocked-site cases still passed. Chromium's accessibility tree exposed the launcher name, button role and focus. The popup reflowed at 280 CSS px and 200% text size, with visible focus under forced colors and reduced motion. Sampled light/dark text contrast was at least 6.23:1 and the focus token contrast at least 6.05:1. |
| `pnpm test:e2e --chrome` | Exit 1 in installed Chrome 159.0.8154.59. The disposable profile opened the extensions page and timed out after 120 seconds without observing the unpacked extension. The fixture suite did not run in Chrome. |
| Detection latency | **72.5 ms p95**, **76.4 ms max** over 20 local Edge reloads with an enabled fixture. An in-page observer timed form availability to visible launcher. The sample met the 200 ms p95 target for this warm local scenario. |

| Scenario | Current coverage or limit |
| --- | --- |
| Top-level fixture routes | Detection is limited to the enabled exact loopback fixture. The bundled sample fills `/login` only. Ordinary native dialogs can host their own launcher. |
| Iframes and shadow roots | Both open and closed shadow-root forms and a same-origin nested fixture were observed without a launcher. Runtime script registration remains top-level only. |
| Other form layouts | Multi-step forms, ambiguous fields and forms beyond the existing scan limits remain unsupported. Transformed dialogs fall outside the verified placement model because the launcher uses viewport coordinates. In-place edits to existing label text nodes may need a subsequent observed mutation. |
| Platform and assistive technology | The browser accessibility tree and keyboard checks do not cover speech output. Framework-controlled inputs, real sites and cold-worker timing were outside this fixture run. |

The Impeccable context loader exited 127 before audit tooling could run. The checks above use the repository's design guidance and direct browser observations. The developer browser suite supports the normal manual Chrome Load unpacked path. [Chrome extension testing guidance](https://developer.chrome.com/blog/extension-news-june-2025)

**Next planned task — M2.1.** Review the approved cryptography and key-lifecycle design before starting the vault core. Remaining Chrome and screen-reader evidence is tracked above.

## M2.1 — Vault key wrapping review

**Status** — The repository user approved the storage threat model and key-wrap design for synthetic M2.1 implementation under [IMPLEMENTATION.md §22](../IMPLEMENTATION.md#22-phase-wise-plugin-execution-overlay). Independent assessment remains required for real-data use and release.

The [review record](KEY_WRAP_REVIEW.md) covers the v1 envelope, authenticated fields, vault-identity binding, input and KDF bounds, libraries, and synthetic acceptance tests. During preparation, an isolated Rust harness fetched the candidate archives into the temporary Cargo cache and then tested them offline.

| Check | Observed result |
| --- | --- |
| Review document check | Exit 0. Confirmed contiguous fields through byte 109, the 61-byte associated-data boundary and the local implementation-plan link. |
| Synthetic primitive check with Node 26.14.0 | Exit 0. Matched the RFC 9106 §5.3 Argon2id vector. The AES-256-GCM round trip passed and both altered associated data and an altered tag were rejected. This was a reference check of the installed runtime. [RFC 9106 test vector](https://www.rfc-editor.org/rfc/rfc9106.html#section-5.3) |
| `cargo test -p sqlcipher-probe --offline --locked -- --nocapture` | Exit 0, one test passed. SQLCipher 4.20.0 Community with OpenSSL 3.6.3 reopened the synthetic database with the correct key. Wrong-key and unkeyed reads were rejected without modifying the file. The known vendored OpenSSL `LNK4099` debug-symbol warning and the expected wrong-key HMAC diagnostic reappeared. |
| `cargo metadata --offline --locked --no-deps --format-version 1` and `cargo fmt --all -- --check` | Both exit 0 with Cargo and Rust 1.100.1. Offline metadata listed four workspace members. |
| Local KDF timing reference | Exit 0. Node 26.14.0 ran 12 timed synthetic Argon2id derivations after one warm-up at the proposed 64 MiB, three passes, one lane profile. Median **375.6 ms**, maximum **450.1 ms**. |
| `node --test tests/fixtures/crypto-primitives.test.mjs`, `pnpm lint`, `pnpm test` | All exit 0. The three new Node checks verify the public Argon2id and AES-256-GCM fixtures and reject alterations to associated data, ciphertext or tag. Biome checked 33 files and all 26 workspace tests passed. [Public vector fixtures](../tests/fixtures/crypto-primitives.json) |
| Isolated Rust harness, `cargo test --offline --locked` | Exit 0, two tests passed on Windows x64 MSVC with Rust 1.100.1. Argon2 0.6.0 matched the RFC 9106 vector. AES-GCM 0.11.1 matched NIST example 5 and rejected changes to associated data, ciphertext and tag. The harness used a separate temporary manifest and lockfile. Cargo metadata reported MIT or Apache-2.0 licensing and Rust 1.85 minimum for both crates and zeroize 1.9.2. |
| Temporary Rust benchmark, `cargo build --release --offline --example kdf_timing`, `kdf_timing.exe`, `cargo test --release --offline --locked` | All exit 0 on Windows x64 MSVC with Rust 1.100.1 and an Intel Core i5-11400H. Both published-vector tests passed in release mode. With 12 timed derivations per path, alternating their order after warm-up, the library-owned buffer measured **116.2 ms median**, **143.1 ms max**. The caller-owned buffer with zeroization measured **128.8 ms median**, **232.0 ms max**. Every timed result matched the synthetic reference. The buffer was exactly **64 MiB** and the benchmark process reached **68.86 MiB** peak working set across both paths. Vault unlock timing and memory on other hardware remain open. |

## M2.1 — Vault key wrapping

**Status** — Implemented and verified on Windows x64 MSVC with Rust 1.100.1 using synthetic inputs, 2026-12-10.

The standalone `password-manager-crypto-core` workspace crate uses OS randomness for the database key, salt and nonce. Argon2id derives the wrapping key from the exact bounded UTF-8 input. AES-256-GCM authenticates the full 61-byte header before the core returns the database key. Fixed-length and version-1 parameter checks run before derivation. The core uses zeroization guards for its key buffers and Argon2 work memory.

| Check | Observed result |
| --- | --- |
| Red run, `cargo test -p password-manager-crypto-core --lib --release --offline` against stubs | Exit 101, six expected failures. Two authentication tests accepted the stub's unconditional error. |
| Independent v1 vector, Node 26.14.0 | Exit 0. Node generated a 109-byte record with explicit big-endian KDF parameters, salt, nonce, a 32-byte wrapped key and a 16-byte tag. The Rust wrap and unwrap tests both matched that fixture using a passphrase with whitespace, Unicode and an embedded NUL. |
| `cargo fmt --all -- --check` and `cargo clippy --workspace --all-targets --offline --locked -- -D warnings` | Both exit 0. The initial crate Clippy check exited 101 on the fixed-size chunk iterator. The typed four-byte slice change passed workspace Clippy and preserved the independent v1 vector. |
| `cargo test -p password-manager-crypto-core --release --offline --locked` | Exit 0, all 10 tests passed. Covered published vectors, wrong passphrase, altered authenticated fields and tag, rejected vault IDs and parameter bounds before derivation, and entropy failure. |
| `cargo test --workspace --offline --locked` | Exit 0 on the final rerun, 16 tests passed, including 10 crypto-core tests, two native-messaging tests, three protocol tests and the SQLCipher probe. The probe emitted the existing `LNK4099` OpenSSL debug-symbol warning and expected wrong-key diagnostics. |
| `pnpm lint` and `pnpm test` | Both exit 0. Biome checked 33 files and all 26 TypeScript and fixture tests passed. |
| `pnpm typecheck` | Exit 0 for the three TypeScript packages after adding the existing temporary pnpm shim to the process PATH. The direct Node invocation exited 1 because its nested script could not find pnpm. |
| Dependency review | Offline locked Cargo resolution succeeded. The four direct pinned crates list MIT or Apache-2.0 licensing. RustSec lists the previously identified AES-GCM issue as patched for the pinned version. A full advisory scan remains open because neither `cargo-audit` nor `cargo-deny` was available locally. [RustSec advisory](https://rustsec.org/advisories/RUSTSEC-2023-0096.html) |

Read-only agent review found no blocking issue for synthetic use. The trailing-byte regression now uses an otherwise valid envelope. The review recorded Argon2 library-local stack temporaries without explicit cleanup as a limitation for independent security review.

**Next task — M2.2.** Establish how the selected vault provides the expected ID, review the metadata and database pairing design, then build the SQLCipher repository and its schema, migrations and encryption checks with synthetic records.

## M2.2 — SQLCipher storage review

**Status** — SQLCipher API behavior verified on Windows x64 MSVC with Rust 1.100.1, 2026-12-10. The repository user approved the [storage design](VAULT_STORAGE_REVIEW.md) for synthetic M2.2 implementation.

The draft binds the selected vault ID to both the wrapper and an encrypted database identity row. It defines separate open and create flows, rollback journaling, and a verified encrypted copy before migration. A matching older pair for the same vault can still pass the identity checks. The current changes are documentation and disposable synthetic probes.

| Check | Observed result |
| --- | --- |
| `cargo test -p sqlcipher-probe --offline --locked -- --nocapture` | Exit 0, three tests passed on SQLCipher 4.20.0 Community with OpenSSL 3.6.3. The raw-key C API interoperated with the existing PRAGMA-based reader. The clean database passed the structure and encrypted-page checks. A changed data page yielded an integrity report without modifying the file on validation. The live rollback journal contained a page image but no plaintext sentinel, and rollback restored the original value. |
| Probe retries | The initial compile exited 101 because rusqlite does not decode `usize` directly. The next run exited 101 because the pinned SQLCipher returned text for cipher status and page size. The probe now checks the exact text for cipher status and parses cipher page size. The final workspace run also verified inactive status on an unkeyed handle and zero plaintext header bytes on a keyed one. |
| `cargo fmt --all -- --check` and `cargo clippy --workspace --all-targets --offline --locked -- -D warnings` | Both exit 0. |
| `cargo test --workspace --offline --locked` | Exit 0, all 18 tests passed, including all three SQLCipher probe cases. The existing OpenSSL `LNK4099` debug-symbol warning and expected wrong-key HMAC diagnostics remained. |

## M2.2 — Encrypted vault repository

**Status** — Implemented and verified with synthetic data on Windows x64 MSVC and Rust 1.100.1, 2026-12-10.

The Windows `password-manager-vault-core` crate uses SQLCipher for staged vault creation, verified opens, credential changes and bounded metadata search. Vault publication refuses replacement at the filesystem operation. Opening matches the selected ID against the wrapper and encrypted identity record and takes an application ownership lock. Search canonicalizes HTTPS origins and never projects the password or notes columns. Revision checks stop stale updates and deletes from overwriting newer changes.

Fresh vaults apply schema versions 1 and 2 together. An older vault can upgrade only after verification of an independent encrypted copy. The schema index and version ledger update are committed together. The review identified shared file identity and an HTTPS parser edge case. The repository now rejects multiply linked files and userinfo, including when `://` occurs later in malformed input. [Storage design](VAULT_STORAGE_REVIEW.md)

| Check | Observed result |
| --- | --- |
| Test-first runs, `cargo test -p password-manager-vault-core --offline` and locked reruns | Exit 101 on missing create/open behavior, on missing credential operations, and on missing migration behavior. The read-only review regressions each failed before the fix: an NTFS hard link passed as an independent copy, and an unusual HTTPS input bypassed userinfo rejection. |
| `cargo fmt --all -- --check` and `cargo clippy --workspace --all-targets --offline --locked -- -D warnings` | Both exit 0. |
| `cargo test --workspace --offline --locked` | Exit 0, 29 tests passed. All 11 vault-core tests passed, including missing and mismatched files, wrong passphrases, corruption, pending recovery, encrypted journal inspection, no-replace publication, exact origin matching, revision conflicts, and migration rollback after an injected version-ledger failure. The final run also verified retry with an existing unchanged encrypted copy. The known OpenSSL `LNK4099` debug-symbol warning remained. |
| `pnpm lint` and `pnpm test` | Both exit 0. Biome checked 33 files and all 26 JavaScript tests passed. |
| Pinned dependency manifests | The registry versions were already resolved by the workspace. The new crate pins rusqlite, tempfile, url, uuid, windows-sys, getrandom and zeroize. Their direct licenses are MIT or Apache-2.0. The existing SQLCipher and OpenSSL redistribution terms remain in the decision record. A full advisory scan is still open. |

The native integration must provision the access-restricted Windows app-data root and verify reparse-point handling on supported configurations. Cooperating writers use the ownership lock. Legacy pair rollback, power-loss durability and recovery of an interrupted transaction remain outside this verification. The repository uses synthetic data and stays disconnected from the desktop and browser.

**Next task — M2.3.** Review the native vault session lifecycle, then implement lock and unlock, inactivity behavior, master-passphrase change and secure generation with synthetic fixtures.

## M2.3 — Vault lifecycle and password generation

**Status** — Implemented and verified end to end in the standalone Windows x64 Rust core with synthetic vaults, 2026-12-11.

The user authorized the [native lifecycle contract](VAULT_LIFECYCLE_REVIEW.md) for synthetic end-to-end verification. `vault-core` now owns a single selected session with background expiry, bounded authentication delay and synchronized lock and result publication. Successful interactive credential operations refresh the deadline. An in-flight read or unlock loses its result if lock wins. A write that has already committed can report its nonsecret outcome after lock. Existing revision checks still apply.

Passphrase changes authenticate the current wrapper and validate the live database. The new wrapper is flushed, checked against that same database, and replaced on the same filesystem while exclusive ownership is held. The change preserves `vault.db`, checks the outcome by reading the wrapper back, and locks the session after a successful or indeterminate change. The standalone generator follows the existing 12–128 character rules, obtains OS entropy and clears its owned output buffer on drop.

| Check | Observed result |
| --- | --- |
| Test-first generator and session runs | The generator run exited 101 with six expected stub failures. The initial session run exited 101 with three expected failures for missing unlock, delay and passphrase-change behavior. The focused locked reruns then passed all six generator tests and all three initial session tests. |
| Windows Cargo cache and retry | The first workspace attempts exited 101 because six locked archives had incomplete extracted sources in the temporary cache. Restored them from existing archives after matching `Cargo.lock` checksums. Offline Windows metadata resolution then passed. The first final test rerun hit `LNK1104` when the previous test process still held the vault test executable. Retried sequentially. |
| `cargo fmt --all -- --check` and `cargo clippy --workspace --all-targets --offline --locked -- -D warnings` | Both exit 0 on the final source. |
| `cargo test --workspace --offline --locked` | Exit 0, all 45 Rust tests passed, including 10 lifecycle tests and six generator tests. The tests exercised background expiry without status polling, lock races, capped passphrase delay, real Windows sharing denial, successful replacement with unchanged database bytes, and pre-/post-publication failure handling. The known vendored OpenSSL `LNK4099` debug-symbol warnings and expected synthetic wrong-key diagnostics remained. |
| `pnpm lint` and `pnpm test` | Both exit 0. Biome checked 33 files and all 26 JavaScript tests passed. |

Read-only reviews checked generator sampling and lifecycle ordering. The lifecycle fix drops revoked connections and ownership handles under the session mutex before admitting another operation. Standalone synthetic tests inject native lock and suspend events. Windows event delivery into the app, power-loss durability and independent security review still require evidence before real-data use.

**Next task — M2.4.** Review encrypted backup and staged restore before implementing them with synthetic vaults.

## M2.4 — Authenticated backup and staged restore

**Status** — Implemented and verified on Windows x64 with synthetic vaults, 2026-12-11.

The repository user approved the [backup and restore contract](BACKUP_RESTORE_REVIEW.md) for synthetic development. The Windows vault core exports a bounded `.pmbk` file from a quiesced SQLCipher database and its wrapper. The v1 authentication tag covers the header, exact wrapper and database ciphertext. The writer verifies the archive through the restore reader before publishing a new file without replacement.

Restore validates the complete archive and the SQLCipher identity in private staging. Existing-vault previews require a locked native session, retain exclusive selection ownership and expire after five minutes. Lock revokes the preview. Confirmation switches the selection to the verified generation while preserving the old encrypted pair. Missing selection metadata alongside retained generations fails closed. Ordinary vault open, create and upgrade use the selection guard.

| Check | Observed result |
| --- | --- |
| Quiesced-copy and Windows replacement probes | Both passed in the initial locked workspace run. An independent encrypted fixture copy opened while a subsequent edit stayed in the source. A sharing-denied selection replacement left the original pointer in place. |
| Registry dependency resolution | The offline fetch exited 101 before HKDF and HMAC were cached. The sandboxed registry request could not connect. The approved registry fetch exited 0 and added only HKDF and HMAC 0.13.0 to the existing RustCrypto graph. Both declare MIT or Apache-2.0. SHA-256 reuses the existing 0.11.3 pin. |
| Test-first and interoperability checks | All three backup stubs failed with exit 101 before the archive and restore implementation. Node 26.14.0 independently generated the published-format fixture header and its HKDF/HMAC tag for a synthetic key and payload. The Rust test uses those exact expected bytes. |
| `cargo fmt --all -- --check` and `cargo clippy --workspace --all-targets --offline --locked -- -D warnings` | Both exit 0. The initial Clippy run exited 101 on a redundant forwarding closure, which was replaced with the function itself. |
| `cargo test --workspace --offline --locked` | Exit 0, all 56 Rust tests passed, including nine archive and restore tests and two storage substrate probes. Tested cross-install round-trip, tamper rejection including a same-DEK wrapper substitution, no plaintext sentinel in the archive or staging, preview revocation and expiry, injected disk-full and migration failures, Windows sharing denial, and fail-closed restart selection. Existing OpenSSL debug-symbol warnings remained. |
| `cargo test -p password-manager-vault-core --offline --locked -- backup::tests::encrypted_archive_round_trips_and_refuses_to_overwrite_a_backup --exact` | Exit 0 on the final source after the Clippy fix, one cross-install round-trip passed. |
| `pnpm lint` and `pnpm test` | Both exit 0. Biome checked 33 files and all 26 JavaScript tests passed. |

Production integration must provision or verify the Windows ACL of the backup destination and app data root. Power-loss and crash recovery, a full dependency advisory scan and independent security review remain open. The filesystem and cryptographic checks in this task cover disposable synthetic vaults only.

**Next task — M2.5.** Extend fault-injection and resilience evidence for corruption, concurrent access, disk-full behavior, interrupted writes and data leakage on synthetic vaults.

## M2.5 — Vault resilience and recovery evidence

**Status** — Verified on Windows x64 MSVC with Rust 1.100.1 and synthetic vaults, 2026-12-11.

The standalone Windows tests now exercise three additional failure cases using disposable synthetic vaults.

| Case | Evidence |
| --- | --- |
| Database reaches its page limit | SQLCipher returned `SQLITE_FULL` when an update needed more pages. The repository rejected the edit. The committed title, revision, origin and database bytes survived reopening. [SQLite page limits](https://www.sqlite.org/pragma.html#pragma_max_page_count) |
| Concurrent edits to a single revision | Two synchronized threads submitted updates against the same revision. One commit survived. A stale replay failed, and reopening returned the winning title and origin. |
| Process terminated with a hot rollback journal | A dedicated fixture child spilled uncommitted database pages. The parent terminated only that child. The native owner refused normal unlock and backup publication for the interrupted pair. Verified restore recovered the committed entries and retained the interrupted database, wrapper and journal byte for byte. [SQLite rollback journals](https://www.sqlite.org/lockingv3.html#the_rollback_journal) |
| Synthetic leakage checks | The test scanned the interrupted ciphertext, wrapped key, rollback journal, backup and captured child diagnostics for the fixture passphrases, passwords and username. The existing workspace checks cover corruption, malformed wrappers and archives, wrong passphrases, stale restore previews and blocked activation. |

`cargo test -p password-manager-vault-core --offline --locked -- resilience::` exited 0 with three tests passed. `cargo test --workspace --offline --locked` exited 0 with 59 passed. Both commands list one ignored test entry for the writer fixture launched by the process-interruption test. The existing vendored OpenSSL debug-symbol warnings remained. `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets --offline --locked -- -D warnings`, `pnpm lint`, `pnpm typecheck`, and `pnpm test` all exited 0. The JavaScript suite passed 26 tests.

Process interruption is verified for the backup-based recovery path. Physical power-loss behavior, app-data ACL provisioning, live OS notifications, the complete dependency advisory scan and independent security review remain open. These runs use zero real credentials and leave production recovery policy unchanged.

**Next task — M3.1.** Review the trusted desktop integration boundary before implementing onboarding, unlock, vault management and backup controls with synthetic records.

## M3.1 — Desktop preview and proposed trust boundary

**Status** — Development preview verified on Windows x64, 2026-12-11. Trusted vault integration awaits human security design review.

The preview opens a sample vault with searchable titles and origins, a selected login detail, and an explicit lock action that clears the search and selection. It uses fixed `.test` metadata and has no password fields, disk or clipboard access, native commands or persistent storage. Vite includes the preview only when serving source in development. [Desktop trust review](DESKTOP_TRUST_REVIEW.md)

| Check | Observed result |
| --- | --- |
| Test-first preview check | Headless Edge’s renderer crashed inside the tool sandbox. The approved run in a disposable profile exited 1 before implementation because the welcome screen was absent. A subsequent run reproduced an Enter activation issue in the test driver. Sending the Enter key and its expected text resolved it. |
| `node tests/e2e/desktop-preview.mjs` | Exit 0 with Edge 158.0.4370.61. Verified Tab and Enter into the preview, case-insensitive search, detail selection, heading focus after navigation and lock, clearing search and selection on reopen, no Web Storage use and 360 px reflow. Inspected rendered light and dark screenshots. Screen-reader testing remains open. |
| Build exclusion regression | Before the fix, `pnpm --filter desktop build` with `NODE_ENV=development` emitted preview JS and CSS, and the marker scan exited 1. The automated check now builds in memory with that same environment and confirms no preview asset or sample marker is emitted. |
| `pnpm lint`, `pnpm typecheck`, `pnpm test` | Exit 0 for each on the final source. Biome checked 36 files without warnings. All 26 JavaScript tests passed. |
| `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets --offline --locked -- -D warnings`, `cargo test --workspace --offline --locked` | Exit 0 for each. All 59 Rust tests passed with one ignored entry for the child writer fixture launched by the resilience suite. Existing OpenSSL debug-symbol warnings and expected synthetic SQLCipher wrong-key diagnostics remained. |
| `pnpm build` and production desktop asset scan | Exit 0 with Node 26.14.0, pnpm 11.28.13 and Rust 1.100.1. Built the Chrome MV3 assets and the Windows desktop executable without an installer. The desktop output contained no preview markers. |

The read-only review verified the fixture boundary and identified the inherited-environment build regression. The review also confirmed that Tauri can recognize its configured development URL as local. The proposed native contract requires omitting vault handlers and state from that build even when the webview label matches.

**Next task — Finish M3.1 after human review.** Approve the proposed native boundary, then connect the trusted desktop flows to the reviewed Rust owner with synthetic vaults. Verify Windows app-data ACLs and reparse-point checks, actual session-lock and suspend delivery, command denial, and backup and restore. M3.2 remains pending separate native IPC and authentication review.

## M3.1 — Windows storage and desktop command preflight

**Status** — The repository user approved the synthetic Windows integration boundary. The storage and command preflight is implemented. [Approved desktop contract](DESKTOP_TRUST_REVIEW.md)

The bundled app prepares an isolated synthetic directory under Windows local app data. The guard creates a protected DACL, verifies storage identity and existing owners and grants, and returns a volume-qualified path while retaining the directory handles. The app grants a single Windows command to the bundled `main` webview. The command reports storage readiness and requires an empty request. Loopback mode skips directory setup and command registration. The native window restricts navigation and denies popups.

| Check | Observed result |
| --- | --- |
| Test-first Windows storage and command checks | Exit 101 before implementation on directory creation and bundled caller admission. The tool sandbox later denied ancestor-handle access with Win32 error 5. The approved fixture runs identified metadata-only handles that allowed renames and a sharing violation during encrypted directory publication. The final handle modes exclude delete sharing while permitting publication under the verified private root. |
| `cargo test -p password-manager-vault-core --offline --locked -- protected_directory::` | Exit 0 with five tests passed. Verified private-root creation and reopen, blocked root and ancestor renames, junction denial, unchanged rejection of inherited and unexpected descendant ACLs, and SQLCipher creation and locked-session restart through the volume-qualified path. A read-only review also verified the added volume identity and descendant checks. |
| `cargo test -p desktop --features custom-protocol --offline --locked -- storage_status:: --include-ignored` | Exit 0 with three tests passed. A hidden WebView2 instance using a fresh profile received `ready` from the bundled main page. Mock Tauri dispatch rejected the wrong webview, loopback, remote origin, nonempty JSON, and a 4,096-byte raw body. The default-feature test run verified that loopback setup leaves no storage state and dispatch denies the command. |
| `cargo fmt --all -- --check` and `cargo clippy --workspace --all-targets --offline --locked -- -D warnings` | Both exited 0. |
| `cargo test --workspace --offline --locked` | Exit 0 with 66 tests passed. The dedicated writer fixture launched by the process-interruption test is listed as one ignored entry. Existing vendored OpenSSL debug-symbol warnings and expected synthetic SQLCipher authentication diagnostics remained. |
| `pnpm lint`, `pnpm typecheck`, `pnpm test`, `node tests/e2e/desktop-preview.mjs` | Each exited 0. Biome checked 36 files, all 26 JavaScript tests passed, and the disposable Edge preview and build-exclusion regression passed. |
| `pnpm build` and production desktop asset scan | Exit 0 on the final offline build with `OPENSSL_SRC_PERL` set to the existing native Perl. Built Chrome MV3 assets and `target/release/desktop.exe` without packaging an installer. The asset scan found no synthetic preview markers. Existing vendored OpenSSL `LNK4099` debug-symbol warnings remained. |

The first native release build exited 1 because OpenSSL could not find Perl. With the existing native Perl 5.44.0, the next build exited 1 because the temporary Cargo source cache lacked OpenSSL’s `Configure` script. Restored 2,434 missing OpenSSL files and 65 missing Tauri files from their checksum-matched `Cargo.lock` archives. No tool installation or dependency download was required.

Storage readiness is a startup snapshot. The command preflight never opens a vault or accepts credentials. The Windows fixtures use temporary directories and disposable browser profiles. Live WebView2 frame and navigation denial, OS session-lock and suspend delivery, credential commands, and selected backup or restore paths remain open.

**Next task — Continue M3.1.** Bind the verified root to the native vault owner, route Windows lifecycle events into session revocation, and test synthetic create, unlock and lock end to end before adding the editor and recovery controls.

## M3.1 — Synthetic desktop create, unlock and revocation

**Status** — Implemented the bundled Windows sample flow, 2026-12-12. Windows protects the app-managed root, and a native lease pins the single desktop owner. Creation publishes the random vault ID and verified SQLCipher repository in one directory move. Startup validates the selected file pair and opens it locked. The onboarding screen uses a public sample passphrase held in Rust and offers no passphrase input. [Ownership decision](DECISIONS.md#m31--synthetic-desktop-ownership-and-revocation)

The bundled main window receives a new native-issued document identifier after each load. Create, status and lock requests identify the document, and unlock adds the generation read by the UI. Tauri checks both before scheduling authentication, and Rust rechecks the generation under the session lock. Manual lock, inactivity, reload, close and the Windows lifecycle receiver revoke admission. Windows permits unlock only after both suspend and session-lock inhibition have cleared.

The code review identified an unlock that could take a fresh generation after Tauri queued the async command, a renameable ownership lease and acceptance of a valid-looking selection with no file pair. The changes add synchronous admission, a document and unlock generation check, no-delete sharing on native lock files, and selection validation before reporting a locked vault.

The test-first owner check exited 101 before the owner API existed. The initial three Windows owner tests passed. The first WebView2 flow passed before the review findings. After adding the admission checks, the fixture attempted unlock immediately after the injected resume using the prior UI ticket and exited 101. The fixture now reads a fresh admission after resume and checks stale tickets separately.

| Check | Observed result |
| --- | --- |
| `cargo test -p desktop --features custom-protocol --offline --locked -- --include-ignored` | Exit 0 with four tests passed. The bundled WebView2 UI created and unlocked a disposable vault, locked on injected suspend and same-session Windows lock messages, rejected unlock while inhibited, and required fresh admission on resume and session unlock. It also rejected a replay after manual lock and rejected the prior document after reload. Mock Tauri dispatch refused other webviews, loopback, remote origins, invalid arguments and missing lifecycle registration. |
| `cargo fmt --all -- --check` and `cargo clippy --workspace --all-targets --offline --locked -- -D warnings` | Both exited 0. |
| `cargo test --workspace --offline --locked` | Exit 0 with 71 tests passed and one dedicated child writer fixture listed as ignored. The native owner tests covered pinned exclusive ownership, wrong-passphrase backoff, a locked restart, stale admission and both inhibition flags, and damaged selections. The idle-expiry test verified that an earlier admission could no longer open the vault. |
| `pnpm lint`, `pnpm typecheck`, `pnpm test`, `node tests/e2e/desktop-preview.mjs` | All exited 0. All 26 JavaScript tests passed and disposable Edge verified the loopback preview and bundle separation. |
| `pnpm build` and bundled asset scan | Exit 0 with a Windows executable and Chrome MV3 assets. The inspected web assets excluded the loopback preview and the public sample passphrase. The Windows linker reported the existing OpenSSL debug-symbol warnings. |
| Bundled UI visual fixture | The final disposable Edge run exited 0. Inspected the create, locked and unlocked screens at 760 px light and 360 px dark. The visual fixture simulated status replies. The hidden WebView2 run above exercised the real native commands. |

Windows notifications were registered on the fixture window and tested with messages sent to that window. A physical Windows lock and suspend cycle still needs verification in a controlled desktop session. The sample passphrase is public by design. Use the documented fixture flow with synthetic data only.

**Next task — Continue M3.1.** Connect bounded metadata search and the synthetic credential editor to the native owner. The generator, backup and restore controls, and settings remain part of M3.1. Physical Windows lifecycle verification and independent security review remain open.

## M3.1 — Synthetic desktop search and editing

**Status** — Verified on Windows x64, 2026-12-12. This closes the desktop search and editor slice of M3.1.

The bundled Windows app lists up to 25 sample logins at a time, searches titles and usernames, and lets users add or edit one record’s title, username, favorite state and allowed HTTPS `.test` origins. The Rust vault owner creates a sample password and preserves stored passwords and notes during metadata edits. Tauri returns metadata only. An edit checks the original revision in the same transaction that saves the changes. [Desktop record decision](DECISIONS.md#m31--synthetic-desktop-record-editing)

The test-first owner check exited 101 before the new record API existed. The focused owner test then passed. Review found that a queued request could reuse a locked ticket after unlock, idle expiry could race response submission, and editor teardown could hide confirmation of a committed save. Unlock now grants a fresh generation, record response submission shares the native revocation lock, and the desktop keeps the fixed save acknowledgement through editor teardown.

| Check | Observed result |
| --- | --- |
| `cargo test -p desktop --features custom-protocol --offline --locked -- --include-ignored` | Exit 0, six passed. In a disposable bundled WebView2 profile, the fixture added, searched and edited a login, checked the returned field set, rejected a stale revision, restored keyboard focus on cancel, discarded an unsaved draft on injected suspend, rejected locked and stale tickets, and confirmed empty local and session storage. Command tests also rejected unauthorized webviews, origins, unexpected fields, invalid test origins and out-of-range pages. |
| `cargo test --workspace --offline --locked` | Exit 0, 75 passed and one child writer fixture listed as ignored. The owner rejected locked and revoked generations, and a native fixture verified that metadata updates preserved both secret fields. |
| `cargo fmt --all -- --check` and `cargo clippy --workspace --all-targets --offline --locked -- -D warnings` | Both exited 0. |
| `pnpm lint`, `pnpm typecheck`, `pnpm test`, `node tests/e2e/desktop-preview.mjs` | All exited 0. JavaScript passed 26 tests. Disposable Edge verified the loopback preview and its exclusion from production web assets. |
| `pnpm build` and a production web asset scan | Build exited 0 and produced Chrome MV3 assets and the Windows executable without an installer. The scan found none of the seven preview and Rust-only fixture markers. Vendored OpenSSL emitted its existing `LNK4099` debug-symbol warnings. |

The Impeccable context loader could not run because its engine was missing from the local cache. The editor follows `PRODUCT.md` and `DESIGN.md`, with keyboard focus verified in WebView2. Physical Windows lock and suspend delivery, a separate visual pass across themes and zoom levels, and independent security review remain open. Use synthetic records only.

**Next task — Continue M3.1.** Connect the existing Rust password generator to the trusted desktop UI using synthetic fixtures. Backup, restore and settings follow within M3.1.

## M3.1 — Synthetic desktop password generator

**Status** — Verified in the bundled Windows app, 2026-12-12. This closes the generator slice of M3.1.

The unlocked bundled Windows app can generate a sample password with 12–128 characters, selectable lowercase, uppercase, numbers and symbols, and an option to exclude similar characters. It calls the existing Rust generator and masks the sample by default. Reveal rechecks the current session. The sample clears at 30 seconds, when the panel closes, or when the renderer observes lock. Generation does not extend the idle deadline, save a login, or use the clipboard. [Generator decision](DECISIONS.md#m31--synthetic-desktop-password-generator)

The test-first parser check exited 101 because a valid request was rejected before the command existed. Once implemented, the focused test passed. A read-only review identified a reveal between native lock and the UI status poll and a rapid close/reopen that could retain a sample. Reveal now checks the original admission again, and reopening mounts a fresh form. The native test also revokes an already-generated reply before publication.

| Check | Observed result |
| --- | --- |
| `cargo test -p desktop --features custom-protocol --offline --locked -- --include-ignored` | Exit 0 with eight passed. WebView2 exercised all four character groups and exclusions, invalid requests, default masking, explicit reveal and hide, a 128-character result without horizontal overflow, rapid close and reopen, the full 30-second expiry, and clearing a visible result on injected suspend. It rejected a foreign document and locked or stale admissions. |
| `cargo test --workspace --offline --locked` | Exit 0 with 77 passed and one child writer fixture listed as ignored. The native tests covered revocation between generation and reply submission, rejection of an admission issued while locked, and exact idle expiry after a successful admission check. |
| `cargo fmt --all -- --check` and `cargo clippy --workspace --all-targets --offline --locked -- -D warnings` | Both exited 0. |
| `pnpm lint`, `pnpm typecheck`, `pnpm test`, `node tests/e2e/desktop-preview.mjs` | All exited 0 on the final run. JavaScript passed 26 tests. The initial lint run flagged import ordering, which was fixed. Disposable Edge verified preview isolation. |
| `pnpm build` and a production web asset scan | Build exited 0 and produced Chrome MV3 assets and the Windows executable. The scan found none of the eight preview and Rust-only fixture markers. Vendored OpenSSL emitted its existing `LNK4099` debug-symbol warnings. |

Impeccable’s local context engine was unavailable. The UI used `PRODUCT.md`, `DESIGN.md` and the skill’s hardening references directly. The renderer uses the existing 750 ms status polling to clear an already visible sample on native lock. Physical Windows lifecycle delivery, a visual pass across themes and zoom levels, and independent security review remain open.

**Next task — Continue M3.1.** Connect encrypted backup creation to the trusted desktop controls using synthetic vaults and native file selection. Restore and settings follow within M3.1.

## M3.1 — Synthetic desktop encrypted backup

**Status** — Verified on Windows x64, 2026-12-12. This closes the backup creation slice of M3.1.

The locked sample vault offers a native Windows folder picker. Rust pins the chosen local directory and creates or checks its protected `Password Manager Backups` subfolder. It then writes and verifies one encrypted `.pmbk` archive and publishes it without replacement. The renderer receives a fixed result and never receives the selected path. [Destination decision](DECISIONS.md#m31--synthetic-desktop-backup-destination)

The focused test initially exited 101 because the backup owner method was missing. The initial desktop compile caught a borrow of the IPC request across its move. The implementation now takes an owned reference to the backup permit before moving the request. Review also found a gap between path selection and pinning and a modal dialog that could run inside the WebView2 callback. Native code pins the directory before the worker starts, posts the dialog from a worker to the window thread, and checks the document again before delivering completion.

| Check | Observed result |
| --- | --- |
| `cargo test -p desktop --features custom-protocol --offline --locked -- --include-ignored` | Exit 0, eight passed. The disposable bundled WebView2 fixture opened and cancelled the real Windows folder dialog and checked focus on return. It supplied a disposable folder for successful selection, verified the resulting archive through the restore reader, and found none of the scanned fixture plaintext sentinels. It also checked rejection of renderer-supplied paths, requests while unlocked, a revoked picker result, and a destination with unapproved ACLs. |
| `cargo test --workspace --offline --locked` | Exit 0, 78 passed and one child writer fixture listed as ignored. The owner refused a destination inside the live vault, kept the chosen folder pinned against replacement, kept an existing archive byte for byte, and rejected stale or unlocked admission. Storage tests exercised reparse rejection and cancelled publication after staging. |
| `cargo test -p desktop --offline --locked` | Exit 0 with seven passed after adding the native-dialog cancellation fixture. |
| `cargo fmt --all -- --check` and `cargo clippy --workspace --all-targets --offline --locked -- -D warnings` | Both exited 0. |
| `pnpm lint`, `pnpm typecheck`, `pnpm test`, and `node tests/e2e/desktop-preview.mjs` | All exited 0 on the final runs. JavaScript passed 26 tests. The initial Edge run timed out while Rust checks were running. An isolated retry passed without code changes. |
| `pnpm build` and a production web asset scan | Exit 0 with the Windows executable and Chrome MV3 assets. The eight preview and Rust fixture markers were absent from the web bundle. OpenSSL emitted its previously observed `LNK4099` debug-symbol warnings. |

The Impeccable context engine was unavailable. The UI uses the project’s design guidance and the local hardening references. Physical Windows lock and suspend and independent security review remain open. The desktop backs up a closed synthetic vault and returns only status to the renderer.

**Next task — Continue M3.1.** Connect the existing verified restore staging and explicit confirmation to the trusted desktop UI with synthetic archives. Settings follow within M3.1.

## M3.1 — Restore an existing synthetic desktop vault

**Status** — Verified on Windows x64, 2026-12-13. This closes the existing-vault restore slice of M3.1.

The locked Windows sample vault can review and restore a matching encrypted `.pmbk` backup. The native picker opens one local archive read-only before background verification. The renderer displays the authenticated date, vault ID and login count, with a separate confirmation action. Rust retains the prior encrypted generation on activation. The vault stays locked after restore. [Restore decision](DECISIONS.md#m31--restore-into-the-locked-sample-vault)

The test-first check exited 101 before the restore owner methods existed. The first focused implementation test passed. Review identified preview delivery after stage expiry and a superseding picker that could leave an older token live. Rust now checks the exact stage at reply submission, reports the remaining review lifetime and invalidates the older token when accepting a new picker request. The optional Windows Shell file filter failed to compile with `E0583` because the local cache lacked its `Common` module. The implementation uses the existing Windows features and validates the `.pmbk` extension in Rust.

| Check | Observed result |
| --- | --- |
| `cargo test -p desktop --features custom-protocol --offline --locked -- --include-ignored --nocapture` | Exit 0 with eight passed. The bundled WebView2 fixture opened and cancelled the real Windows file dialog, then supplied disposable archive paths for malformed-file denial, preview, cancel and explicit confirmation. It rejected a superseded token and a token revoked by injected Windows lock, moved focus to the review heading, and recovered the backed-up login after unlocking. |
| `cargo test --workspace --offline --locked` | Exit 0, 80 passed and one child writer fixture listed as ignored. The restore tests verified that a pinned input could not be renamed, changing the source path after preview left the confirmed stage intact, and the previous vault database was retained byte for byte. Native expiry released the selection lease. Revocation after confirmation took the stage still prevented the generation switch. |
| `cargo fmt --all -- --check` and `cargo clippy --workspace --all-targets --offline --locked -- -D warnings` | Both exited 0 after removing the optional filter. |
| `pnpm lint`, `pnpm typecheck`, `pnpm test`, and `node tests/e2e/desktop-preview.mjs` | All exited 0. JavaScript passed 26 tests. Disposable Edge confirmed the loopback preview remains isolated from the bundled app. |
| `pnpm build` and a production web asset scan | Exit 0 with the Windows executable and Chrome MV3 assets. The eight preview and Rust fixture markers were absent from the web bundle. OpenSSL emitted its existing `LNK4099` debug-symbol warnings. |

The bundled retries exposed an intermittent stall in timed native dialog cancellation and a click with a stale renderer ticket immediately after injected Windows lock and unlock. The fixture now closes only its own visible picker and retries with a separate explicit click after the renderer refreshes. The app rejects the stale ticket on the first click.

The Impeccable context engine was unavailable. The restore screen uses the project's design guidance and the skill's local hardening references. Physical Windows lock and suspend, separate visual checks across themes and zoom, and independent security review remain open.

**Next task — Continue M3.1.** Add restore from an encrypted sample archive to first-run onboarding. Settings follow within M3.1.

## M3.1 — Restore during first-run onboarding

**Status** — Verified on Windows x64, 2026-12-13. This closes the first-run restore slice of M3.1.

The Windows onboarding screen offers restore from an encrypted `.pmbk` sample archive. Native code verifies the archive, shows authenticated date, vault ID and login count, and waits for separate confirmation. The verified archive remains in an encrypted stage under the protected app root. Confirmation checks that the approval is current and the primary path is empty, then publishes the locked vault without replacement. [First-run decision](DECISIONS.md#m31--restore-during-first-run-onboarding)

The initial focused test exited 101 because the prior owner rejected restore before a primary existed. It passed once the first-run path was connected. Review identified a valid archive with a reserved nil vault ID that desktop startup could not reopen, and a race between temporary-stage cleanup and the protected-directory scan. The desktop rejects the reserved ID before preview and clears or takes the pending stage before scanning. The review screen returns focus to the picker when it expires or is revoked.

The first workspace run exited 101 when the nil-ID test tried to publish its archive under an ancestor the test had already pinned. The fixture now writes that archive in its isolated source directory before opening the protected destination.

| Check | Observed result |
| --- | --- |
| `cargo test --workspace --offline --locked` | Exit 0 with 82 passed and one child writer fixture listed as ignored and launched by its parent test. The native tests covered reserved ID rejection, cancel, replay, injected suspend and resume, expiry and revocation during publication, competing creation, occupied destination preservation, and reopening the restored encrypted sample record. |
| `cargo test -p desktop --features custom-protocol --offline --locked -- --include-ignored --nocapture` | Exit 0 with eight passed. The disposable bundled WebView2 fixture verified first-run review, cancellation and focus return, explicit confirmation, and the locked screen after restore. It supplied disposable archive paths for successful selection and also covered the existing-vault backup and restore flow and cancelled the native file picker. |
| `cargo fmt --all -- --check` and `cargo clippy --workspace --all-targets --offline --locked -- -D warnings` | Both exited 0. |
| `pnpm lint`, `pnpm typecheck`, `pnpm test`, `pnpm --filter desktop build`, and `node tests/e2e/desktop-preview.mjs` | All exited 0. JavaScript passed 26 tests. Disposable Edge confirmed that the loopback preview remains isolated from the bundled app. |
| `pnpm build` and production web asset scan | Build exited 0 with the Windows executable and Chrome MV3 assets. The scan found none of the eight preview and Rust fixture markers. OpenSSL emitted its existing `LNK4099` debug-symbol warnings. |

Impeccable’s local context engine was unavailable. The screen uses the project’s design guidance and the skill’s local hardening references. Physical Windows lock and suspend, visual checks across themes and zoom, and independent security review remain open.

**Next task — Continue M3.1.** Implement and verify trusted desktop settings with synthetic fixtures.

## M3.1 — Trusted desktop settings

**Status** — Settings verified on Windows x64, 2026-12-13. Physical lifecycle verification remains open for M3.1.

The Windows sample app offers system, light and dark themes and an inactivity timeout of 1–60 minutes. Settings can be edited from onboarding or the locked screen. Rust saves only these two preferences in the protected application root and applies the timeout on the next unlock. Missing or unreadable preferences use the five-minute default and system theme. Settings stay on this device across restart and remain outside encrypted vault backups. [Settings decision](DECISIONS.md#m31--local-desktop-settings)

The test-first native check exited 101 because the settings API did not exist. The bundled fixture also exited 101 at the settings step before the command and screen were wired. Restricted-shell runs failed to create the protected test directory in both a new settings test and existing vault tests. The native settings check passed in an approved disposable Windows context. Review narrowed settings entry to onboarding and locked views to preserve drafts, corrected focus and feedback after editing, and added object-only checks at both preference boundaries.

| Check | Observed result |
| --- | --- |
| `cargo test --workspace --offline --locked` | Exit 0 with 84 passed and one child writer fixture listed as ignored and launched by its parent test. The new settings tests covered the saved timeout at the exact deadline after authorized activity, protected persistence across owner restart, recovery from oversized or non-object settings, and denial for out-of-range, unlocked or revoked writes. |
| `cargo test -p desktop --features custom-protocol --offline --locked -- --include-ignored --nocapture` | Exit 0 with eight passed. The bundled WebView2 fixture checked default settings, light and dark selections, reflow at 200% zoom, focus entry, focus retention and return, and persistence after reload. It denied a foreign document, stale and unlocked writes, and malformed values or fields. It repeated first-run and existing-vault restore, backup, and record workflows. |
| `cargo fmt --all -- --check` and `cargo clippy --workspace --all-targets --offline --locked -- -D warnings` | Both exited 0. |
| `pnpm lint`, `pnpm typecheck`, `pnpm test`, and `pnpm --filter desktop build` | All exited 0. JavaScript passed 26 tests. |
| `node tests/e2e/desktop-preview.mjs` | Exit 0 on its isolated rerun. The first attempt timed out connecting to disposable Edge while the native suites and build ran. The successful rerun verified the loopback preview and production bundle exclusion under `NODE_ENV=development`. |
| `pnpm build` and production web asset scan | Exit 0 with the Windows executable and Chrome MV3 assets. None of the eight preview and Rust fixture markers appeared in the desktop web bundle. OpenSSL emitted the existing `LNK4099` debug-symbol warning. |

Impeccable’s context engine was unavailable. The settings screen uses the project’s design guidance and the skill’s local hardening references. The existing theme tokens used for the settings controls yielded label contrast above 13:1 and control border contrast above 3:1 in both themes. Physical Windows lock and suspend, a separate assistive-technology pass, and independent security review remain open.

**Next task — M3.2 native IPC security design review.** The service and enrollment implementation awaits human approval of the [native IPC design](NATIVE_IPC.md).

## M3.2 — Synthetic native messaging framing

**Status** — Framing verified on Windows x64. Service authentication and enrollment remain pending design approval.

The existing synthetic `ping` and `status` probe now uses one shared stdio frame reader and writer from the Rust protocol crate. The reader rejects invalid lengths before reading the body and distinguishes a clean disconnect from a truncated frame. The writer enforces the same 1,024-byte bound, flushes each reply and reports a closed stream. The lifecycle probe retains its numeric correlation IDs, process ID and synthetic reply values. The M3.2 review records which guarantees the browser allowlist and Windows pipe permissions provide and which guarantees still require a peer identity and enrollment design. [Technical review findings](NATIVE_IPC.md#m32-technical-review-findings)

| Check | Observed result |
| --- | --- |
| `cargo test -p password-manager-protocol --test native_frame --offline --locked` | Test-first run exited 101 because the shared framing API did not exist. |
| `cargo test -p password-manager-protocol -p native-messaging-probe --offline --locked` | Exit 0 with nine passed. Checks covered consecutive requests, exact wire output, clean EOF, truncated frames, rejection of empty and oversized frames, and flush failure. The Rust envelope and probe compatibility tests also passed. |
| `cargo fmt --all -- --check` and `cargo clippy -p password-manager-protocol -p native-messaging-probe --all-targets --offline --locked -- -D warnings` | Both exited 0. |
| `cargo build -p native-messaging-probe --offline --locked` and direct child-process stdio smoke check | Build exited 0. The smoke check sent consecutive `ping` and `status` frames and read two matching replies. A separate run rejected an oversized prefix with no reply. The first smoke invocation used the wrong argument index for the executable path. The corrected invocation exited 0. |

The focused checks exercised only local synthetic streams. No host registration or real browser profile was required. The production browser and desktop applications were outside the framing change.

**Next task — Continue M3.2 security design review.** Choose and approve how the Windows adapter and service verify each other, how the trusted desktop confirms enrollment, and how revocation survives restarts. Confirm that an unrelated process running as the same user cannot act on an enrollment before connecting the vault owner to the service.

## M3.2 — Mutual-authentication fixture proposal

**Status** — Proposal ready for human review. It covers a disposable Windows fixture using a local named pipe, TLS 1.3 mutual certificate authentication and existing synthetic `ping` and `status` messages. A test launcher provides both expected peer identities independently of the pipe. The proposed cases cover correct peers, missing or substituted identities, endpoint collision, disconnect, revocation and restart. Browser approval and persistent enrollment are separate production design decisions. [Fixture proposal and acceptance checks](NATIVE_IPC.md#proposed-m32-mutual-authentication-fixture)

The repository lockfile and configured local Cargo cache were inspected. They contain no rustls or certificate-generation package for the proposed fixture. The design references Microsoft pipe access and impersonation guidance, rustls configuration documentation and the TLS 1.3 specification. `git diff --check` exited 0. This slice changes documentation only.

**Next task — Review and approve the disposable fixture.** After approval, resolve the project-local TLS dependencies and build the test pair. Verify both peer directions and failure cases before returning to browser enrollment and vault ownership integration.

## M3.2 — Verified synthetic Windows mutual TLS

**Status** — The owner-approved fixture passed on Windows x64. The test launcher starts two disposable processes, generates short-lived test identities in memory, and passes their bootstrap state through inherited private handles. Both sides require TLS 1.3, verify the certificate chain and exact expected leaf, and apply the 1,024-byte codec to synthetic `ping` and `status` only. The client also verifies the expected server name. The pipe rejects remote connections by configuration, scopes access to the current logon, and rejects generic write access in the local test. [Approved scope and evidence](NATIVE_IPC.md#proposed-m32-mutual-authentication-fixture)

| Check | Observed result |
| --- | --- |
| `cargo test -p native-ipc-fixture --offline` | Test-first compilation exited 101 because the pipe module did not exist. The pipe passed after implementation. |
| `cargo test -p native-ipc-fixture -p password-manager-protocol -p native-messaging-probe --offline --locked -- --nocapture` | Exit 0. The fixture accepted both authenticated requests and rejected missing client authentication, untrusted issuers in both directions, same-issuer leaf substitutions and an incorrect server name. It also checked the first-instance collision, the narrowed Windows access rights, bounded handshake time, simultaneous revocation priority, active pipe closure and rejection of stale trust after restart. All nine protocol and probe regression tests passed. |
| `cargo fmt --all -- --check` and `cargo clippy -p native-ipc-fixture -p password-manager-protocol -p native-messaging-probe --all-targets --offline --locked -- -D warnings` | Both exited 0. |
| `cargo fetch --offline --target x86_64-pc-windows-msvc` and desktop dependency inspection | Fetch exited 0 using official registry metadata and checksum-verified archives in the project Cargo cache. Rustls, rcgen, tokio-rustls and the fixture were absent from the desktop runtime dependency tree. |

Cargo’s HTTPS transfers initially timed out. The official archives were retrieved and verified against the registry before the offline build. Missing files in cached Windows dependencies were restored from the already locked archives after checksum verification. The first TLS compile caught a moved value in a reply check and an exit-status formatting error. Code review also led to guarded child entry, revocation priority and separate assertions for chain, pin and server-name denial. The final verification ran with disposable processes in one Windows logon. Cross-logon and remote-origin runtime tests remain open.

**Next task — Review production browser enrollment.** Decide how the desktop authorizes the exact live adapter and service identities and how enrollment survives an update or restart. Vault ownership integration awaits that review.

## M3.2 — Browser enrollment review and Edge lifecycle

**Status** — Edge lifecycle verified on Windows x64 with Edge 159.0.4402.55. This review proposed one approval per live port, with both trusted windows confirming locally computed fingerprints for the short-lived leaf and issuer certificates. Restart, disconnect and updates require a fresh approval. Persistent trust requires a signing principal and protected enrollment records that have their own review. [Browser enrollment contract](NATIVE_IPC.md#approved-m32-synthetic-browser-enrollment)

| Check | Observed result |
| --- | --- |
| `cargo build -p native-messaging-probe --offline --locked` | Exit 0. Built the existing synthetic host. |
| `node tests/native-messaging/edge-smoke.mjs` | Exit 0. Observed the old host exit on port disconnect and browser shutdown, and fresh hosts after reconnect and restart of the same disposable profile. The allowlisted extension received synthetic replies. The unlisted extension and removed registration were both denied. |
| `node --check tests/native-messaging/edge-smoke.mjs`, `pnpm lint`, and `git diff --check` | All exited 0. |

Read-only Chrome setup review found branded Chrome 159.0.8154.59 and no Chrome for Testing binary in the checked locations. Google removed the Edge harness's unpacked-extension flag from branded Chrome. Chrome runtime evidence needs its own disposable setup. The proposal review added exact issuer approval, certificate role checks, a single-use admission gate, and race tests. The Edge harness targets the browser-specific debugger path from the disposable profile when closing it. [Chrome extension loading announcement](https://groups.google.com/a/chromium.org/g/chromium-extensions/c/1-g8EFx2BBY/m/S0ET5wPjCAAJ)

**Next task — Implement the approved synthetic browser enrollment scope once reviewed.** Exercise both trusted windows and fresh approval after disconnect, restart or update. Chrome enrollment and extension update remain unverified by the Edge lifecycle check.

## M3.2 — Synthetic browser enrollment

**Status** — Verified on Windows x64 in Edge 159.0.4402.55 and Chrome for Testing 159.0.8154.59. Production IPC review remains open.

The owner approved the disposable browser demonstration. The extension fixture page and the native console require separate confirmation of locally computed SHA-256 leaf and issuer fingerprints. Both sides verify the approved role and TLS peer, consume one admission for the live connection, and permit only synthetic `ping` and `status`. Each pending or active connection has a two-minute lifetime. The production desktop, WXT extension and SQLCipher owner are outside this fixture. [Browser enrollment contract](NATIVE_IPC.md#approved-m32-synthetic-browser-enrollment)

| Check | Observed result |
| --- | --- |
| Initial `cargo test -p native-ipc-fixture --offline` and targeted regressions | The test-first build failed because the enrollment module was unavailable. The integrated negative checks then caught unknown fields on empty controls and certificates with no explicit role. The parser and import validation were tightened. |
| `cargo test -p native-ipc-fixture -p password-manager-protocol -p native-messaging-probe --offline --locked -- --nocapture` | Exit 0 after the fixes. The Windows transport fixture accepted both synthetic requests with approved identities. It denied malformed and oversized controls, malformed certificate chains, omitted or dual certificate roles, mismatched issuers, substituted leaves and stale trust. The approval gate denied expired and cancelled reviews and admitted exactly one of two concurrent attempts. All nine protocol and probe tests passed. |
| `cargo fmt --all -- --check`, focused `cargo clippy --all-targets --offline --locked -- -D warnings`, and `cargo tree -p desktop --edges normal --offline --locked` | Exit 0. The desktop's normal dependency tree excluded the fixture and its TLS packages. |
| `pnpm lint` and `pnpm test` | Both exited 0. All 26 JavaScript tests passed. |
| `node --check` on `edge.mjs` and `enrollment.js`, and `git diff --check` | All exited 0. |
| `node tests/native-ipc/browser/edge.mjs <transport executable>` | Edge 159.0.4402.55 exited 0. Trusted Space activation confirmed the page approval. A scripted click, missing agreement, malformed and swapped chains, a replacement port under the same desktop approval, stale approval after restart with fixture version 1.1, and post-revocation requests received zero application replies. Approved connections returned `pong` and `synthetic`. Cancellation, navigation and browser shutdown closed the corresponding connections. |
| Same browser harness with `PASSWORD_MANAGER_CHROME_FOR_TESTING` | Chrome for Testing 159.0.8154.59 exited 0 with the same positive and negative checks. The first launch failed on an incomplete extraction with Windows SideBySide event 33. Re-extracting all 305 entries from Google's pinned archive resolved it. [Official build directory](https://googlechromelabs.github.io/chrome-for-testing/) |

Initial runtime checks exposed a timer created before the Tokio runtime was entered and an Edge keyboard sequence that sent key events without activating the control. The desktop now creates its timer inside the runtime, and the test uses Space to activate focused buttons. Restart testing changes the unpacked fixture's manifest from 1.0 to 1.1 before relaunching the same disposable profile. Signed extension installation and in-place update delivery require separate verification.

**Next task — Continue M3.2 production IPC review.** Establish how the installed adapter and service prove their identities, how trust survives authorized updates and revocation, and how both browsers share the existing vault owner's lock state. This review gates persistent enrollment and vault integration.

## M3.2 — Installed host identity and shared vault ownership

**Status** — Design review recorded. Production browser identity and persistent revocation remain blocked on installed Windows evidence. The owner approved the proposed two-browser synthetic fixture. [Production IPC security review](NATIVE_IPC.md#m32-production-ipc-security-review)

Reviewed official Chromium, Edge and Windows documentation and the existing desktop setup, owner lease, lifecycle watcher and admission checks. Native Messaging supplies an allowlisted browser launch, while the installed process still needs independent proof of its authority on the live port. An isolated Windows service is a candidate for service-side protection. The browser-side signing principal and freshness of recovered revocations remain open. A read-only repository review confirmed the existing `PrimaryVault` can supply both synthetic clients with one state and identified the current window-bound lifecycle watcher as a later service migration dependency. [Threat model](THREAT_MODEL.md)

The initial `cargo test -p password-manager-vault-core --lib primary::tests --offline --locked` filter selected zero tests. The sandboxed full-library run exited 101 with 37 passed, 16 failed, and one ignored. Its failures occurred during Windows protected-directory setup, consistent with the earlier sandbox ancestor-handle limitation. The compiler emitted the existing OpenSSL `LNK4099` debug-symbol warning.

The approved rerun of `cargo test -p password-manager-vault-core --lib --offline --locked` exited 0 with 53 passed, zero failed, and one ignored in 120.42 seconds. The owner lease, locked reopen and independent Windows inhibition checks passed. `git diff --check` exited 0 and all ten added local Markdown links resolved. These checks verify the current vault behavior and review documentation. Installed peer identity and durable revocation are future acceptance tests.

**Next task — Implement the approved M3.2 two-browser synthetic owner fixture.** The proposal attaches two separately approved live ports to a disposable single owner. It verifies shared lock, per-peer revocation, disconnect, restart and reply-publication ordering. Production enrollment still requires its own platform evidence and human review.

## M3.2 — Shared synthetic vault owner

**Status** — Verified on Windows x64 with simultaneous Edge 159.0.4402.55 and Chrome for Testing 159.0.8154.59. The installed host trust decision remains open.

One protected SQLCipher `PrimaryVault` serves independently approved Edge and Chrome for Testing ports. The native console unlocks the synthetic vault, controls global lock and injected Windows events, and can revoke one peer. Replies retain the existing bounded protocol. Unlocked status is checked against the active owner admission at the final bounded handoff. Each peer uses a separate pipe and a fresh certificate on reconnect. [Implementation contract and smoke command](NATIVE_IPC.md#approved-two-browser-synthetic-owner-fixture)

| Check | Observed result |
| --- | --- |
| `cargo test -p native-ipc-fixture --test transport --no-run --offline` | Test-first build exited 1 with missing fixture modules. The completed fixture builds with the locked dependency graph. |
| `<transport executable> --shared-vault-checks` | Approved Windows run exited 0 with `Shared synthetic vault checks passed.` It verifies rejection of invalid fixture roots, the exclusive lease, stale admissions, independent Windows lock and suspend flags, locked reopen, and preservation of a corrupt fixture. The earlier sandboxed run exited 1 during protected-directory setup. |
| `cargo test -p native-ipc-fixture -p password-manager-protocol -p native-messaging-probe --offline --locked -- --nocapture` | Exit 0. The disposable Windows TLS transport fixture and all nine protocol and native messaging probe tests passed. The linker emitted the existing OpenSSL `LNK4099` warning. |
| `cargo fmt --all -- --check`, `cargo clippy -p native-ipc-fixture --all-targets --offline --locked -- -D warnings`, `pnpm lint`, and `node --check` for the four browser fixture scripts | All exited 0. The desktop normal dependency graph excludes the fixture and its TLS packages. |
| `node tests/native-ipc/browser/edge.mjs <transport executable> --shared-owner --idle` | Exit 0. Both browsers observed one locked or unlocked state. A current held reply resumed, while held replies were discarded on lock, peer revocation, and navigation. Revoking Edge left Chrome usable. The test verified fresh approvals after reconnect, clean owner restart on the same encrypted root, locked reopen, independent injected Windows inhibition flags, and the real one-minute idle deadline. |
| `node tests/native-ipc/browser/edge.mjs <transport executable>` and documentation checks | The original Edge smoke exited 0. `git diff --check` exited 0 and all 13 added local links resolved. |

Production enrollment, signed installation, and physical Windows lifecycle delivery remain open. The fixture uses only synthetic state and keeps the installed browser and desktop applications outside its test surface.

**Next task — Review the M3.3 synthetic candidate and fill contract.** Build the fixture-only path after that trust boundary is approved, then continue the synthetic save journey before the wider MVP regression pass.

## M3.3 — Synthetic candidate and fill review

**Status** — The owner approved the contract. It connects the existing trusted WXT toolbar popup to the authorized shared-owner fixture and limits delivery to a single generated synthetic login on the exact existing loopback route. The design defines scope, native and browser reply ordering, per-port invalidation and the required browser checks. [Approved contract](NATIVE_IPC.md#approved-m33-synthetic-selection-and-fill)

Reviewed the current worker, popup, form snapshot, fixture IPC and vault owner with a focused read-only browser-side review. The current content script fills bundled values and the development manifest has no native host permission. The proposed opt-in build obtains values only from the approved live IPC port. The existing Rust and TypeScript contracts cover synthetic ping and status. Chromium documentation confirms document-targeted messaging and browser-reported popup contexts. [Chromium tabs API](https://developer.chrome.com/docs/extensions/reference/api/tabs#method-sendMessage) · [Chromium runtime API](https://developer.chrome.com/docs/extensions/reference/api/runtime#method-getContexts)

`node --test tests/fixtures/fill-policy.test.mjs packages/types/protocol.test.mjs` exited 0 with six passed, zero failed and zero skipped. This checks the existing approval policy and TypeScript message validation. `git diff --check` exited 0 and seven added local Markdown references resolved. The combined WXT and native fill route has its own pending acceptance checks.

**Next task — Implement the approved M3.3 synthetic fill contract.** Use focused fail-closed checks during implementation. Continue the synthetic save path before the wider regression pass.

## M3.3 — Native synthetic selection and fill

**Status** — The end-to-end synthetic path passed in disposable Edge 159.0.4402.55 and Chrome for Testing 159.0.8154.59 on Windows x64. The installed host and real-data release gates remain open.

The explicit development build uses the approved native port for listing one seeded SQLCipher record, granting one selection and releasing its generated sample. The toolbar popup binds its browser window and lifetime to the current target. The isolated script receives values only after a fresh same-port status check and a fresh exact-document form check. The fixture tab matches a native digest to verify the generated value without emitting it. [Approved contract and test command](NATIVE_IPC.md#approved-m33-synthetic-selection-and-fill)

| Check | Observed result |
| --- | --- |
| Test-first compile and browser setup | The incomplete native fixture failed compilation before the fill module and seed method existed. The earlier browser bundle failed the dedicated native-permission assertion. The initial live browser run exposed the normal loopback permission dialog and Edge's `-1` popup context window ID. The runner now uses the browser's normal consent control, and the worker matches the trusted toolbar's browser-reported window against the focused window. |
| `<transport executable> --browser-fill-checks` and `--shared-vault-checks` | Exit 0 under the approved Windows ACL execution. Focused checks exercised strict frame and response validation, wrong context, cross-port use, stale admission, duplicate release, expiry at handoff, revision changes, and the shared owner's protected root and lease. |
| `cargo test -p native-ipc-fixture -p password-manager-protocol -p native-messaging-probe --offline --locked -- --nocapture` | Exit 0. The Windows transport fixture and all nine Rust protocol and probe tests passed. The existing OpenSSL `LNK4099` warning remains. |
| `node --test tests/fixtures/fill-policy.test.mjs packages/types/protocol.test.mjs apps/browser-extension/native-fixture/protocol.test.mjs` | Exit 0 with 11 passed. Application response ID, operation, shape and byte limits are checked alongside the existing browser approval rules. |
| `pnpm lint`, extension `typecheck`, Cargo format and focused Clippy, WXT builds and artifact checks | Exit 0. Standard and standalone development builds exclude native permission and release. The dedicated build has only the optional loopback grant, has the native enrollment UI, and excludes the bundled sample-fill fallback. |
| `node tests/native-ipc/browser/native-fill.mjs <transport executable> <WXT fixture directory>` | Exit 0 with both browsers. Trusted selection produced exactly two field writes with no submission. Scripted selection, replaced or hidden fields and mismatched submit destination were rejected. Held replies produced no writes after same-document navigation, popup closure, global lock, per-peer revocation, permission withdrawal or owner exit. Revoking Edge left Chrome usable. |

The sample value is generated and held by the disposable native fixture. This verifies the release and DOM delivery boundaries for synthetic data. General stored-password retrieval, signed installation and production trust require their separate reviews.

**Next task — Review the M3.4 synthetic save and update contract.** Preserve explicit confirmation and revision checks, then complete the synthetic save journey before the wider MVP regression pass.

## M3.4 — Manual synthetic save and update review

**Status** — The owner approved the contract. It limits capture to one harness-generated login on the existing loopback fixture, uses two explicit trusted clicks, and requires the shared native owner to distinguish an empty fixture from an exact revision-matched update. [Approved contract](NATIVE_IPC.md#approved-m34-manual-synthetic-save-and-update)

Reviewed the WXT toolbar lifetime, document and form checks, the standalone masked save preview and the native SQLCipher writer. The existing preview only simulates save and update. The `PrimaryVault` editor currently preserves password values during metadata-only edits. The proposal reuses owner admission and transactional revision checks for its narrow synthetic password update. It distinguishes cancellation before write admission from an already committed write whose acknowledgement could be lost. [Threat model](THREAT_MODEL.md)

| Review baseline check | Observed result |
| --- | --- |
| `node --test tests/fixtures/preview-tools.test.mjs tests/fixtures/fill-policy.test.mjs apps/browser-extension/native-fixture/protocol.test.mjs` | Exit 0 with 16 passed. The existing preview, fill context and message limits held. |
| `cargo test -p password-manager-vault-core --lib --offline --locked <filter>` with `an_admitted_write_can_commit_during_lock_without_returning_its_payload` and `credentials_are_durable_and_stale_edits_cannot_overwrite_them` | Both exited 0 with one passed each. An admitted write could commit during lock without returning record data, and stale revisions left the stored record intact. The existing OpenSSL linker warning remains. |
| Documentation checks | `git diff --check` exited 0 and all eight added local Markdown links resolved. |

**Next task — Implement the approved M3.4 manual synthetic save contract.** Test capture and consent, stale writes and cancellation on the disposable Windows browsers. Review the supported submission offer separately after the manual journey works.

## M3.4 — Manual synthetic save and update

**Status** — The manual fixture passed in disposable Edge 159.0.4402.55 and Chrome for Testing 159.0.8154.59 on Windows x64. M3.4 remains open for the separately reviewed submission offer.

The disposable extension captures only the harness-generated pair on the approved loopback login route. Two separate toolbar clicks open a masked review and confirm the exact reviewed form. The native port owns a single-use, expiring review. The shared SQLCipher owner checks admission and the expected row revision under serialized access. It creates one fixture login and updates only its password on later confirmation. An acknowledgement lost after a commit leaves the outcome unknown in the running worker. Reopening the popup can show that state without capturing again. [Approved contract and runner](NATIVE_IPC.md#approved-m34-manual-synthetic-save-and-update)

| Check | Observed result |
| --- | --- |
| `node --test tests/fixtures/*.test.mjs packages/types/protocol.test.mjs apps/browser-extension/native-fixture/protocol.test.mjs` | Exit 0 with 33 passed, zero failed and zero skipped. The new cases cover the fixture marker, allowed values and action-only native response shapes. |
| `cargo test -p native-ipc-fixture -p password-manager-protocol -p native-messaging-probe -p password-manager-vault-core --offline --locked` | Exit 0 with 64 passed, zero failed and one ignored child-process fixture that the parent resilience test invokes. The new SQLCipher tests reopened the updated record, verified its password and preserved metadata, and rejected conflicting fixture identities. The existing OpenSSL `LNK4099` debug-symbol warning remains. |
| `<transport executable> --browser-save-checks` | Exit 0. Native checks covered separate port review states, competing creates and updates, cross-port and wrong-action tokens, cancellation, duplicate confirmation, expiry, a changed owner admission, disconnect before a write and disconnect after commit. Each stale write preserved the winning record and revision. |
| `pnpm lint`, extension `typecheck`, `cargo fmt --all -- --check`, and focused Clippy with `-D warnings` | Exit 0. Clippy initially rejected the enlarged adapter request enum. Boxing the parsed application request resolved the lint, and the nine transport and protocol tests passed again after the change. |
| Production, standalone development and opt-in native development WXT artifacts | The WXT builds and manifest checks passed. Production and standalone development contain no native messaging permission, enrollment page or native save operation. The opt-in bundle has the existing optional loopback grant and the native save route. |
| `node tests/native-ipc/browser/native-save.mjs <transport executable> <WXT fixture directory>` | Exit 0 in both browsers. Trusted Save created revision 1, trusted Update advanced the same record to revision 2, and native fill matched the result without submission. The test rejected scripted clicks, non-fixture values, changed reviewed values, hidden controls and an off-origin form destination. Dismissal and Never preserved the stored state. Pre-admission navigation, popup closure, lock, peer revocation, permission withdrawal and extension reload left the relevant revision unchanged. Popup closure after commit retained revision 3, and reopening showed an unknown outcome without retry. Revision 3 survived an owner restart. Review text and extension storage checks passed. |
| `node tests/native-ipc/browser/native-fill.mjs <transport executable> <WXT fixture directory>` and native `--browser-fill-checks` and `--shared-vault-checks` | Exit 0 on the completed Edge and Chrome for Testing run and both native checks. An initial browser regression attempt timed out while waiting on a browser or process event. The unchanged rerun completed with both browsers. |
| Documentation and diff checks | All ten added local documentation links resolved. `git diff --check` exited 0. |

The native race check prepares competing writes against two separate port review states before admitting either write. The toolbar journey exercises the two browsers in sequence because the review depends on a single currently focused browser window. Real-data use and submission-triggered offers retain separate security approval gates.

**Next task — Review the supported M3.4 submission offer.** Establish the supported submission event, trust boundary and invalidation behavior for the disposable fixture before implementing the offer. M3.5 follows that slice.

## M3.4 — Submission offer review and UI polish

**Status** — The owner approved the fixture submission trigger and trust boundary. The fixture gesture can show a value-free toolbar hint. The user still chooses to review the current synthetic form and explicitly confirms Save or Update. The approved design reuses the existing manual capture and native commit path. [Submission offer review](NATIVE_IPC.md#approved-m34-submission-triggered-save-offer)

The manual save review now sits near the top of the toolbar popup. It has distinct Save and Update headings, a clearer site and masked account block, and separate emphasis for confirmation, dismissal and the site preference. The inline launcher uses the same green palette. The desktop uses a tinted results pane and highlights the record open in the editor. The UI pass preserves the manual capture and commit checks. [Design direction](../DESIGN.md)

| Check | Observed result |
| --- | --- |
| `node --test tests/fixtures/*.test.mjs packages/types/protocol.test.mjs apps/browser-extension/native-fixture/protocol.test.mjs` | Exit 0 with 33 passed, zero failed and zero skipped. |
| `pnpm lint`, desktop and extension typecheck, desktop Vite build and all three WXT build modes | Exit 0. The production and standalone extension artifacts still exclude the native permission, enrollment page and save operations. |
| `node tests/e2e/desktop-preview.mjs` | Exit 0. Covered focus on open and lock, search and record selection, a 360px viewport and exclusion of preview content from the production desktop build. A dark synthetic preview was also inspected at 1024px. |
| Disposable Edge toolbar rendering | The 336px light review and 265px dark content layout were inspected. The dark layout had no horizontal overflow. Review focused its heading, Tab moved to Save, and opening the review caused zero native writes. |
| `node tests/native-ipc/browser/native-save.mjs <transport executable> <WXT fixture directory>` | Exit 0 in Edge and Chrome for Testing. Verified manual Save and Update, dismissal, Never, changed-value rejection, cancellation before admission, unknown outcome after a lost acknowledgement and persistence after restart. |

**Next task — Implement the approved M3.4 submission offer.** Verify the two-browser submission journey with disposable fixtures. M3.5 follows this slice.

## M3.4 — Fixture sign-in submission offer

**Status** — The focused submission journey passed in disposable Edge and Chrome for Testing on Windows. The broader integration regression remains pending.

A mouse or keyboard activation of the fixture sign-in button can produce a value-free toolbar hint. **Review current login** opens the existing masked review. Confirming **Save** or **Update** is the only path to the revision-checked write. The hint never reads field values and expires with its original document and live connection. The website launcher continues to open the trusted picker. [Approved contract](NATIVE_IPC.md#approved-m34-submission-triggered-save-offer)

| Check | Observed result |
| --- | --- |
| First Edge run using the previous WXT bundle | Exit 1 waiting for the new toolbar offer, as expected. |
| Focused Edge submission and save using the updated WXT bundle | Exit 0. The toolbar offer appeared, opening the review preserved the empty vault, and explicit confirmation created one record. |
| `node tests/native-ipc/browser/native-offer.mjs <transport executable> <WXT fixture directory>` | Exit 0. Edge mouse submission led to a create, and Chrome keyboard submission led to an update. The badge and masked review left the count and revision unchanged. Scripted confirmation and submission were denied, form replacement cleared the offer, and the same record survived owner restart at revision 2. Review also checked extension storage and the masked popup text. |
| `node --test tests/fixtures/*.test.mjs packages/types/protocol.test.mjs apps/browser-extension/native-fixture/protocol.test.mjs` | Exit 0 with 33 passed and zero failures or skips. |
| Extension typecheck, WXT build modes, `pnpm lint` and artifact isolation | Exit 0. The production and standalone development artifacts excluded the submission offer and native messaging permission. The dedicated native fixture artifact included the submission route. |

Edge reports a temporary no-focused-window event while creating its native toolbar popup. The worker keeps only the nonsecret hint briefly while it verifies the popup in the original window. It still immediately invalidates existing credential work. The popup waits for the submission status check before its fill preparation uses the same native connection. A code review also found startup badge cleanup needed to settle every tab operation before displaying a new indicator.

The requested sign-in-field coverage now has a separate review note. The current optional grant remains limited to the disposable loopback fixture. Identifier-first and multi-step pages, per-site grants, and any inline account metadata require separate coverage and trust review. [Sign-in field picker coverage](NATIVE_IPC.md#sign-in-field-picker-coverage-review)

The attempted combined manual and submission regression timed out on a manual review that returned denied. The new submission runner uses its own isolated journey so its result does not depend on that manual test sequence. Offer-specific expiry, frame, navigation, permission withdrawal and worker restart remain to be verified in the wider regression. M3.5 installation work follows the M3.4 regression gate.

## M3.5 — Windows development build preparation

The owner requested feature implementation first and a combined testing and bug-fix pass afterward. Build preparation can advance independently of installed-host integration. Added an opt-in per-user installer configuration with its own development identity and a separate staging command for the existing disposable browser fixture. The ordinary desktop build retains its original configuration. [Windows development setup](WINDOWS_DEV.md)

| Build check | Observed result |
| --- | --- |
| `powershell -NoProfile -File scripts/build-windows-fixture.ps1` from an x64 Visual Studio developer shell | Exit 0 with the existing offline Cargo cache and an installed pnpm. Produced a fresh package containing the fixture executable, matching unpacked extension and `fixture.json`. The staged manifest check passed. Cargo emitted the existing OpenSSL `LNK4099` warning. |
| `pnpm build:windows-dev-installer` from an x64 Visual Studio developer shell | Exit 0. Produced `target/release/bundle/nsis/Password Manager Fixture Desktop_0.0.1_x64-setup.exe` (3.78 MiB). Tauri downloaded and hash-checked its versioned NSIS and helper archives in its local bundling cache. No installer was run. |
| PowerShell parsing and `pnpm lint` | Exit 0. The staging script parsed and Biome checked 58 files. |

The working session did not run browser flows or install a package. Persistent native host registration, installed vault ownership and the previously recorded browser regression remain gated.

## M3.5 — Interactive development demo and connection review

Added `pnpm demo:windows-fixture <staged package>` to open the approved disposable setup interactively. It resolves the generated package, reuses the fixture's temporary registration and enrollment, and presents an invented login for the developer to submit and review. It uses its own short-lived vault. The packaged desktop and the demo fixture still have separate owners. [Development demo instructions](WINDOWS_DEV.md#interactive-browser-demo)

`node --check scripts/demo-windows-fixture.mjs`, `node --check tests/native-ipc/browser/native-wxt.mjs`, `pnpm lint` and `git diff --check` exited 0. Biome checked 59 files. Browser launch and interaction remain part of the deferred verification pass.

The review now has two specific decision points. An identifier-only synthetic page can exercise field-side launcher placement and trusted popup navigation before any broader site rollout. The installed-host work first needs proof of the application-specific Windows principal and live connection in both browsers using fixed synthetic status responses. Connecting that channel to the vault requires a separate approval. [Proposed picker and installed identity gates](NATIVE_IPC.md#sign-in-field-picker-coverage-review)

## M3.5 — Email-first fixture launcher

**Status** — The owner approved the identifier-first fixture. Implemented the field-side launcher on `/identifier` under the existing loopback grant. One visible, editable username field qualifies. The launcher rechecks the field on activation, and the background verifies the current top-level document before opening the toolbar. The toolbar shows the fixture origin and password-step guidance. Continue opens `/login` without carrying the email. The existing login route is the credential-bearing step. [Approved launcher](NATIVE_IPC.md#approved-identifier-first-launcher-slice)

| Check | Observed result |
| --- | --- |
| `pnpm lint` and `pnpm --filter browser-extension typecheck` | Exit 0. Biome checked 59 files. Typecheck also verified the registered content script shape used to update existing fixture registrations. |
| Production and standalone development WXT builds | Exit 0. The identifier guidance was present in the development artifact and absent from the production artifact. The development optional host grant remained exactly `http://127.0.0.1:4174/*` and incognito access remained disabled. |
| `powershell -NoProfile -File scripts/build-windows-fixture.ps1` | Exit 0. The native fixture package built and passed its manifest and generated host checks. |

Browser interaction, keyboard checks and the ambiguous-field and navigation cases remain queued for the combined verification pass. Installed host identity evidence and real-site permission review remain separate gates. [Development instructions](WINDOWS_DEV.md#interactive-browser-demo) · [Installed vault connection gate](NATIVE_IPC.md#installed-vault-connection-decision-gate)

## M3.5 — Unpackaged native host identity baseline

**Status** — The owner approved the launch observation. The existing development launch produced a live harmless probe in both disposable browsers. Neither process carried package identity or an AppContainer token. This is launch evidence for the unpackaged build. Installed adapter authentication and the vault connection remain gated. [Baseline scope](NATIVE_IPC.md#unpackaged-native-launch-baseline)

| Check | Observed result |
| --- | --- |
| `cargo build -p native-messaging-probe --offline --locked` | Exit 0 using the existing MSVC and Cargo cache. The observation lives in the development probe. |
| `node tests/native-messaging/observe-launch.mjs` | Exit 0. Edge 159.0.4402.55 and Chrome for Testing 159.0.8154.59 each returned a fixed ping while a second process confirmed the expected live executable. Both reported `{"package_identity":false,"app_container":false}`. Each run used a disposable profile and temporary host registration. |
| `cargo fmt -p native-messaging-probe -- --check`, `pnpm lint` and `git diff --check` | Exit 0. Biome checked 60 files. |

**Next gate** — Select and review a packaged or isolated Windows launch candidate. Prove its application-specific principal and live-channel binding in the intended installed Chrome and Edge configuration before allowing access to the vault. Broad browser regression remains deferred.

## M3.5 — AppContainer package candidate

**Status** — Selected a separate MSIX AppContainer package with one console execution alias for the existing synthetic probe. The unsigned package built and passed inspection. Signing, installation and browser activation remain pending. [Candidate and runtime evidence requirements](NATIVE_IPC.md#appcontainer-package-candidate)

| Check | Observed result |
| --- | --- |
| Initial MakeAppx package attempt | Exit 1. The manifest validator required the console alias application to declare multiple-instance support. Added the manifest flag and kept semantic validation enabled. |
| `node scripts/build-native-probe-msix.mjs <MakeAppx.exe>` with SDK tool 10.0.26100.9457 | Exit 0. Produced `PasswordManager.NativeProbe.msix` in a new local output directory. Node runs the packaging entry point under the workstation's existing PowerShell policy. |
| Archive inspection | Exit 0. Confirmed the AppContainer declaration, exact console alias, empty capability set, unsigned state and packaged executable SHA-256 equality with the local probe. |
| `pnpm lint`, Node syntax and `git diff --check` | Exit 0. Biome checked 61 files. |

The next approval covers signing and installing only the synthetic probe inside a disposable Windows environment. The next evidence is an actual alias launch with a fixed native messaging reply and the expected live package principal in both installed browsers. The desktop vault stays outside this proof.

## M3.5 — Signed browser launch preparation

**Status** — The signed launch requires a disposable Windows guest. The available workstation reports Home Single Language (`CoreSingleLanguage`, build 26300). The local check found zero Windows Sandbox executables and zero VM commands among Hyper-V, VirtualBox, VMware and QEMU. Microsoft lists Windows Home as unsupported for Windows Sandbox. The probe remains unsigned and the workstation certificate stores and browser registration were untouched. [Sandbox edition support](https://learn.microsoft.com/en-us/windows/security/application-security/application-isolation/windows-sandbox/#windows-edition-and-licensing-requirements)

The read-only observer now has an installed-launch mode requiring the exact installed image, package family and matching AppContainer SID on the live process. It waits for exit on the same query and synchronization handle. Review moved per-user installation into the browser account and tightened the runbook's check for premature exit. [Signed probe runbook](WINDOWS_DEV.md#verify-the-signed-probe-in-disposable-windows)

| Check | Observed result |
| --- | --- |
| `cargo test -p native-messaging-probe --offline --locked --test installed_observation` before the observer change | Exit 101. The loose image was accepted because the diagnostic mode was missing. |
| `cargo test -p native-messaging-probe --offline --locked` after the change | Exit 0. Two protocol tests and one live process test passed. The new test rejects the loose executable even with the expected image path. |
| `cargo build -p native-messaging-probe --offline --locked` and the MakeAppx build | Exit 0. SDK tool 10.0.26100.9457 created the unsigned package. Inspection confirmed the expected AppContainer alias, no capabilities, no signature entry, and an executable matching the loose build by SHA-256. |
| `cargo fmt -p native-messaging-probe -- --check`, `pnpm lint`, `git diff --check`, and runbook PowerShell parsing | Exit 0. Biome checked 61 files. The parser accepted all three PowerShell blocks without executing the guest operations. |

**Next gate** — Use a disposable guest with installed Chrome Stable and Edge. Verify the signed alias launches the probe in both browsers, receives `pong`, presents the expected Windows identity, and exits on disconnect. The positive identity path remains unverified. Vault IPC design follows the signed browser evidence and requires its own review.

## M3.5 — Local Windows guest bring-up

The owner approved installing VirtualBox for the synthetic signed launch. The Oracle base installer matched the published SHA-256 and validated as signed by Oracle America. The base application installed with MSI exit 0 and reported `7.2.22r175245`. [Oracle download and checksums](https://www.oracle.com/virtualization/technologies/vm/downloads/virtualbox-downloads.html)

The disposable guest uses a dedicated dynamic virtual disk, 4 GiB RAM, three vCPUs, UEFI Secure Boot and virtual TPM 2.0. It powered on headlessly with all eight virtual network adapters disabled. Shared clipboard and drag-and-drop were disabled. The read-only virtual optical drive opened successfully with the synthetic probe, observer, Microsoft SDK SignTool and the signature-verified offline Chrome Stable installer.

The official Windows 11 Enterprise evaluation ISO downloaded completely, measured 8,225,329,152 bytes and had SHA-256 `BC3F24086EBADC94489066B5AD78089E2CF5C3491E90E790BB81A2B199C10E38`. On the initial two-vCPU run the guest stalled at EFI `DXE_AP` before creating a framebuffer. Three vCPUs reached the Windows installation media boot prompt. [Microsoft evaluation media](https://www.microsoft.com/en-us/evalcenter/download-windows-11-enterprise) · [VirtualBox two-vCPU firmware issue](https://github.com/VirtualBox/virtualbox/issues/799)

Windows Setup installed Enterprise Evaluation 26H2 build 26300.9457 on the guest's 76 GiB virtual disk. Its initial restart stalled after disk writes stopped. The VM booted from its virtual disk after a guest-only power cycle and finished first-run setup using Windows' offline local-account flow. Captured the `Clean offline Windows guest` snapshot before signing the synthetic probe. The offline evaluation displayed a license-expired watermark and powered off once before first-run setup was complete. Starting the guest again reached the setup screens.

| Signed launch check | Observed result |
| --- | --- |
| Guest-local signing and installation | SignTool reported successful SHA-256 signing and verification. `Add-AppxPackage` succeeded in the browser account, and both exact-origin HKCU fixture registrations reported success. |
| Installed Chrome Stable 159.0.8154.59 | The fixture extension loaded. The `runtime.connectNative` port disconnected with `Error when communicating with the native messaging host.` before returning `pong`. |
| Installed Edge 152.0.4191.66, bundled with the evaluation image | The same error appeared before `pong`. |
| Installed Edge Stable 159.0.4402.55, updated offline | Windows Installer recorded status 0 and `edge://version` confirmed the running build. The same native messaging error appeared before `pong`. |
| Windows AppModel Runtime events | Event 201 recorded the creation of the signed package's probe process for all three attempts (guest local times 19:13:31, 19:17:45 and 19:31:04). The log also showed AppX container creation and teardown for the last launch. These events establish activation. The browsers returned no PID or reply, so the live AppContainer SID, standard-stream exchange and intentional disconnect behavior remain unverified. |

Guest shutdown and snapshot restore both exited 0. VirtualBox reports the VM saved at `Clean offline Windows guest`, before guest signing, browser fixture registration, and the test browser installations.

The [runtime diagnosis below](#m35--signed-launch-runtime-diagnosis) resolved this launch failure.

## M3.5 — Signed launch runtime diagnosis

**Status** — The signed synthetic launch gate passed on the offline Windows 11 guest after installing Microsoft's x64 Visual C++ v14 Redistributable. The guest runbook now lists the runtime for this MSVC build of the probe. [Guest prerequisites](WINDOWS_DEV.md#verify-the-signed-probe-in-disposable-windows)

| Check | Observed result |
| --- | --- |
| Redirected `ping` before runtime installation | The identical loose executable and signed execution alias both started, produced zero stdout bytes, and exited with `-1073741515` (`0xC0000135`, `STATUS_DLL_NOT_FOUND`). |
| `dumpbin /dependents` on the packaged executable and guest file check | The executable imports `VCRUNTIME140.dll`. `dir %SystemRoot%\System32\vcruntime140.dll` reported `File Not Found` inside the guest. |
| Redirected `ping` after runtime installation | Microsoft's signed x64 redistributable was version 14.52.37025.0. The same installed alias returned a valid `pong` over redirected streams and exited 0. |
| Chrome Stable 159.0.8154.59 | Normal native messaging returned `pong`. The independent observer reported `{"package_identity":true,"app_container":true}` on the live process and exited 0 after the operator disconnected. |
| Edge Stable 159.0.4402.55 | After an offline update, normal native messaging returned `pong`. The independent observer reported the same identity result and exited 0 after the operator disconnected. The bundled Edge 152.0.4191.66 also passed those checks with the runtime installed. |
| Guest cleanup | Snapshot restore exited 0. VirtualBox reports the VM saved at `Clean offline Windows guest` with networking, clipboard sharing, and drag-and-drop disabled. |

**Next gate** — Review the installed adapter's authenticated channel to the single Rust vault owner. The design review covers binding the verified process principal to the live connection, revocation, and restart. [Installed vault connection gate](NATIVE_IPC.md#installed-vault-connection-decision-gate)

## M3.5 — Retire stale extension status replies

The synthetic extension worker rechecks the current connection, approval and lifetime after awaiting native status. The Node test drives the actual worker with simulated browser events. Explicit TypeScript imports and constructor fields allow Node 26 to load it directly.

| Check | Result |
| --- | --- |
| `node --test tests/fixtures/native-status.test.mjs` | Before the guard, 1 failed with closed followed by unlocked. Afterward, 1 passed. A live request still returned unlocked. |
| `pnpm.cmd test` and `node --test apps/browser-extension/native-fixture/protocol.test.mjs` | 27 and 7 passed respectively, zero failed or skipped. |
| `pnpm.cmd lint` and `pnpm.cmd typecheck` | 62 files checked with no fixes. All three workspace type checks passed. |
| `pnpm.cmd --filter browser-extension build` and Node WXT `build({mode:'development', browser, manifestVersion:3, outDir})` with a fresh fixture host | Default Chrome build and isolated Chrome and Edge development builds exited 0. No browser or VM run in this slice. |

**Next** — Human review of the [installed status experiment](NATIVE_IPC.md#proposed-m35-installed-status-experiment). Installed authentication and live desktop vault status remain open. No trust, permission or registration changes.

## M3.5 — Installed synthetic status over an authenticated pipe

**Verified in the disposable guest only.** The owner approved the [isolated status experiment](NATIVE_IPC.md#proposed-m35-installed-status-experiment). Two instances of the capability-free signed development package checked each other's process and token over the same local pipe used for mutual TLS. The owner always reports locked. There is no vault dependency, credential operation or durable enrollment. [Reproduction steps](WINDOWS_DEV.md#verify-the-installed-status-experiment)

| Check | Observed result |
| --- | --- |
| Unpackaged role regression | Before dispatch was added, the targeted `installed_pipe_roles` test exited 101 on the unknown owner role. After implementation, both diagnostic roles and both status roles refused unpackaged launch without stdout in the opt-in build. |
| `cargo test --locked --offline -p native-messaging-probe --features installed-status` | Exit 0, 5 unit and 2 process tests passed. Includes rejection of malformed requests, certificate and approval checks and interrupted pending writes. |
| `cargo test -p native-messaging-probe --offline --locked` | Exit 0, 5 unit and 2 process tests passed in the default build. |
| `cargo test --offline --locked -p native-ipc-fixture --test transport` | An intermediate compile failed with E0599 after extraction. Restored the async write trait import. Final exit 0 with the existing missing OpenSSL debug-symbol warning. Pipe collision, EOF, synthetic traffic, bad peers, timeout, revocation and restart scenarios passed. |
| `cargo build -p native-messaging-probe --features installed-status --offline --locked` and `node scripts/build-native-probe-msix.mjs` with SDK 10.0.26100.0 MakeAppx | Exit 0. Guest-only signing and verification succeeded. The first live probe failed with access denied at image canonicalization. The package-directory comparison passed independently on both ends. |
| `node scripts/build-status-extension.mjs` | Exit 0. The generated ID matched the test manifest. All four generated files matched the manually assembled guest fixture after JSON parsing or whitespace and line-ending normalization. |
| Windows 11 26H2 build 26300.9457, Chrome 159.0.8154.59 and Edge 159.0.4402.55 | Both denied status before approval. After comparing all four public fingerprints and approving both displays, each reported fixed locked status. Edge also returned pong. Owner cancellation closed each port and cleared its controls. A new port in each browser denied status and closed on expiry. |
| Signed package update | With the same binary and manifest version changed from 0.0.1.0 to 0.0.2.0, both roles reported PermissionDenied for unexpected package identity or version. Chrome and Edge both reported the host unavailable and returned no status. |
| Guest cleanup | Guest shutdown and VirtualBox snapshot restore exited 0. Saved at Clean offline Windows guest with network, shared clipboard and drag-and-drop disabled. |
| `pnpm.cmd test`, `pnpm.cmd lint`, targeted `rustfmt --check --edition 2024` and `git diff --check` | 27 tests passed with no failures or skips. Biome checked 63 files. Formatting and whitespace checks passed. |

Review found that requests could queue during approval and that revocation could race a pending write. Admission is checked at input and each write poll is serialized with revocation. The default diagnostic retains its original launch protocol. Interrupted publication was tested deterministically in Rust. The wrong-certificate tests used the transport harness. Neither race injection nor a substituted TLS endpoint was exercised inside the installed browsers.

**Next M3.5 gate** — Review the single Rust vault owner, trusted approval experience and Windows lock lifecycle before using live synthetic vault state. Require separate decisions about browser provenance, durable revocation, update and rollback. The broader M3.4 regression, P0 coverage, independent security review and human release authorization remain open.

## M3.5 Windows owner compatibility · 2026-12-17

Acceptance requires the signed AppContainer to resolve package-local storage, pass the unchanged protected-directory checks and acquire one empty exclusive owner before testing a live sample. Independently, the desktop watcher must reject stale status after lock, suspend and destruction.

- `cargo test -p desktop --features custom-protocol --offline --locked` initially returned 101 in the restricted shell with two temporary directory failures. The authorized rerun passed 8 tests with 1 WebView2 test ignored. A registered hidden window received synthetic messages, including a foreign session and overlapping lock and suspend. Pending admissions stayed invalid after re-unlock. Physical sleep and OS session switching remain untested.
- `cargo test -p native-messaging-probe --features owner-compatibility --offline --locked` passed 6 unit and 2 integration tests. Before dispatch was implemented, the unpackaged launch test failed because the unknown command was accepted. It now exits unsuccessfully without a reply. The path test rejects foreign, relative and nested destinations.
- `cargo tree -p native-messaging-probe --features installed-status --offline --locked` excluded vault-core. Targeted rustfmt checks passed. The first WinRT build lacked cached modules. The final probe uses the existing windows-sys bindings. MSVC reported missing debug symbols (LNK4099).
- The [storage check](NATIVE_IPC.md#reproduce-the-storage-prerequisite) built and packaged successfully. The initial signed guest launch exited 1 at folder lookup. With COM initialized the lookup returned `0x80070003` even though the guest account could see the package cache directory.
- With `KF_FLAG_CREATE` and forced package redirection, signing and signature verification succeeded in the restored guest. The installed alias `password-manager-native-probe-fixture.exe --check-vault-owner` exited 1 with `unrecognized package storage boundary`. The returned path failed the absolute, traversal-free package location check. No path was logged. Execution stopped before `ProtectedVaultDirectory`, lease acquisition or SQLCipher. This result does not establish whether the sandbox can satisfy the vault ACL requirements.

- Guest input stalled twice during media attachment. Restoring the disposable snapshot and waiting for Windows to resume resolved it. Final guest shutdown and snapshot restore exited 0. The VM is saved at Clean offline Windows guest with networking, clipboard and drag-and-drop disabled. `git diff --check` passed.

**Next M3.5 task** — Resolve the package's canonical LocalState directory through a supported package API such as WinRT ApplicationData.LocalFolder once the required bindings are available. Retain the package guard and test in a clean offline guest. Review any change to storage trust or owner placement before implementation. Live status, browser approval, packaged lifecycle handling and production release remain blocked.
