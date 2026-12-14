[CmdletBinding()]
param()

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

if ([Environment]::OSVersion.Platform -ne [PlatformID]::Win32NT) {
    throw 'Build the Windows fixture from an x64 Visual Studio developer shell on Windows.'
}

$repo = (Resolve-Path -LiteralPath (Join-Path $PSScriptRoot '..')).Path
$marker = [Guid]::NewGuid().ToString('N')
$hostName = "dev.localfirst.passwordmanager.fill_$marker"
$package = Join-Path $repo ".output/windows-fixture-$marker"
$previousHost = $env:PASSWORD_MANAGER_NATIVE_FIXTURE_HOST

Push-Location -LiteralPath $repo
try {
    $transport = @(
        & cargo test -p native-ipc-fixture --test transport --no-run --offline --locked --message-format=json-render-diagnostics |
            ForEach-Object {
                if ($_.StartsWith('{')) {
                    $message = ConvertFrom-Json -InputObject $_
                    if ($message.reason -eq 'compiler-artifact' -and
                        $message.target.name -eq 'transport' -and
                        $message.target.kind -contains 'test' -and
                        $message.executable) {
                        $message.executable
                    }
                }
            }
    )
    if ($LASTEXITCODE -ne 0 -or $transport.Count -ne 1) {
        throw 'Cargo did not build exactly one native IPC fixture executable.'
    }

    $env:PASSWORD_MANAGER_NATIVE_FIXTURE_HOST = $hostName
    & pnpm.cmd --filter browser-extension build --mode development
    if ($LASTEXITCODE -ne 0) {
        throw 'The native browser fixture build failed.'
    }

    $source = Join-Path $repo 'apps/browser-extension/.output/native-fixture/chrome-mv3'
    $null = New-Item -ItemType Directory -Path $package -ErrorAction Stop
    $extension = Join-Path $package 'extension'
    Copy-Item -LiteralPath $source -Destination $extension -Recurse
    $manifest = Get-Content -LiteralPath (Join-Path $extension 'manifest.json') -Raw | ConvertFrom-Json
    $requiredHosts = $manifest.PSObject.Properties['host_permissions']
    if ($manifest.manifest_version -ne 3 -or $manifest.incognito -ne 'not_allowed' -or
        (Compare-Object @('nativeMessaging', 'scripting', 'storage') @($manifest.permissions)) -or
        ($requiredHosts -and $requiredHosts.Value.Count -gt 0) -or
        ($manifest.optional_host_permissions -join ',') -ne 'http://127.0.0.1:4174/*' -or
        -not (Test-Path -LiteralPath (Join-Path $extension 'fixture-enrollment.html') -PathType Leaf) -or
        -not (Select-String -LiteralPath (Join-Path $extension 'background.js') -Pattern $hostName -SimpleMatch -Quiet)) {
        throw 'The staged extension does not match the scoped fixture manifest and generated host.'
    }

    Copy-Item -LiteralPath $transport[0] -Destination (Join-Path $package 'transport.exe')
    $manifestPath = Join-Path $package 'fixture.json'
    $descriptor = [ordered]@{
        hostName = $hostName
        extension = 'extension'
        transport = 'transport.exe'
    } | ConvertTo-Json
    [IO.File]::WriteAllText($manifestPath, $descriptor)
    Write-Output "Staged Windows browser fixture at $package"
}
finally {
    $env:PASSWORD_MANAGER_NATIVE_FIXTURE_HOST = $previousHost
    Pop-Location
}
