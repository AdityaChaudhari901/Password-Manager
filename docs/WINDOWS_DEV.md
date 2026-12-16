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

## Verify the signed probe in disposable Windows

Start with a disposable x64 Windows guest on build 26100 or later with installed Chrome Stable, Edge, and the Windows SDK SignTool. Take a clean snapshot before starting if the guest supports snapshots. Use fresh browser profiles without signing in. Copy the current unsigned MSIX and the matching loose `native-messaging-probe.exe` from the build machine. Keep the guest offline during the proof. If using Windows Sandbox on a supported edition, use a read-only input folder with networking and clipboard redirection disabled. [Windows Sandbox configuration](https://learn.microsoft.com/en-us/windows/security/application-security/application-isolation/windows-sandbox/windows-sandbox-configure-using-wsb-file)

Install the supported x64 Visual C++ v14 Redistributable in the guest before testing the MSVC build of the probe. Stage Microsoft's signed offline installer with the guest tools, and use a version at least as recent as the MSVC build tools. On a fresh guest, the missing `VCRUNTIME140.dll` caused Windows to exit with `0xC0000135` before the probe could read its request. The browser reported a generic native messaging communication error. [Microsoft runtime downloads](https://learn.microsoft.com/en-us/cpp/windows/latest-supported-vc-redist/) · [Guest diagnosis](PROGRESS.md#m35--signed-launch-runtime-diagnosis)

### Sign and install inside the guest

Work from a writable guest folder containing the two files. In an elevated PowerShell in the guest, set `$signTool` to the installed SDK executable. Confirm that this shell runs inside the disposable guest before creating or trusting a certificate. Use a short-lived, non-exportable signing key in the guest signing account and trust only its public certificate in the guest's Trusted People store. [Development signing](https://learn.microsoft.com/en-us/windows/msix/package/sign-msix-package-guide) · [SignTool](https://learn.microsoft.com/en-us/windows/msix/package/sign-app-package-using-signtool)

```powershell
$publisher = 'CN=LocalFirst Password Manager Development Fixture'
$msix = Join-Path $PWD 'PasswordManager.NativeProbe.msix'
$cer = Join-Path $PWD 'native-probe-test.cer'
$cert = New-SelfSignedCertificate -Type Custom -Subject $publisher -CertStoreLocation Cert:\CurrentUser\My -KeyUsage DigitalSignature -KeyExportPolicy NonExportable -NotAfter (Get-Date).AddDays(2) -TextExtension @('2.5.29.37={text}1.3.6.1.5.5.7.3.3', '2.5.29.19={text}') -ErrorAction Stop
Export-Certificate -Cert $cert -FilePath $cer -ErrorAction Stop | Out-Null
Import-Certificate -FilePath $cer -CertStoreLocation Cert:\LocalMachine\TrustedPeople -ErrorAction Stop | Out-Null
& $signTool sign /fd SHA256 /sha1 $cert.Thumbprint $msix
if ($LASTEXITCODE -ne 0) { throw 'Signing failed' }
& $signTool verify /pa $msix
if ($LASTEXITCODE -ne 0) { throw 'Signature verification failed' }
```

### Measure each installed browser

Switch to a regular PowerShell in the account that will run both browsers and go to the guest folder containing the signed package and loose observer. Create an unpacked fixture extension in a new guest directory with the following `manifest.json` and an otherwise empty `probe.html`. Load it from the browser's extensions page using **Load unpacked**. Record the browser build and the exact extension ID displayed there. Use ordinary browser policy and native messaging settings. [Chrome development loading](https://developer.chrome.com/docs/extensions/get-started/tutorial/hello-world#load-unpacked) · [Edge native host registration](https://learn.microsoft.com/en-us/microsoft-edge/extensions/developer-guide/native-messaging#native-messaging-host-location)

```json
{
  "manifest_version": 3,
  "name": "Synthetic MSIX native messaging probe",
  "version": "0.0.1",
  "permissions": ["nativeMessaging"]
}
```

Set `$extensionId` to the actual ID and `$vendor` to `Google\Chrome` for Chrome or `Microsoft\Edge` for Edge. Install the signed probe in this browser account once. Run the block again with the other browser's values to register a separate host.

```powershell
if ($extensionId -cnotmatch '^[a-p]{32}$' -or $vendor -notin 'Google\Chrome','Microsoft\Edge') {
  throw 'Expected a fixture extension ID and an installed browser vendor'
}
$packageName = 'LocalFirst.PasswordManager.NativeProbe'
if (-not (Get-AppxPackage -Name $packageName)) {
  Add-AppxPackage -Path (Join-Path $PWD 'PasswordManager.NativeProbe.msix') -ErrorAction Stop
}
$package = @(Get-AppxPackage -Name $packageName)
if ($package.Count -ne 1 -or $package[0].Publisher -cne 'CN=LocalFirst Password Manager Development Fixture' -or
    [string]$package[0].Version -ne '0.0.1.0' -or $package[0].Architecture -ne 'X64') {
  throw 'Expected exactly one installation of the signed x64 probe'
}
$expectedImage = Join-Path $package[0].InstallLocation 'native-messaging-probe.exe'
$expectedFamily = $package[0].PackageFamilyName
$aliasPath = Join-Path $env:LOCALAPPDATA 'Microsoft\WindowsApps\password-manager-native-probe-fixture.exe'
$hostName = 'dev.localfirst.passwordmanager.msix_probe_' + [guid]::NewGuid().ToString('N')
$manifestPath = Join-Path $PWD "$hostName.json"
$registryKey = "HKCU\Software\$vendor\NativeMessagingHosts\$hostName"
$manifest = @{
  name = $hostName
  description = 'Synthetic MSIX launch proof'
  path = $aliasPath
  type = 'stdio'
  allowed_origins = @("chrome-extension://$extensionId/")
} | ConvertTo-Json
[IO.File]::WriteAllText($manifestPath, $manifest)
reg.exe add $registryKey /ve /t REG_SZ /d $manifestPath
if ($LASTEXITCODE -ne 0) { throw 'Fixture registration failed' }
$hostName
```

Open `chrome-extension://<extension-id>/probe.html` in that browser. In that extension page's DevTools console, enter the generated fixture host name and send the fixed ping. Keep the tab and port open while observing the process.

```javascript
const port = chrome.runtime.connectNative('REPLACE_WITH_GENERATED_HOST_NAME');
port.onMessage.addListener(console.log);
port.onDisconnect.addListener(() => {
  console.error('Probe port closed before explicit disconnect',
    chrome.runtime.lastError?.message ?? '(no error detail)');
});
port.postMessage({ version: 1, id: 1, op: 'ping', payload: {} });
```

Require the reply fields `version: 1`, `id: 1`, `ok: true`, `result: "pong"`, and a positive `pid`. Set `$probePid` to that PID in the same regular PowerShell session used to register the host. The loose observer prints the live process identity and keeps the same Windows handle open for up to 30 seconds to wait for shutdown.

```powershell
& .\native-messaging-probe.exe --observe-installed-launch $probePid $expectedImage $expectedFamily
if ($LASTEXITCODE -ne 0) { throw 'Installed process identity or timely exit could not be verified' }
```

Require `{"package_identity":true,"app_container":true}`. The observer compares the installed image and guest-reported package family, then checks the process token's AppContainer SID against the SID Windows derives from that family. The exact identity check applies only to this diagnostic invocation. [Package-family SID derivation](https://learn.microsoft.com/en-us/windows/apps/develop/communication/sharing-named-objects)

While the observer is still waiting, require the DevTools console to be free of the unexpected disconnect message. Enter `port.disconnect()` in DevTools and require the observer to return exit 0 promptly afterward. Treat any exit before that action as a failed run. Remove the generated registry key with `reg.exe delete $registryKey /f` and remove that manifest with `Remove-Item -LiteralPath $manifestPath`. Unload the fixture extension and repeat with the other installed browser. Record the browser builds, fixed reply, identity result, and exit result. If either browser fails, preserve its diagnostic and leave the gate open. Discard the guest or revert its snapshot to remove the test trust and private key.
