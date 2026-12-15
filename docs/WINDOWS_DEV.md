# Windows development setup

The desktop installer and disposable browser fixture use synthetic data. They build separately. The installed fixture desktop has its own sample vault. The browser fixture starts a separate native owner through the existing harness.

## Desktop installer

From an x64 Visual Studio developer shell with the locked dependencies available, run:

```powershell
pnpm build:windows-dev-installer
```

The default output directory is `target/release/bundle/nsis`. This command selects the fixture installer configuration. It uses an isolated application identifier, current-user installation, and WebView2 already installed on the target Windows machine. Building the installer needs the Tauri NSIS tooling. Tauri can locate a local installation through `NSIS_PATH` or the developer shell's `PATH`. [Tauri Windows installers](https://v2.tauri.app/distribute/windows-installer/) · [Installer configuration](https://v2.tauri.app/reference/config/#webviewinstallmode)

Use the installer in a disposable Windows environment. The application resolves a separate sample vault named `dev.localfirst.passwordmanager.fixture-desktop.vault-fixtures` in the current user's local application data. Preserve that directory when removing the development installation. The ordinary workspace build keeps its existing identity and loose executable output.

## Browser fixture staging

From the same developer shell, run:

```powershell
powershell -NoProfile -File scripts/build-windows-fixture.ps1
```

The script compiles the locked native fixture without running it, builds the matching development extension, and stages both under a new `.output/windows-fixture-<id>` directory. It prints the directory after checking the extension manifest and generated host name. The folder contains `fixture.json`, `transport.exe`, and the unpacked `extension` directory.

## Interactive browser demo

Open the staged package from an interactive terminal:

```powershell
$package = 'D:\path\to\Password-Manager\.output\windows-fixture-<id>'
pnpm demo:windows-fixture $package
```

The demo opens a fresh Edge profile, runs the existing fixture enrollment, and prepopulates a generated login in the local sign-in form. Choose **Sign in**, open the extension toolbar, then choose **Review current login** and **Save**. To try both browsers, configure `PASSWORD_MANAGER_CHROME_FOR_TESTING` as described below and add `--both`. The second browser receives a different sample password for the same synthetic account, so reviewing it after the first save offers **Update**.

To try the email-first launcher, open `http://127.0.0.1:4174/identifier` in a separate tab in that disposable profile. Use the key icon beside the email field to open the toolbar guidance. The Continue link opens a new login document without transferring the email. [Identifier-first fixture contract](NATIVE_IPC.md#approved-identifier-first-launcher-slice)

Press Enter or Ctrl+C in the terminal to close the demo. The terminal prompt also expires after 90 seconds. The runner owns the browser profile, host registration and disposable vault for the session. Each new session starts with a fresh fixture vault.

## Browser verification

When ready for browser verification, use the staged files from the repository root:

```powershell
$fixture = Get-Content -LiteralPath (Join-Path $package 'fixture.json') -Raw | ConvertFrom-Json
$env:PASSWORD_MANAGER_NATIVE_FIXTURE_HOST = $fixture.hostName
node tests/native-ipc/browser/native-offer.mjs (Join-Path $package $fixture.transport) (Join-Path $package $fixture.extension) --edge-only
```

Set `$package` to the absolute staging directory printed by the build. For the two-browser path, set `PASSWORD_MANAGER_CHROME_FOR_TESTING` to the absolute path of Chrome for Testing and omit `--edge-only`. The harness creates its own profiles, registers the generated name for those extension origins, and removes its registrations when it exits. Registration uses the browser's native messaging allowlist. [Disposable host contract](NATIVE_IPC.md#approved-two-browser-synthetic-owner-fixture) · [Chrome host manifest](https://developer.chrome.com/docs/extensions/develop/concepts/native-messaging#native_messaging_host) · [Edge host registration](https://learn.microsoft.com/en-us/microsoft-edge/extensions/developer-guide/native-messaging#native-messaging-host-location)

## Native host identity baseline

Use the development probe to measure the unpackaged browser launch separately from the vault fixture. Configure Chrome for Testing as above for both browsers, or append `--edge-only` to measure Edge.

```powershell
cargo build -p native-messaging-probe --offline --locked
node tests/native-messaging/observe-launch.mjs
```

The runner emits only package identity and AppContainer presence for the expected live probe executable. Results describe the measured launch and do not authorize any vault operations. [Measured baseline](NATIVE_IPC.md#unpackaged-native-launch-baseline)

## Build the unsigned AppContainer probe

Use an x64 Visual Studio developer shell with the Windows SDK's `MakeAppx.exe`. Build the probe in the repository's default Cargo target directory, then package it:

```powershell
cargo build -p native-messaging-probe --offline --locked
node scripts/build-native-probe-msix.mjs
```

The script also accepts the absolute path to an installed `MakeAppx.exe`. It prints the path of the unsigned `PasswordManager.NativeProbe.msix` in an isolated `.output/native-probe-msix-*` directory. The archive contains the fixed-response probe, manifest, and logo renditions from the existing desktop icon. A signed installation and actual browser launch are separate from this build. [AppContainer candidate](NATIVE_IPC.md#appcontainer-package-candidate) · [MakeAppx](https://learn.microsoft.com/en-us/windows/msix/package/create-app-package-with-makeappx-tool)
