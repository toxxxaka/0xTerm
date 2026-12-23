# Windows portable, installer lifecycle, daemon IPC and optional integration smoke test.
# Runs on a real Windows host (CI windows-latest; release gate additionally requires a
# clean Windows 11 machine - see docs/verification.md).
param([Parameter(Mandatory = $true)][string]$Version)

$ErrorActionPreference = "Stop"
function Invoke-XtermCli {
  param([string]$Exe, [string[]]$Arguments)
  $out = Join-Path (Get-Location) "cli-out.txt"
  $err = Join-Path (Get-Location) "cli-err.txt"
  Remove-Item $out, $err -ErrorAction SilentlyContinue
  $proc = Start-Process -FilePath $Exe -ArgumentList $Arguments -Wait -PassThru -RedirectStandardOutput $out -RedirectStandardError $err
  $stdout = if (Test-Path $out) { Get-Content $out -Raw } else { "" }
  $stderr = if (Test-Path $err) { Get-Content $err -Raw } else { "" }
  if ($null -eq $stdout) { $stdout = "" }
  if ($null -eq $stderr) { $stderr = "" }
  if ($proc.ExitCode -ne 0) { throw "$Exe $Arguments failed with exit $($proc.ExitCode): $stdout $stderr" }
  return "$stdout$stderr"
}
$setup = Join-Path (Get-Location) "dist\0xTerm-v$Version-windows-x64-setup.exe"
if (!(Test-Path $setup)) { throw "Installer missing: $setup" }
$zip = Join-Path (Get-Location) "dist\0xTerm-v$Version-windows-x64-portable.zip"
if (!(Test-Path $zip)) { throw "Portable ZIP missing: $zip" }
$zipDir = Join-Path (Get-Location) "portable-check"
if (Test-Path $zipDir) { Remove-Item -Recurse -Force $zipDir }
Expand-Archive -Path $zip -DestinationPath $zipDir
$portableDir = Join-Path $zipDir "0xTerm-v$Version-windows-x64-portable"
foreach ($file in @("0xTerm.exe", "xterm.exe", "xtermd.exe", "LICENSE", "README.md")) {
  if (!(Test-Path (Join-Path $portableDir $file))) { throw "Portable ZIP missing $file" }
}
# Self-contained SSH: bundled OpenSSH client tools must be present and runnable.
foreach ($file in @("OpenSSH\ssh.exe", "OpenSSH\ssh-keygen.exe", "OpenSSH\libcrypto.dll", "OpenSSH\LICENSE.txt")) {
  if (!(Test-Path (Join-Path $portableDir $file))) { throw "Portable ZIP missing bundled OpenSSH tool: $file" }
}
$bundledSsh = Join-Path $portableDir "OpenSSH\ssh.exe"
$bundledVersion = & $bundledSsh "-V" 2>&1
Write-Host "Bundled OpenSSH version: $bundledVersion"
if ("$bundledVersion" -notmatch "OpenSSH") { throw "Bundled ssh.exe did not report an OpenSSH version: $bundledVersion" }
$portableVersion = Invoke-XtermCli (Join-Path $portableDir "0xTerm.exe") @("--version")
if ($portableVersion -notmatch "0xTerm $([regex]::Escape($Version))") {
  throw "Portable 0xTerm.exe --version failed: $portableVersion"
}
$portableLegacy = Invoke-XtermCli (Join-Path $portableDir "xterm.exe") @("--version")
if ($portableLegacy -notmatch "0xTerm $([regex]::Escape($Version))") {
  throw "Portable legacy xterm.exe --version failed: $portableLegacy"
}
& (Join-Path $PSScriptRoot "smoke-windows-gui.ps1") -Exe (Join-Path $portableDir "0xTerm.exe") -Version $Version
$sentinelDir = Join-Path $env:APPDATA "0xTerm"
New-Item -ItemType Directory -Force -Path $sentinelDir | Out-Null
$sentinel = Join-Path $sentinelDir "upgrade-sentinel.txt"
Set-Content -Path $sentinel -Value "preserve-me"
$pathBefore = Get-ItemPropertyValue -Path "HKCU:\Environment" -Name Path -ErrorAction SilentlyContinue
$p = Start-Process -FilePath $setup -ArgumentList "/VERYSILENT","/SUPPRESSMSGBOXES","/NORESTART","/LOG=install.log" -Wait -PassThru
if ($p.ExitCode -ne 0) { throw "Silent install failed: $($p.ExitCode)" }
$app = Join-Path $env:LOCALAPPDATA "Programs\0xTerm"
$xterm = Join-Path $app "0xTerm.exe"
$legacy = Join-Path $app "xterm.exe"
if (!(Test-Path $xterm)) { throw "Installed 0xTerm.exe not found at $app" }
if (!(Test-Path $legacy)) { throw "Installed legacy xterm.exe not found at $app" }
# Bundled OpenSSH must be installed alongside the application.
if (!(Test-Path (Join-Path $app "OpenSSH\ssh.exe"))) { throw "Installed bundled OpenSSH ssh.exe not found at $app" }
if (!(Test-Path (Join-Path $app "OpenSSH\ssh-keygen.exe"))) { throw "Installed bundled OpenSSH ssh-keygen.exe not found at $app" }
$versionOut = Invoke-XtermCli $xterm @("--version")
if ($versionOut -notmatch "0xTerm $([regex]::Escape($Version))") {
  throw "Installed 0xTerm.exe --version failed: $versionOut"
}
$legacyOut = Invoke-XtermCli $legacy @("--version")
if ($legacyOut -notmatch "0xTerm $([regex]::Escape($Version))") {
  throw "Installed legacy xterm.exe --version failed: $legacyOut"
}
$menu = Get-ChildItem (Join-Path $env:APPDATA "Microsoft\Windows\Start Menu\Programs") -Recurse -Filter "0xTerm.lnk" -ErrorAction SilentlyContinue | Select-Object -First 1
if (-not $menu) { throw "Start Menu shortcut was not created" }
$pathAfter = Get-ItemPropertyValue -Path "HKCU:\Environment" -Name Path -ErrorAction SilentlyContinue
if ($pathAfter -ne $pathBefore) { throw "Installer modified user PATH without consent" }
# Daemon IPC over loopback TCP with token authentication.
$runtime = Join-Path $env:LOCALAPPDATA "0xTerm\runtime"
$daemon = Start-Process -FilePath $xterm -ArgumentList "--daemon" -WindowStyle Hidden -PassThru
try {
  $deadline = (Get-Date).AddSeconds(15)
  while (-not (Get-ChildItem $runtime -Filter "v1-*.endpoint" -ErrorAction SilentlyContinue)) {
    if ($daemon.HasExited) { throw "Daemon exited early with exit $($daemon.ExitCode)" }
    if ((Get-Date) -gt $deadline) { throw "Daemon endpoint was not created in $runtime" }
    Start-Sleep -Milliseconds 100
  }
  Invoke-XtermCli $xterm @("--list") | Out-Null
  Invoke-XtermCli $xterm @("--stop-daemon") | Out-Null
  if (-not $daemon.WaitForExit(10000)) { throw "Daemon did not stop after --stop-daemon" }
  if ($daemon.ExitCode -ne 0) { throw "Daemon exited with $($daemon.ExitCode)" }
} finally {
  if (-not $daemon.HasExited) { Stop-Process -Id $daemon.Id -Force -ErrorAction SilentlyContinue }
}
# Real GUI startup regression check: window creation and an interactive shell pane.
& (Join-Path $PSScriptRoot "smoke-windows-gui.ps1") -Exe $xterm -Version $Version
if (-not $?) { throw "GUI startup smoke failed" }
# Upgrade in place must preserve user configuration.
$p2 = Start-Process -FilePath $setup -ArgumentList "/VERYSILENT","/SUPPRESSMSGBOXES","/NORESTART","/NORELAUNCH","/LOG=upgrade.log" -Wait -PassThru
if ($p2.ExitCode -ne 0) { throw "Silent upgrade failed: $($p2.ExitCode)" }
if (!(Test-Path $sentinel)) { throw "Upgrade removed user configuration" }
$uninstaller = Join-Path $app "unins000.exe"
if (!(Test-Path $uninstaller)) { throw "Uninstaller missing" }
$u = Start-Process -FilePath $uninstaller -ArgumentList "/VERYSILENT","/SUPPRESSMSGBOXES","/NORESTART" -Wait -PassThru
if ($u.ExitCode -ne 0) { throw "Silent uninstall failed: $($u.ExitCode)" }
if (!(Test-Path $sentinel)) { throw "Uninstall removed user configuration" }
# Exercise an actual cross-version upgrade on a disposable hosted runner.
if ($env:GITHUB_ACTIONS -eq "true" -and $env:RUNNER_ENVIRONMENT -eq "github-hosted") {
    $previous = Join-Path $env:RUNNER_TEMP "0xTerm-v1.0.7-windows-x64-setup.exe"
    Invoke-WebRequest "https://github.com/toxxxaka/0xTerm/releases/download/v1.0.7/0xTerm-v1.0.7-windows-x64-setup.exe" -OutFile $previous
    if ((Get-FileHash $previous -Algorithm SHA256).Hash -ne "f2fab4019aeebfb16a70adde1f9111b05c44ff37fbddbdf835c41bed6561feea") {
        throw "Unexpected v1.0.7 installer digest"
    }
    foreach ($installer in @($previous, $setup)) {
        $install = Start-Process -FilePath $installer -ArgumentList "/VERYSILENT","/SUPPRESSMSGBOXES","/NORESTART","/NORELAUNCH" -Wait -PassThru
        if ($install.ExitCode -ne 0) { throw "Upgrade fixture install failed for $installer" }
        $expected = if ($installer -eq $previous) { "1.0.7" } else { $Version }
        $actual = Invoke-XtermCli $xterm @("--version")
        if (!$actual.Contains("0xTerm $expected")) { throw "Upgrade version mismatch: $actual" }
        if ((Get-Content $sentinel -Raw).Trim() -ne "preserve-me") { throw "Upgrade changed profile data" }
    }
    Write-Host "Upgrade from v1.0.7 to $Version passed"
    $remove = Start-Process -FilePath $uninstaller -ArgumentList "/VERYSILENT","/SUPPRESSMSGBOXES","/NORESTART" -Wait -PassThru
    if ($remove.ExitCode -ne 0) { throw "Upgrade fixture uninstall failed" }
}
# Optional CLI integration is opt-in and removed on uninstall.
$p3 = Start-Process -FilePath $setup -ArgumentList "/VERYSILENT","/SUPPRESSMSGBOXES","/NORESTART","/TASKS=addtopath,explorercontext","/LOG=path-install.log" -Wait -PassThru
if ($p3.ExitCode -ne 0) { throw "Silent install with PATH task failed: $($p3.ExitCode)" }
$pathOptIn = Get-ItemPropertyValue -Path "HKCU:\Environment" -Name Path -ErrorAction SilentlyContinue
if ($pathOptIn -notlike "*$app*") { throw "Opt-in PATH task did not add application directory" }
$ctxKey = "HKCU:\Software\Classes\Directory\Background\shell\0xTerm"
if (-not (Test-Path $ctxKey)) { throw "Opt-in Explorer context menu key was not created" }
$ctxCmd = Get-ItemPropertyValue -Path "$ctxKey\command" -Name "(default)" -ErrorAction SilentlyContinue
if ($ctxCmd -notlike "*--cwd*") { throw "Explorer context menu command is incomplete: $ctxCmd" }
$u2 = Start-Process -FilePath (Join-Path $app "unins000.exe") -ArgumentList "/VERYSILENT","/SUPPRESSMSGBOXES","/NORESTART" -Wait -PassThru
if ($u2.ExitCode -ne 0) { throw "Silent uninstall after PATH install failed: $($u2.ExitCode)" }
$pathClean = Get-ItemPropertyValue -Path "HKCU:\Environment" -Name Path -ErrorAction SilentlyContinue
if ($pathClean -like "*$app*") { throw "Uninstall left application directory in user PATH" }
if (Test-Path $ctxKey) { throw "Uninstall left Explorer context menu key" }
Write-Host "Windows portable, installer and daemon checks passed"
