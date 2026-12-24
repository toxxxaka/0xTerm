param(
  [Parameter(Mandatory = $true)][string]$BaselineInstaller,
  [Parameter(Mandatory = $true)][string]$TargetInstaller,
  [Parameter(Mandatory = $true)][string]$ManifestPath,
  [string]$WorkDir = ""
)
# Real production v1.0.12 -> v1.0.13 validation on Windows:
#  - verify downloaded public release assets against the signed manifest;
#  - install the real published v1.0.12 Inno Setup installer;
#  - launch the installed v1.0.12 production GUI with the Stable channel and
#    verify it discovers v1.0.13 through the real GitHub Releases API (log);
#  - shut the v1.0.12 GUI down cleanly;
#  - run the installed v1.0.12 production update helper with the production
#    signed v1.0.13 manifest and real published v1.0.13 Inno Setup installer;
#  - verify version, restart, user configuration preservation and updater log.
$ErrorActionPreference = "Stop"
function Die([string]$message) { throw $message }
if (-not (Test-Path $BaselineInstaller)) { Die "baseline installer missing: $BaselineInstaller" }
if (-not (Test-Path $TargetInstaller)) { Die "target installer missing: $TargetInstaller" }
if (-not (Test-Path $ManifestPath)) { Die "manifest missing: $ManifestPath" }
if (-not $WorkDir) { $WorkDir = Join-Path $env:RUNNER_TEMP ("0xterm-production-upgrade-" + [Guid]::NewGuid().ToString("N")) }
New-Item -ItemType Directory -Force -Path $WorkDir | Out-Null
$manifest = Get-Content $ManifestPath -Raw | ConvertFrom-Json
if ("$($manifest.version)" -ne "1.0.13") { Die "unexpected target manifest version: $($manifest.version)" }
if ("$($manifest.channel)" -ne "stable") { Die "unexpected target manifest channel: $($manifest.channel)" }
if ("$($manifest.platform)" -ne "windows" -or "$($manifest.arch)" -ne "x86_64") { Die "unexpected manifest target" }
$baseHash = (Get-FileHash $BaselineInstaller -Algorithm SHA256).Hash.ToLowerInvariant()
if ($baseHash -ne "d4786581d2cc7eb6213c0f06e73bbb2f16a153c2860af284700eb8eb841ea26b") { Die "v1.0.12 baseline installer digest mismatch: $baseHash" }
$targetHash = (Get-FileHash $TargetInstaller -Algorithm SHA256).Hash.ToLowerInvariant()
if ($targetHash -ne $manifest.sha256) { Die "v1.0.13 installer does not match signed manifest hash ($targetHash vs $($manifest.sha256))" }
if ((Get-Item $TargetInstaller).Length -ne $manifest.size) { Die "v1.0.13 installer size does not match signed manifest" }
$manifestName = Split-Path -Leaf $ManifestPath
if ($manifestName -ne "0xTerm-v1.0.13-windows-x64-update.json") { Die "manifest filename mismatch: $manifestName" }
Write-Host "Verified public release assets: v1.0.12 sha256=$baseHash; v1.0.13 sha256=$targetHash; manifest release_id=$($manifest.release_id)"

