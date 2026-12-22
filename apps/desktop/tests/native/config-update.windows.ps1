# TC-CFG-UPDATE-04. No signing key or test endpoint: temporarily lower only
# the starting version, then let the real updater install the signed release.
$ErrorActionPreference = 'Stop'
if (!$IsWindows -or $env:RUNNER_ENVIRONMENT -ne 'github-hosted') {
    throw 'Run only in a disposable Windows GitHub runner'
}
$sourceVersion = '0.0.1'
$settings = Join-Path $env:USERPROFILE '.oceanway-config\settings.json'
$codex = Join-Path $env:USERPROFILE '.codex\config.toml'
$exe = Join-Path $env:LOCALAPPDATA 'Oceanway Config\oceanway-config.exe'
foreach ($file in @($settings, $codex, $exe)) {
    if (Test-Path $file) { throw "Expected a clean runner: $file" }
}
$endpoint = (Get-Content src-tauri/tauri.conf.json -Raw | ConvertFrom-Json).plugins.updater.endpoints[0]
if ($endpoint -ne 'https://download.oceanway.tech/docs/get-started/downloads/updates/latest.json') {
    throw 'Unexpected updater source'
}
$release = Invoke-RestMethod $endpoint -TimeoutSec 30
$target = $release.version
$entry = $release.platforms.'windows-x86_64'
if ($target -notmatch '^\d+\.\d+\.\d+$' -or [version]$target -le [version]$sourceVersion -or
    !$entry.signature -or $entry.url -ne "$($endpoint.Replace('latest.json',''))v$target/Oceanway-Config-Windows-x64-setup.exe") {
    throw 'No signed stable Windows update available'
}
Write-Host "Checking installed $sourceVersion -> $target via $($entry.url)"
$installers = @(Get-ChildItem 'src-tauri\target\release\bundle\nsis\*.exe')
if ($installers.Count -ne 1) { throw 'Expected one NSIS setup file' }
Get-FileHash $installers[0].FullName -Algorithm SHA256 | Format-List
$setup = Start-Process $installers[0].FullName -ArgumentList '/S' -PassThru
if (!$setup.WaitForExit(120000) -or $setup.ExitCode -ne 0) { throw 'Initial setup failed' }

function Get-InstalledVersion {
    if (Test-Path $exe) { return (Get-Item $exe).VersionInfo.ProductVersion }
}
function Assert-InstalledVersion([string] $expected) {
    $actual = Get-InstalledVersion
    if ($actual -ne $expected -and $actual -ne "$expected.0") {
        throw "Expected $expected at $exe, found $actual"
    }
}
function Start-TestApp {
    # Only this disposable WebView gets a loopback endpoint for the UI driver.
    $listener = [Net.Sockets.TcpListener]::new([Net.IPAddress]::Loopback, 0)
    $listener.Start()
    $script:port = $listener.LocalEndpoint.Port
    $listener.Stop()
    $flags = "--remote-debugging-address=127.0.0.1 --remote-debugging-port=$script:port"
    return Start-Process $exe -Environment @{WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS=$flags} -PassThru
}
function Invoke-UpdateChoice([string] $action) {
    node tests/native/config-update-ui.cjs $script:port $target $action
    if ($LASTEXITCODE -ne 0) { throw "Update dialog failed: $action" }
}
function Assert-Data {
    $saved = Get-Content $settings -Raw | ConvertFrom-Json
    if ($saved.language -ne 'zh' -or $saved.minimizeToTrayOnClose -ne $false -or
        (Get-FileHash $codex).Hash -ne $script:configHash) {
        throw 'Existing application settings or Codex configuration changed'
    }
}
Assert-InstalledVersion $sourceVersion
foreach ($file in @($settings, $codex)) {
    $null = New-Item -ItemType Directory -Path (Split-Path $file) -Force
}
@{language='zh';minimizeToTrayOnClose=$false} | ConvertTo-Json | Set-Content $settings -Encoding utf8NoBOM
'model = "oceanway-upgrade-test"' | Set-Content $codex -Encoding utf8NoBOM
$configHash = (Get-FileHash $codex).Hash
$oldHash = (Get-FileHash $exe).Hash
$first = Start-TestApp
Invoke-UpdateChoice later
Assert-InstalledVersion $sourceVersion
$first.Refresh()
if ($first.HasExited -or !$first.CloseMainWindow() -or !$first.WaitForExit(30000)) {
    throw 'Expected a normal user exit after postponement'
}
Assert-Data
Write-Host 'PASS: postponed without replacing the app, exited normally'

$second = Start-TestApp
Invoke-UpdateChoice install
if (!$second.WaitForExit(600000)) { throw 'App did not yield to its updater' }
# Never start the target here. A fresh process at the installed path must
# come from the updater, and its window must remain alive.
$deadline = (Get-Date).AddSeconds(150)
do {
    Start-Sleep -Seconds 2
    $running = Get-Process -Name 'oceanway-config' -ErrorAction SilentlyContinue |
        Where-Object { $_.Path -eq $exe -and $_.Id -ne $second.Id -and $_.MainWindowHandle -ne 0 } |
        Select-Object -First 1
} until ($running -or (Get-Date) -ge $deadline)
if (!$running) { throw "Automatic relaunch failed, installed version: $(Get-InstalledVersion)" }
Start-Sleep -Seconds 4
$running.Refresh()
if ($running.HasExited -or !$running.Responding) { throw 'Restarted app not responding' }
Assert-InstalledVersion $target
if ((Get-FileHash $exe).Hash -eq $oldHash) { throw 'The executable was not replaced' }
Assert-Data
Write-Host "PASS: automatic installation and relaunch PID $($second.Id) -> $($running.Id), version $target"
Write-Host 'PASS: preferences and Codex configuration retained'
