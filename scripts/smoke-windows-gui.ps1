# Actually launch the installed GUI, wait for a real Win32 window, confirm the
# application stays alive and that a live interactive shell pane was created.
# This catches startup regressions that --version and daemon-only --list tests
# miss (for example v1.0.1 audit-lock ERROR_ACCESS_DENIED on first spawn).
param(
    [Parameter(Mandatory = $true)][string]$Exe,
    [string]$Version = ""
)

$ErrorActionPreference = "Stop"

function Invoke-Cli {
    param([string]$Path, [string[]]$Arguments)
    $out = Join-Path $env:TEMP ("0xterm-gui-cli-out-" + [Guid]::NewGuid().ToString("N") + ".txt")
    $err = Join-Path $env:TEMP ("0xterm-gui-cli-err-" + [Guid]::NewGuid().ToString("N") + ".txt")
    try {
        $p = Start-Process -FilePath $Path -ArgumentList $Arguments -Wait -PassThru -WindowStyle Hidden -RedirectStandardOutput $out -RedirectStandardError $err
        $stdout = if (Test-Path $out) { Get-Content -Raw $out } else { "" }
        $stderr = if (Test-Path $err) { Get-Content -Raw $err } else { "" }
        if ($null -eq $stdout) { $stdout = "" }
        if ($null -eq $stderr) { $stderr = "" }
        if ($p.ExitCode -ne 0) {
            throw "$Path $Arguments failed with exit $($p.ExitCode): $stdout $stderr"
        }
        return "$stdout$stderr"
    } finally {
        Remove-Item $out, $err -ErrorAction SilentlyContinue
    }
}

function Show-Diagnostics {
    $log = Join-Path $env:LOCALAPPDATA "0xTerm\logs\startup.log"
    if (Test-Path $log) {
        Write-Host "--- startup.log (tail) ---"
        Get-Content -Tail 60 $log | ForEach-Object { Write-Host $_ }
    } else {
        Write-Host "startup.log not found at $log"
    }
}

if (-not (Test-Path $Exe)) { throw "GUI executable missing: $Exe" }
$originalData = $env:APPDATA
$originalLocal = $env:LOCALAPPDATA
$fixture = Join-Path $env:TEMP ("0xTerm-gui-" + [guid]::NewGuid().ToString("N"))
$env:APPDATA = $fixture
$env:LOCALAPPDATA = $fixture
$config = New-Item -ItemType Directory -Path (Join-Path $fixture "0xTerm") -Force
Set-Content -Path (Join-Path $config.FullName "preferences.json") -Encoding utf8NoBOM -Value '{"appearance":{"close_behavior":2},"updates":{"auto":false}}'
$gui = $null
try {
$gui = Start-Process -FilePath $Exe -WorkingDirectory (Split-Path -Parent $Exe) -PassThru
$guiPid = $gui.Id
$shellPid = 0
    $deadline = (Get-Date).AddSeconds(35)
    $handle = [IntPtr]::Zero
    while ((Get-Date) -lt $deadline) {
        if ($gui.HasExited) {
            Show-Diagnostics
            throw "GUI exited before creating a window with code $($gui.ExitCode)"
        }
        $proc = Get-Process -Id $guiPid -ErrorAction Stop
        $proc.Refresh()
        if ($proc.MainWindowHandle -ne [IntPtr]::Zero) {
            $handle = $proc.MainWindowHandle
            break
        }
        Start-Sleep -Milliseconds 250
    }
    if ($handle -eq [IntPtr]::Zero) {
        Show-Diagnostics
        throw "GUI process did not create a Win32 window within 35 seconds"
    }
    $title = (Get-Process -Id $guiPid).MainWindowTitle
    Write-Host "GUI window created: pid=$guiPid handle=$handle title='$title'"

    # Give the first frame and shell spawn time to settle, then confirm both
    # the GUI process and its interactive shell pane are still alive.
    Start-Sleep -Seconds 3
    if ($gui.HasExited) {
        Show-Diagnostics
        throw "GUI exited shortly after window creation with code $($gui.ExitCode)"
    }
    $list = Invoke-Cli -Path $Exe -Arguments @("--list")
    Write-Host "Daemon panes:`n$list"
    $running = @()
    foreach ($line in ($list -split "`r?`n")) {
        if ($line.Trim() -eq "") { continue }
        $cols = $line -split "`t"
        if ($cols.Count -ge 4 -and $cols[1] -match '^\d+$' -and $cols[3] -eq "running") {
            $running += [pscustomobject]@{ Id = $cols[0]; Pid = [int]$cols[1]; Label = $cols[2] }
        }
    }
    if ($running.Count -lt 1) {
        Show-Diagnostics
        throw "GUI created no running interactive shell pane (expected a running shell pid)"
    }
    $shellPid = $running[0].Pid
    $shell = Get-Process -Id $shellPid -ErrorAction Stop
    if ($shell.HasExited) { throw "Shell process $shellPid exited unexpectedly" }
    Write-Host "Interactive shell pane running: pane=$($running[0].Id) pid=$shellPid label=$($running[0].Label)"

    # Real installed-GUI keyboard regression check (v1.0.4): ordinary typing and
    # modifier taps must never trigger shortcuts; Alt+Left/Right must dispatch.
    & (Join-Path $PSScriptRoot "smoke-windows-keyboard.ps1") -ProcessId $guiPid
    if (-not $?) { throw "Installed GUI keyboard regression test failed" }

    if ($Version -ne "") {
        $out = Invoke-Cli -Path $Exe -Arguments @("--version")
        if ($out -notmatch "0xTerm $([regex]::Escape($Version))") {
            throw "GUI executable --version mismatch: $out"
        }
    }
    $daemons = @(Get-CimInstance Win32_Process | Where-Object {
        $_.ParentProcessId -eq $guiPid -and $_.CommandLine -match '--daemon'
    })
    if ($daemons.Count -ne 1) { throw "Expected one private daemon, found $($daemons.Count)" }
    $server = Get-Process -Id $daemons[0].ProcessId -ErrorAction Stop
    Write-Host "Full exit GUI=$guiPid daemon=$($server.Id) shell=$shellPid"
    $gui.Refresh()
    if (!$gui.CloseMainWindow() -or !$gui.WaitForExit(15000)) { throw "Window close timed out" }
    if ($gui.ExitCode -ne 0) { throw "GUI exit code $($gui.ExitCode)" }
    if (!$server.WaitForExit(10000)) { throw "Daemon survived full exit" }
    if (!$shell.WaitForExit(10000)) { throw "Shell survived full exit" }
    Write-Host "Windows GUI startup and full exit passed"
} finally {
    if ($gui -and !$gui.HasExited) { $gui.Kill() }
    if ($server -and !$server.HasExited) {
        try { Invoke-Cli -Path $Exe -Arguments @("--stop-daemon") | Out-Null }
        catch { Write-Warning "Fixture cleanup failed: $_" }
    }
    $env:APPDATA = $originalData
    $env:LOCALAPPDATA = $originalLocal
    Remove-Item -LiteralPath $fixture -Recurse -Force -ErrorAction SilentlyContinue
}