function Invoke-Cli([string]$exe, [string[]]$arguments) {
  $tag = [Guid]::NewGuid().ToString("N")
  $out = Join-Path $WorkDir "cli-out-$tag.txt"
  $err = Join-Path $WorkDir "cli-err-$tag.txt"
  $p = Start-Process -FilePath $exe -ArgumentList $arguments -Wait -PassThru -RedirectStandardOutput $out -RedirectStandardError $err
  $stdout = if (Test-Path $out) { Get-Content $out -Raw } else { "" }
  $stderr = if (Test-Path $err) { Get-Content $err -Raw } else { "" }
  if ($null -eq $stdout) { $stdout = "" }
  if ($null -eq $stderr) { $stderr = "" }
  if ($p.ExitCode -ne 0) { Die "$exe $($arguments -join ' ') failed exit=$($p.ExitCode) out='$($stdout.Trim())' err='$($stderr.Trim())'" }
  return "$stdout$stderr".Trim()
}
function Get-InstalledVersion([string]$dir) {
  $exe = Join-Path $dir "0xTerm.exe"
  if (-not (Test-Path $exe)) { Die "installed 0xTerm.exe missing: $exe" }
  return Invoke-Cli $exe @("--version")
}
function Stop-AppsUnder([string]$dir) {
  Get-Process -Name "0xTerm","xterm","xtermd","xterm-update-helper" -ErrorAction SilentlyContinue |
    Where-Object { $_.Path -and $_.Path.StartsWith($dir, [System.StringComparison]::OrdinalIgnoreCase) } |
    ForEach-Object { Stop-Process -Id $_.Id -Force -ErrorAction SilentlyContinue }
  Start-Sleep -Milliseconds 500
}
function Wait-ForGuiProcess([string]$dir, [int]$seconds = 25) {
  $deadline = (Get-Date).AddSeconds($seconds)
  while ((Get-Date) -lt $deadline) {
    $p = Get-Process -Name "0xTerm" -ErrorAction SilentlyContinue |
      Where-Object { $_.Path -and $_.Path.StartsWith($dir, [System.StringComparison]::OrdinalIgnoreCase) } |
      Select-Object -First 1
    if ($p) { return $p }
    Start-Sleep -Milliseconds 250
  }
  return $null
}

$installDir = Join-Path $env:LOCALAPPDATA "Programs\0xTerm"
$configRoot = Join-Path $env:APPDATA "0xTerm"
$localRoot = Join-Path $env:LOCALAPPDATA "0xTerm"
# Ensure a clean isolated user state for this runner.
Stop-AppsUnder $installDir
foreach ($p in @($configRoot, $localRoot)) {
  if (Test-Path $p) { Remove-Item -Recurse -Force $p -ErrorAction SilentlyContinue }
}
New-Item -ItemType Directory -Force -Path $configRoot | Out-Null

Write-Host "::notice title=ProductionUpgrade::STEP: Installing published v1.0.12 real Inno Setup installer"
$installLog = Join-Path $WorkDir "v1.0.12-install.log"
$p = Start-Process -FilePath $BaselineInstaller -Wait -PassThru -ArgumentList @(
  "/VERYSILENT", "/SUPPRESSMSGBOXES", "/NORESTART", "/NORELAUNCH",
  "/DIR=`"$installDir`"", "/LOG=`"$installLog`""
)
if ($p.ExitCode -ne 0) { Die "v1.0.12 installer failed exit=$($p.ExitCode) log=$(Get-Content $installLog -Raw -ErrorAction SilentlyContinue)" }
$v0 = Get-InstalledVersion $installDir
if ($v0 -ne "0xTerm 1.0.12") { Die "expected installed v1.0.12, got '$v0'" }
$helper = Join-Path $installDir "xterm-update-helper.exe"
if (-not (Test-Path $helper)) { Die "installed v1.0.12 update helper missing: $helper" }
Write-Host "Installed real v1.0.12 at $installDir ($v0)"

# User configuration sentinel and Stable channel for discovery.
$sentinel = Join-Path $configRoot "production-upgrade-sentinel.json"
Set-Content -Path $sentinel -Encoding utf8NoBOM -Value '{"keep":"0xTerm-v1.0.12-user-config","nested":{"ok":true}}'
$prefsPath = Join-Path $configRoot "preferences.json"
$prefsJson = '{"appearance":{"english":true,"close_behavior":2},"updates":{"auto":true,"every_hours":24,"channel":"stable","auto_download":false,"install_on_exit":false}}'
Set-Content -Path $prefsPath -Encoding utf8NoBOM -Value $prefsJson
$prefsHashBefore = (Get-FileHash $prefsPath -Algorithm SHA256).Hash

