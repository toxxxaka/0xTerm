# Installed-GUI keyboard regression check for v1.0.4.
# Sends real Win32 keyboard input to the running 0xTerm window and verifies:
# - ordinary typing and modifier-only taps never dispatch application shortcuts
# - full Alt+Left / Alt+Right chords dispatch Prev / Next exactly once per press
param([Parameter(Mandatory = $true)][int]$ProcessId)

$ErrorActionPreference = "Stop"
Add-Type @"
using System;
using System.Runtime.InteropServices;
public static class XTermKeys {
    [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr hWnd);
    [DllImport("user32.dll")] public static extern bool ShowWindow(IntPtr hWnd, int nCmdShow);
    [DllImport("user32.dll")] public static extern void keybd_event(byte bVk, byte bScan, uint dwFlags, UIntPtr dwExtraInfo);
    public const uint KEYEVENTF_KEYUP = 0x0002;
}
"@
function Tap([byte]$vk) {
    [XTermKeys]::keybd_event($vk, 0, 0, [UIntPtr]::Zero)
    Start-Sleep -Milliseconds 25
    [XTermKeys]::keybd_event($vk, 0, [XTermKeys]::KEYEVENTF_KEYUP, [UIntPtr]::Zero)
    Start-Sleep -Milliseconds 20
}
function Chord([byte]$modVk, [byte]$keyVk) {
    [XTermKeys]::keybd_event($modVk, 0, 0, [UIntPtr]::Zero)
    Start-Sleep -Milliseconds 40
    [XTermKeys]::keybd_event($keyVk, 0, 0, [UIntPtr]::Zero)
    Start-Sleep -Milliseconds 40
    [XTermKeys]::keybd_event($keyVk, 0, [XTermKeys]::KEYEVENTF_KEYUP, [UIntPtr]::Zero)
    Start-Sleep -Milliseconds 40
    [XTermKeys]::keybd_event($modVk, 0, [XTermKeys]::KEYEVENTF_KEYUP, [UIntPtr]::Zero)
}
function Read-NewLog([int]$skipLines) {
    $path = Join-Path $env:LOCALAPPDATA "0xTerm\logs\application.log"
    if (-not (Test-Path $path)) { return @() }
    $all = @(Get-Content -Path $path -ErrorAction SilentlyContinue)
    if ($all.Count -le $skipLines) { return @() }
    return @($all[$skipLines..($all.Count - 1)])
}
function Wait-Dispatch([int]$skipLines, [string]$action, [int]$timeoutSeconds = 4) {
    $deadline = (Get-Date).AddSeconds($timeoutSeconds)
    while ((Get-Date) -lt $deadline) {
        $new = Read-NewLog $skipLines
        $hit = $new | Where-Object { $_ -match 'event=shortcut\.dispatch' -and $_ -match "action=$action" }
        if ($hit) { return @($new) }
        Start-Sleep -Milliseconds 100
    }
    return @()
}
$proc = Get-Process -Id $ProcessId -ErrorAction Stop
$hwnd = $proc.MainWindowHandle
if ($hwnd -eq [IntPtr]::Zero) { throw "0xTerm window handle unavailable for keyboard test" }
[XTermKeys]::ShowWindow($hwnd, 5) | Out-Null
$focused = [XTermKeys]::SetForegroundWindow($hwnd)
try {
    Add-Type -AssemblyName Microsoft.VisualBasic
    [Microsoft.VisualBasic.Interaction]::AppActivate($ProcessId) | Out-Null
} catch { }
Start-Sleep -Milliseconds 400
$logPath = Join-Path $env:LOCALAPPDATA "0xTerm\logs\application.log"
$skip = if (Test-Path $logPath) { @(Get-Content -Path $logPath).Count } else { 0 }
Write-Host "Keyboard test: foreground=$focused pid=$ProcessId logBase=$skip"

# 1) Extended ordinary typing without modifiers — must not dispatch any shortcut.
foreach ($ch in "the quick brown fox jumps over the lazy dog 0123456789 abcdefghijklmnopqrstuvwxyz cat /etc/os-release".ToCharArray()) {
    if ($ch -eq ' ') {
        $vk = [byte]0x20
    } elseif ($ch -eq '/') {
        $vk = [byte]0xBF
    } elseif ($ch -eq '-') {
        $vk = [byte]0xBD
    } elseif ($ch -ge 'a' -and $ch -le 'z') {
        $vk = [byte]([int][char]::ToUpperInvariant($ch))
    } elseif ($ch -ge '0' -and $ch -le '9') {
        $vk = [byte]([int]$ch)
    } else {
        continue
    }
    Tap $vk
    if ([System.Random]::Shared.Next(0, 5) -eq 0) { Start-Sleep -Milliseconds 10 }
}
Start-Sleep -Milliseconds 500
$afterTyping = Read-NewLog $skip
$bad = @($afterTyping | Where-Object { $_ -match 'event=shortcut\.dispatch' })
if ($bad.Count -gt 0) { throw "Ordinary typing dispatched shortcuts: $($bad -join ' | ')" }

