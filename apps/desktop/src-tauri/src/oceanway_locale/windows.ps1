# Keep a handle to the exact process we activated until the caller closes stdin.
# Losing the Config parent also closes this pipe.
function Invoke-CodexLanguageSession([switch]$OfflineTest) {
    $port = [uint16]$env:OW_CODEX_LANGUAGE_PORT
    if (!$port -or @(Get-CodexInstances).Count) { throw 'Codex is busy' }
    $target = Find-CodexTarget @() @(Get-CodexPackages) $env:OW_PREVIOUS_HOST
    if (!$target) { throw 'No Codex desktop' }
    $started = Get-Date
    $flag = "--remote-debugging-port=$port"
    $launch = "--remote-debugging-address=127.0.0.1 $flag"
    if ($OfflineTest) {
        if (!$target.AppId) { throw 'Expected a registered Codex instance' }
        $launch += ' --proxy-server=http://127.0.0.1:1 --disable-background-networking --host-resolver-rules="MAP * ~NOTFOUND, EXCLUDE localhost"'
    }
    $childId = Open-CodexTarget $target $launch
    $child = Get-Process -Id $childId
    $null = $child.Handle
    if ($child.StartTime -lt $started -or $child.Path -ne $target.Path) { throw 'Unexpected host' }
    try {
        $deadline = (Get-Date).AddSeconds(20)
        do {
            if ($child.HasExited) { throw 'Codex exited' }
            $listeners = @(Get-NetTCPConnection -LocalPort $port -State Listen -ErrorAction SilentlyContinue)
            if ($listeners.Count) {
                if ($listeners.Count -ne 1 -or $listeners[0].OwningProcess -ne $child.Id -or
                    $listeners[0].LocalAddress -ne '127.0.0.1') { throw 'Unexpected listener' }
                [Console]::Out.WriteLine('ready')
                [Console]::Out.Flush()
                $reader = [Console]::In.ReadLineAsync()
                while (!$child.HasExited -and !$reader.IsCompleted) { Start-Sleep -Milliseconds 150 }
                return
            }
            Start-Sleep -Milliseconds 250
        } while ((Get-Date) -lt $deadline)
        throw 'Timeout'
    } finally {
        if (!$child.WaitForExit(3000)) {
            [void]$child.CloseMainWindow()
            if (!$child.WaitForExit(2500)) { $child.Kill(); $child.WaitForExit(2000) | Out-Null }
        }
        if (!$child.HasExited) { throw 'Codex still running' }
    }
}