Write-Host "::notice title=ProductionUpgrade::STEP: v1.0.12 production GUI discovers v1.0.13 via real GitHub Releases API (Stable channel)"
$appLog = Join-Path $localRoot "logs\application.log"
$gui = Start-Process -FilePath (Join-Path $installDir "0xTerm.exe") -WorkingDirectory $installDir -PassThru
$guiPid = $gui.Id
$deadline = (Get-Date).AddSeconds(35)
while ((Get-Date) -lt $deadline) {
  if ($gui.HasExited) {
    $tail = if (Test-Path $appLog) { (Get-Content $appLog -Tail 40) -join "`n" } else { "<no application.log>" }
    Die "installed v1.0.12 GUI exited before creating a window (code $($gui.ExitCode)): $tail"
  }
  $proc = Get-Process -Id $guiPid -ErrorAction SilentlyContinue
  if ($proc) { $proc.Refresh(); if ($proc.MainWindowHandle -ne [IntPtr]::Zero) { break } }
  Start-Sleep -Milliseconds 250
}
$proc = Get-Process -Id $guiPid -ErrorAction SilentlyContinue
if (-not $proc -or $proc.MainWindowHandle -eq [IntPtr]::Zero) { Die "installed v1.0.12 GUI did not create a window" }
Write-Host "v1.0.12 production GUI window created pid=$guiPid"
$discovered = $false
$failedLine = $null
$deadline = (Get-Date).AddSeconds(90)
while ((Get-Date) -lt $deadline) {
  if (Test-Path $appLog) {
    $lines = @(Get-Content $appLog -ErrorAction SilentlyContinue)
    $hit = @($lines | Where-Object { $_ -match 'event=auto\.available' -and $_ -match 'version=1\.0\.13' })
    if ($hit.Count -gt 0) {
      $discovered = $true
      $hit | Set-Content -Path (Join-Path $WorkDir "v1.0.12-discovery.log") -Encoding utf8NoBOM
      Write-Host "DISCOVERY: $($hit[0])"
      break
    }
    $failed = @($lines | Where-Object { $_ -match 'event=auto\.failed' })
    if ($failed.Count -gt 0) { $failedLine = $failed[-1] }
  }
  if ($gui.HasExited) {
    $tail = if (Test-Path $appLog) { (Get-Content $appLog -Tail 40) -join "`n" } else { "<no application.log>" }
    Die "installed v1.0.12 GUI exited during discovery check: $tail"
  }
  Start-Sleep -Milliseconds 500
}
if (-not $discovered) {
  $tail = if (Test-Path $appLog) { (Get-Content $appLog -Tail 60) -join "`n" } else { "<no application.log>" }
  Die "installed v1.0.12 production updater did not discover signed v1.0.13 through real GitHub Releases API on Stable channel (failed=$failedLine): $tail"
}
if (-not (Test-Path $sentinel) -or (Get-Content $sentinel -Raw).Trim() -ne '{"keep":"0xTerm-v1.0.12-user-config","nested":{"ok":true}}') {
  Die "v1.0.12 discovery modified user configuration"
}

Write-Host "::notice title=ProductionUpgrade::STEP: Gracefully shutting down v1.0.12 GUI"
$gui.Refresh()
if (-not $gui.CloseMainWindow()) { Stop-Process -Id $guiPid -Force -ErrorAction SilentlyContinue; Die "could not close v1.0.12 GUI window" }
if (-not $gui.WaitForExit(15000)) { Stop-Process -Id $guiPid -Force -ErrorAction SilentlyContinue; Die "v1.0.12 GUI did not exit within 15s" }
$exitCode = $null
try { $gui.Refresh(); $exitCode = $gui.ExitCode } catch {}
if ($null -ne $exitCode -and $exitCode -ne 0) { Die "v1.0.12 GUI exit code $exitCode" }
Write-Host "v1.0.12 GUI exited (code=$(if ($null -eq $exitCode) { 'unavailable' } else { $exitCode }))"
try { Invoke-Cli (Join-Path $installDir "0xTerm.exe") @("--stop-daemon") | Out-Null } catch {}
Start-Sleep -Milliseconds 800
Stop-AppsUnder $installDir
Write-Host "v1.0.12 GUI/daemon shut down cleanly"

