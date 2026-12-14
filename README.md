# Local-first password manager

A planned Proton Pass-inspired, local-only vault and browser autofill ecosystem. The development extension detects synthetic forms and can fill a sample login after explicit approval in its toolbar popup. The popup also previews password generation and sample save and update flows.

## Start development

Open a terminal at the repository root with Node 26.x and pnpm 11.28.13 on PATH. For the Windows desktop build, use the MSVC Rust toolchain pinned in `rust-toolchain.toml`, Visual Studio Build Tools with Desktop development with C++, a Windows SDK and the WebView2 runtime. The bundled SQLCipher build also needs native Windows Perl. Set `OPENSSL_SRC_PERL` to its full executable path if it is unavailable on PATH.

Install the locked JavaScript dependencies and run the foundation checks:

```powershell
pnpm install --frozen-lockfile --ignore-scripts
pnpm lint
pnpm typecheck
pnpm test
pnpm --filter browser-extension build
```

- Run `pnpm dev:fixtures` and open `http://127.0.0.1:4174/identifier`, `/login`, or `/signup` on that host. Use an isolated test browser profile and invented inputs. The email step's Continue link opens the login fixture without carrying the input. The pages block form submission.
- In a **new, dedicated test profile** in Chrome or Edge, open the Extensions page, enable Developer mode and choose **Load unpacked**. Select `apps/browser-extension/.output/chrome-mv3` after building. Its toolbar popup identifies the development build. The scaffold needs no site permissions.
- To try synthetic site access, run `pnpm --filter browser-extension build --mode development` and load `apps/browser-extension/.output/chrome-mv3-dev` in the dedicated test profile. Enable access in the toolbar popup, reload `/login` and use the key icon beside the password field. Choose **Fill sample login** in the popup. Disable access to revoke the test grant. Unblocking returns the site to its disabled state.
- On `/identifier`, the field-side launcher opens the trusted toolbar with the verified fixture site and directions to continue to the password step. Open the launcher again on `/login` to use the existing sample login flow.
- Use **Options** in the development popup to simulate a locked vault or unavailable desktop host. On an enabled fixture, **Review sample save** previews confirmation using the bundled account. Sample saves and generated passwords are cleared when the popup closes.
- After building the development extension, run `pnpm test:e2e` on Windows for the synthetic browser suite in a disposable Edge profile. Leave fixture ports 4174 and 4175 free, and approve loopback access in the disposable window. To use installed Chrome, run `pnpm test:e2e --chrome`, then enable **Developer mode** and select **Load unpacked** for `apps/browser-extension/.output/chrome-mv3-dev` in the disposable Chrome window. Approve the same loopback grant there.
- Run `pnpm dev:desktop` to open the synthetic desktop preview. Use `node tests/e2e/desktop-preview.mjs` on Windows to exercise the same preview in a disposable headless Edge profile. `pnpm --filter desktop build` builds the web assets, and the root `pnpm build` builds the extension and native executable without packaging an installer.
- After `pnpm build`, `target/release/desktop.exe` opens the synthetic Windows onboarding flow. It creates an encrypted sample vault with a public, built-in passphrase. Use sample data only.
- To prepare the optional per-user desktop installer or stage a matching native adapter and browser extension, follow the [Windows development setup](docs/WINDOWS_DEV.md).
- From an x64 Visual Studio developer shell, run `cargo test -p desktop --features custom-protocol --locked -- --include-ignored` after the web asset build to check the bundled command boundary and sample vault flow. The WebView2 check opens a hidden window with a fresh profile and disposable Windows vault directory.
- Run `cargo test -p sqlcipher-probe --locked -- --nocapture` from an x64 Visual Studio developer shell to verify SQLCipher with synthetic data. The vendored OpenSSL build needs native Windows Perl on PATH. Set `OPENSSL_SRC_PERL` to its full executable path when necessary.
- On Windows, run `cargo build -p native-messaging-probe --locked` followed by `node tests/native-messaging/edge-smoke.mjs` for the synthetic Edge native-messaging check. The check temporarily registers a randomly named host under the current user and creates a fresh test profile. It verifies the extension allowlist and removes the registration and profile when it exits.

See [the progress record](docs/PROGRESS.md) for local verification and outstanding Windows prerequisites.

## Documents

- `AGENTS.md`: repository-wide agent instructions and security/workflow rules.
- `IMPLEMENTATION.md`: complete technical contract, roadmap, phase gates and plugin strategy.
- `PRODUCT.md`: concise product/UX goals; `DESIGN.md`: initial UI direction.
- `START_CODEX.md`: first-session prompt and setup workflow.
- [Architecture decisions](docs/DECISIONS.md) and [threat model](docs/THREAT_MODEL.md) document the planned security boundaries and review gates.

## Security status

Synthetic credentials and controlled test fixtures only until independent review and explicit release approval. Do not import real passwords or store vaults in this repository. No secrets in commits, agent prompts or external indexing. The proposed commands in the implementation plan become runnable as milestones add scripts. Never disable security to make them work.