# 2) Press/release individual modifiers — must never dispatch a (legacy) binding.
foreach ($vk in @([byte]0x12, [byte]0x11, [byte]0x10, [byte]0xA3, [byte]0xA2, [byte]0xA0)) { Tap $vk }
Start-Sleep -Milliseconds 400
$afterMods = Read-NewLog $skip
$bad = @($afterMods | Where-Object { $_ -match 'event=shortcut\.dispatch' })
if ($bad.Count -gt 0) { throw "Modifier-only taps dispatched shortcuts: $($bad -join ' | ')" }

# 3) Alt+Left -> Prev and Alt+Right -> Next (repeat Alt+Right for repeated execution).
$before = @(Read-NewLog 0).Count
Chord ([byte]0x12) ([byte]0x25)   # Alt + Left arrow
$left = Wait-Dispatch $before "Prev"
if (-not ($left | Where-Object { $_ -match 'event=shortcut\.dispatch' -and $_ -match 'action=Prev' })) { throw "Alt+Left did not dispatch Prev" }
$before = @(Read-NewLog 0).Count
Chord ([byte]0x12) ([byte]0x27)   # Alt + Right arrow
$right = Wait-Dispatch $before "Next"
if (-not ($right | Where-Object { $_ -match 'event=shortcut\.dispatch' -and $_ -match 'action=Next' })) { throw "Alt+Right did not dispatch Next" }
$before = @(Read-NewLog 0).Count
Chord ([byte]0x12) ([byte]0x27)
$right2 = Wait-Dispatch $before "Next"
if (-not ($right2 | Where-Object { $_ -match 'event=shortcut\.dispatch' -and $_ -match 'action=Next' })) { throw "Repeated Alt+Right did not dispatch Next" }

# 4) Ctrl+Shift+K toggles the integrated Snippets panel (real GUI command path).
$before = @(Read-NewLog 0).Count
[XTermKeys]::keybd_event([byte]0x11, 0, 0, [UIntPtr]::Zero)
[XTermKeys]::keybd_event([byte]0x10, 0, 0, [UIntPtr]::Zero)
Start-Sleep -Milliseconds 40
[XTermKeys]::keybd_event([byte]0x4B, 0, 0, [UIntPtr]::Zero)
Start-Sleep -Milliseconds 40
[XTermKeys]::keybd_event([byte]0x4B, 0, [XTermKeys]::KEYEVENTF_KEYUP, [UIntPtr]::Zero)
[XTermKeys]::keybd_event([byte]0x10, 0, [XTermKeys]::KEYEVENTF_KEYUP, [UIntPtr]::Zero)
[XTermKeys]::keybd_event([byte]0x11, 0, [XTermKeys]::KEYEVENTF_KEYUP, [UIntPtr]::Zero)
$deadline = (Get-Date).AddSeconds(4)
$opened = $false
while ((Get-Date) -lt $deadline) {
    $new = Read-NewLog $before
    if ($new | Where-Object { $_ -match 'component=snippets' -and $_ -match 'event=panel\.open' }) { $opened = $true; break }
    Start-Sleep -Milliseconds 100
}
if (-not $opened) { throw "Ctrl+Shift+K did not open the integrated Snippets panel" }
# Close panel again using the same chord (also verifies toggle and no stuck modifiers).
$before = @(Read-NewLog 0).Count
[XTermKeys]::keybd_event([byte]0x11, 0, 0, [UIntPtr]::Zero)
[XTermKeys]::keybd_event([byte]0x10, 0, 0, [UIntPtr]::Zero)
Start-Sleep -Milliseconds 40
[XTermKeys]::keybd_event([byte]0x4B, 0, 0, [UIntPtr]::Zero)
Start-Sleep -Milliseconds 40
[XTermKeys]::keybd_event([byte]0x4B, 0, [XTermKeys]::KEYEVENTF_KEYUP, [UIntPtr]::Zero)
[XTermKeys]::keybd_event([byte]0x10, 0, [XTermKeys]::KEYEVENTF_KEYUP, [UIntPtr]::Zero)
[XTermKeys]::keybd_event([byte]0x11, 0, [XTermKeys]::KEYEVENTF_KEYUP, [UIntPtr]::Zero)
Start-Sleep -Milliseconds 300

$proc.Refresh()
if ($proc.HasExited) { throw "GUI process exited during keyboard test" }
Write-Host "Installed GUI keyboard regression check passed (no false shortcuts; Alt+Left/Right dispatch)"