# Build the production pending-install plan consumed by the installed v1.0.12 helper.
$planPath = Join-Path $WorkDir "plan-production-1.0.13.json"
$resultPath = Join-Path $configRoot "updates\last-result.json"
$installLogTarget = Join-Path $configRoot "updates\install-1.0.13.log"
$rollbackDir = Join-Path $configRoot "updates\rollback\1.0.13"
New-Item -ItemType Directory -Force -Path (Join-Path $configRoot "updates") | Out-Null
$env:PLAN_MANIFEST = $ManifestPath
$env:PLAN_INSTALLER = $TargetInstaller
$env:PLAN_INSTALL_DIR = $installDir
$env:PLAN_OUT = $planPath
$env:PLAN_RESULT = $resultPath
$env:PLAN_LOG = $installLogTarget
$env:PLAN_ROLLBACK = $rollbackDir
$planPy = @'
import hashlib, json, os, pathlib, time
FIELDS = ["schema","version","channel","platform","arch","package_type","filename","size","sha256","release_id","release_url","published_at","notes","min_version"]
m = json.loads(pathlib.Path(os.environ["PLAN_MANIFEST"]).read_text(encoding="utf-8"))
payload = json.dumps({k: m[k] for k in FIELDS}, separators=(",", ":"), ensure_ascii=False)
installer = pathlib.Path(os.environ["PLAN_INSTALLER"])
data = installer.read_bytes()
install_dir = pathlib.Path(os.environ["PLAN_INSTALL_DIR"])
plan = {
  "schema": 1, "version": m["version"],
  "installer_path": str(installer),
  "installer_sha256": hashlib.sha256(data).hexdigest(),
  "installer_size": len(data),
  "install_dir": str(install_dir),
  "app_exe": str(install_dir / "0xTerm.exe"),
  "wait_pid": 0, "restart": True,
  "rollback_dir": os.environ["PLAN_ROLLBACK"],
  "log_path": os.environ["PLAN_LOG"],
  "result_path": os.environ["PLAN_RESULT"],
  "created": int(time.time()),
  "manifest_payload": payload,
  "manifest_signature": m["signature"],
}
pathlib.Path(os.environ["PLAN_OUT"]).write_text(json.dumps(plan, indent=2), encoding="utf-8")
'@
$planScript = Join-Path $WorkDir "make-production-plan.py"
Set-Content -Path $planScript -Encoding utf8NoBOM -Value $planPy
& python $planScript
if ($LASTEXITCODE -ne 0) { Die "plan generation failed" }

# The production GUI stages the installed helper outside the installation
# directory before launching it (spawn_helper in v1.0.12), so the Inno Setup
# Restart Manager cannot terminate the helper while replacing installed files.
$stageDir = Join-Path $configRoot ("updates\helper\ci-" + [Guid]::NewGuid().ToString("N"))
New-Item -ItemType Directory -Force -Path $stageDir | Out-Null
$stagedHelper = Join-Path $stageDir "xterm-update-helper.exe"
Copy-Item $helper $stagedHelper -Force
$leftover = @(Get-Process -Name "0xTerm","xterm","xtermd","xterm-update-helper" -ErrorAction SilentlyContinue |
  Where-Object { $_.Path -and $_.Path.StartsWith($installDir, [System.StringComparison]::OrdinalIgnoreCase) })
