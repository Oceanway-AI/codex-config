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

Add-Type -AssemblyName UIAutomationClient
Add-Type -AssemblyName UIAutomationTypes
Add-Type -AssemblyName System.Drawing
$root = [System.Windows.Automation.AutomationElement]::RootElement
$children = [System.Windows.Automation.TreeScope]::Children
$descendants = [System.Windows.Automation.TreeScope]::Descendants
$all = [System.Windows.Automation.Condition]::TrueCondition

function Start-TestApp {
    $info = [System.Diagnostics.ProcessStartInfo]::new($exe)
    $info.UseShellExecute = $false
    $info.WorkingDirectory = Split-Path $exe
    $info.RedirectStandardOutput = $true
    $info.RedirectStandardError = $true
    $process = [System.Diagnostics.Process]::Start($info)
    $process.BeginOutputReadLine()
    $process.BeginErrorReadLine()
    return $process
}
function Get-AppWindow($app) {
    # The single-instance helper also owns a window. Require the product window.
    foreach ($window in $root.FindAll($children, $all)) {
        if ($window.Current.ProcessId -eq $app.Id -and $window.Current.Name -eq 'Oceanway Config' -and
            $window.Current.ClassName -eq 'Tauri Window' -and !$window.Current.IsOffscreen) {
            return $window
        }
    }
}
function Wait-AppButton($app, [string] $label, [int] $seconds = 70) {
    $deadline = (Get-Date).AddSeconds($seconds)
    do {
        Start-Sleep -Milliseconds 300
        if ($app.HasExited) { throw "Process exited before showing $label" }
        $window = Get-AppWindow $app
        if (!$window) { continue }
        foreach ($item in $window.FindAll($descendants, $all)) {
            if ($item.Current.Name -eq $label -and $item.Current.IsEnabled -and
                $item.Current.ControlType -eq [System.Windows.Automation.ControlType]::Button) {
                return $item
            }
        }
    } until ((Get-Date) -ge $deadline)
    if ($window) { Save-TestWindow $window failed }
    throw "No enabled '$label' in the Oceanway Config window of PID $($app.Id)"
}
function Invoke-AppButton($app, [string] $label) {
    $button = Wait-AppButton $app $label
    $button.GetCurrentPattern([System.Windows.Automation.InvokePattern]::Pattern).Invoke()
    Write-Host "Clicked $label (PID $($app.Id))"
}
function Save-TestWindow($window, [string] $action) {
    $bounds = $window.Current.BoundingRectangle
    $image = [System.Drawing.Bitmap]::new([int]$bounds.Width, [int]$bounds.Height)
    $graphics = [System.Drawing.Graphics]::FromImage($image)
    try {
        $graphics.CopyFromScreen([int]$bounds.X, [int]$bounds.Y, 0, 0, $image.Size)
        $image.Save((Join-Path $pwd "startup-$action.png"), [System.Drawing.Imaging.ImageFormat]::Png)
    } finally {
        $graphics.Dispose()
        $image.Dispose()
    }
}
function Assert-StartupDialog($app, [string] $action) {
    $null = Wait-AppButton $app '稍后再说'
    $null = Wait-AppButton $app '立即更新'
    $window = Get-AppWindow $app
    Save-TestWindow $window $action
    $names = $window.FindAll($descendants, $all) | ForEach-Object { $_.Current.Name }
    $message = ($names -join '') -replace '\s+', ''
    if (!$message.Contains("发现新版本v$target") -or !$message.Contains("当前为OceanwayConfigv$sourceVersion")) {
        throw 'Unexpected versions in the startup dialog'
    }
    Write-Host "PASS: startup dialog $sourceVersion -> $target, both choices are enabled"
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
Assert-StartupDialog $first later
Invoke-AppButton $first '稍后再说'
Invoke-AppButton $first '软件更新'
$null = Wait-AppButton $first '下载并安装'
Assert-InstalledVersion $sourceVersion
$first.Refresh()
if ($first.HasExited -or !$first.CloseMainWindow() -or !$first.WaitForExit(30000)) {
    throw 'Expected a normal user exit after postponement'
}
Assert-Data
Write-Host 'PASS: postponed without replacing the app, exited normally'

$second = Start-TestApp
Assert-StartupDialog $second install
# Do not click anything else. An extra confirmation would stall the test.
Invoke-AppButton $second '立即更新'
$null = Wait-AppButton $second '隐藏进度' 15
Write-Host 'PASS: one click started the update'
Save-TestWindow (Get-AppWindow $second) progress
if (!$second.WaitForExit(600000)) { throw 'App did not yield to its updater' }
# Never start the target here. A fresh process at the installed path must
# come from the updater, and its window must remain alive.
$deadline = (Get-Date).AddSeconds(150)
do {
    Start-Sleep -Seconds 2
    $running = Get-Process -Name 'oceanway-config' -ErrorAction SilentlyContinue |
        Where-Object { $_.Path -eq $exe -and $_.Id -ne $second.Id -and (Get-AppWindow $_) } |
        Select-Object -First 1
} until ($running -or (Get-Date) -ge $deadline)
if (!$running) { throw "Automatic relaunch failed, installed version: $(Get-InstalledVersion)" }
Start-Sleep -Seconds 4
$running.Refresh()
if ($running.HasExited -or !$running.Responding) { throw 'Restarted app not responding' }
$null = Wait-AppButton $running '登录 Oceanway 官网' 30
Save-TestWindow (Get-AppWindow $running) restarted
Assert-InstalledVersion $target
if ((Get-FileHash $exe).Hash -eq $oldHash) { throw 'The executable was not replaced' }
Assert-Data
Write-Host "PASS: automatic installation and relaunch PID $($second.Id) -> $($running.Id), version $target"
Write-Host 'PASS: preferences and Codex configuration retained'