if ($leftover.Count -gt 0) { Die ("processes still running under install dir before update: " + (($leftover | ForEach-Object { "$($_.Name):$($_.Id) $($_.Path)" }) -join "; ")) }
Write-Host "::notice title=ProductionUpgrade::STEP: Running installed v1.0.12 production helper (staged outside install dir) against real v1.0.13 Inno Setup installer"
$oldPid = $guiPid
$p = Start-Process -FilePath $stagedHelper -ArgumentList @("--plan", "`"$planPath`"") -PassThru
if (-not $p.WaitForExit(180000)) {
  Stop-Process -Id $p.Id -Force -ErrorAction SilentlyContinue
  Die "v1.0.12 production helper did not finish within 180s"
}
$res = if (Test-Path $resultPath) { Get-Content $resultPath -Raw | ConvertFrom-Json } else { $null }
if ($p.ExitCode -ne 0 -or -not $res -or $res.status -ne "applied") {
  $resText = if (Test-Path $resultPath) { (Get-Content $resultPath -Raw) -replace "\r?\n", " " } else { "<missing>" }
  $ulog = Join-Path $configRoot "updates\updater.log"
  $ulogText = if (Test-Path $ulog) { ((Get-Content $ulog -Tail 60) -join " | ") } else { "<no updater.log>" }
  $instLogText = if (Test-Path $installLogTarget) { ((Get-Content $installLogTarget -Tail 80) -join " | ") } else { "<no installer log>" }
  $msg = "production helper upgrade failed: exit=$($p.ExitCode) result=$resText updaterlog=$ulogText installerlog=$instLogText"
  $msg = ($msg -replace "\r?\n", " ")
  if ($msg.Length -gt 4000) { $msg = $msg.Substring(0, 4000) }
  Die $msg
}
Write-Host "Production helper result: $(Get-Content $resultPath -Raw)"
if ("$($res.detail)" -notmatch "updated app started") { Die "production helper did not confirm restart: $($res.detail)" }

$v1 = Get-InstalledVersion $installDir
if ($v1 -ne "0xTerm 1.0.13") { Die "installed version after production upgrade mismatch: '$v1'" }
if (-not (Test-Path $sentinel) -or (Get-Content $sentinel -Raw).Trim() -ne '{"keep":"0xTerm-v1.0.12-user-config","nested":{"ok":true}}') {
  Die "v1.0.12 -> v1.0.13 upgrade changed user configuration sentinel"
}
$prefsHashAfter = (Get-FileHash $prefsPath -Algorithm SHA256).Hash
if ($prefsHashAfter -ne $prefsHashBefore) { Die "upgrade changed user preferences.json ($prefsHashBefore -> $prefsHashAfter)" }
Write-Host "::notice title=ProductionUpgrade::STEP: Waiting for restarted v1.0.13 GUI"
$newGui = Wait-ForGuiProcess $installDir 25
if (-not $newGui) { Die "upgrade did not leave a restarted v1.0.13 0xTerm.exe GUI process" }
if ($newGui.Id -eq $oldPid) { Die "restarted GUI pid unexpectedly equals old pid" }
Write-Host "Restarted GUI: pid=$($newGui.Id) version=$(Get-InstalledVersion $installDir)"

$upFlows = Join-Path $configRoot "updates\updater.log"
if (-not (Test-Path $upFlows)) { Die "production updater.log missing" }
foreach ($phase in @("helper_start","verify_manifest","lock","verify_installer","wait_gui_exit","stage_installer","backup","installer_launch","installer_exit","verify_version","verified","restart")) {
  if (-not (Select-String -Path $upFlows -SimpleMatch "phase $phase" -Quiet)) { Die "updater.log missing phase ${phase}: $(Get-Content $upFlows -Raw)" }
}
$exitLine = (Select-String -Path $upFlows -SimpleMatch "phase installer_exit" | Select-Object -Last 1).Line
if ($exitLine -notmatch "code=Some\(0\) success=true") { Die "updater.log installer_exit did not report success: $exitLine" }
if (-not (Select-String -Path $upFlows -SimpleMatch "result applied" -Quiet)) { Die "updater.log missing result applied" }
if (-not (Test-Path $installLogTarget) -or (Get-Item $installLogTarget).Length -le 0) { Die "Inno Setup install log missing: $installLogTarget" }
Copy-Item $upFlows (Join-Path $WorkDir "updater.log") -Force
Copy-Item $installLogTarget (Join-Path $WorkDir "install-1.0.13.log") -Force
Copy-Item $resultPath (Join-Path $WorkDir "last-result.json") -Force
Stop-AppsUnder $installDir
Write-Host "PASS production v1.0.12 -> v1.0.13 discovery, shutdown, real Inno installer, restart, version and config preservation"
Write-Host "production-upgrade-ci-ok"
