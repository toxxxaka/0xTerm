param(
  [Parameter(Mandatory = $true)][string]$BaselineInstaller,
  [Parameter(Mandatory = $true)][string]$TargetInstaller,
  [Parameter(Mandatory = $true)][string]$ManifestPath,
  [Parameter(Mandatory = $true)][string]$Helper,
  [string]$WorkDir = ""
)
# Real Inno Setup installer validation on Windows CI. Covers:
#  A. fixed v1.0.11 helper + production-signed v1.0.11 manifest + real installer
#     over installed v1.0.10 in a path with spaces and non-ASCII characters;
#  B. legacy v1.0.10 helper (which lacks the helper staging fix) updating to
#     v1.0.11 through the real installer's silent-upgrade relaunch fallback.
$ErrorActionPreference = "Stop"
if (-not (Test-Path $BaselineInstaller)) { throw "baseline installer missing: $BaselineInstaller" }
if (-not (Test-Path $TargetInstaller)) { throw "target installer missing: $TargetInstaller" }
if (-not (Test-Path $ManifestPath)) { throw "manifest missing: $ManifestPath" }
if (-not (Test-Path $Helper)) { throw "helper missing: $Helper" }
if (-not $WorkDir) { $WorkDir = Join-Path $env:RUNNER_TEMP ("0xterm-real-updater-" + [Guid]::NewGuid().ToString("N")) }
New-Item -ItemType Directory -Force -Path $WorkDir | Out-Null
$manifest = Get-Content $ManifestPath -Raw | ConvertFrom-Json
$targetVersion = "$($manifest.version)"
$baselineVersion = "1.0.10"
if ($targetVersion -ne "1.0.11") { throw "unexpected target manifest version: $targetVersion" }
if ($manifest.sha256 -ne (Get-FileHash $TargetInstaller -Algorithm SHA256).Hash.ToLowerInvariant()) { throw "target installer does not match signed manifest hash" }
if ($manifest.size -ne (Get-Item $TargetInstaller).Length) { throw "target installer size does not match manifest" }

function Stop-AppsUnder([string]$dir) {
  Get-Process -Name "0xTerm","xterm","xtermd","xterm-update-helper" -ErrorAction SilentlyContinue |
    Where-Object { $_.Path -and $_.Path.StartsWith($dir, [System.StringComparison]::OrdinalIgnoreCase) } |
    ForEach-Object { Stop-Process -Id $_.Id -Force -ErrorAction SilentlyContinue }
  Start-Sleep -Milliseconds 400
}
function Invoke-Python { & python @args; if ($LASTEXITCODE -ne 0) { throw "python failed with exit $LASTEXITCODE" } }
function Invoke-VersionRaw([string]$exe) {
  if (-not (Test-Path $exe)) { throw "executable missing: $exe" }
  $tag = [Guid]::NewGuid().ToString("N")
  $out = Join-Path $WorkDir "ver-out-$tag.txt"
  $err = Join-Path $WorkDir "ver-err-$tag.txt"
  $p = Start-Process -FilePath $exe -ArgumentList "--version" -Wait -PassThru -RedirectStandardOutput $out -RedirectStandardError $err
  $stdout = if (Test-Path $out) { Get-Content $out -Raw } else { "" }
  $stderr = if (Test-Path $err) { Get-Content $err -Raw } else { "" }
  if ($null -eq $stdout) { $stdout = "" }
  if ($null -eq $stderr) { $stderr = "" }
  if ($p.ExitCode -ne 0) { throw "installed 0xTerm.exe --version failed exit=$($p.ExitCode) out='$($stdout.Trim())' err='$($stderr.Trim())'" }
  return "$stdout$stderr".Trim()
}
function Get-Version([string]$dir) {
  return Invoke-VersionRaw (Join-Path $dir "0xTerm.exe")
}
function Install-Baseline([string]$dir, [string]$tag) {
  $log = Join-Path $WorkDir "$tag-baseline-install.log"
  $p = Start-Process -FilePath $BaselineInstaller -Wait -PassThru -ArgumentList @(
    "/VERYSILENT", "/SUPPRESSMSGBOXES", "/NORESTART", "/NORELAUNCH", "/SP-",
    "/CLOSEAPPLICATIONS", "/RESTARTAPPLICATIONS=no", "/DIR=`"$dir`"", "/LOG=`"$log`""
  )
  if ($p.ExitCode -ne 0) { throw "$tag baseline installer failed exit $($p.ExitCode); log: $(Get-Content $log -Raw -ErrorAction SilentlyContinue)" }
  $v = Get-Version $dir
  if ($v -ne "0xTerm $baselineVersion") { throw "$tag baseline version mismatch: '$v'" }
}
function Write-Plan([string]$dir, [string]$outPath, [string]$resultPath, [string]$installLog) {
  $env:PLAN_MANIFEST = $ManifestPath
  $env:PLAN_INSTALLER = $TargetInstaller
  $env:PLAN_INSTALL_DIR = $dir
  $env:PLAN_OUT = $outPath
  $env:PLAN_RESULT = $resultPath
  $env:PLAN_LOG = $installLog
  $env:PLAN_ROLLBACK = (Join-Path $WorkDir ("rollback-" + [Guid]::NewGuid().ToString("N")))
  $env:PLAN_HELPER = $Helper
  $script = @'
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
  $planPy = Join-Path $WorkDir "make-plan.py"
  Set-Content -Path $planPy -Value $script -Encoding UTF8
  Invoke-Python $planPy
}
function Wait-ForGuiProcess([string]$dir, [int]$seconds = 20) {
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

$appdata = Join-Path $env:APPDATA "0xTerm"
New-Item -ItemType Directory -Force -Path $appdata | Out-Null
$sentinel = Join-Path $appdata "real-updater-sentinel.json"
Set-Content -Path $sentinel -Value '{"keep":"0xTerm-user-config"}' -Encoding UTF8

# ---------- Scenario A: fixed helper + production-signed manifest ----------
Write-Host "::notice title=RealUpdater::STEP: Scenario A baseline install"
$fixDir = Join-Path $WorkDir "0xTerm Fixed Тест Каталог"
Install-Baseline $fixDir "fixed"
$planA = Join-Path $WorkDir "plan-fixed.json"
$resultA = Join-Path $WorkDir "fixed-result.json"
$logA = Join-Path $WorkDir "fixed-install.log"
Write-Plan $fixDir $planA $resultA $logA
Write-Host "::notice title=RealUpdater::STEP: Scenario A fixed helper apply"
$p = Start-Process -FilePath $Helper -ArgumentList @("--plan", "`"$planA`"") -PassThru
if (-not $p.WaitForExit(180000)) { Stop-Process -Id $p.Id -Force -ErrorAction SilentlyContinue; throw "fixed helper did not exit within 180s" }
$resA = if (Test-Path $resultA) { Get-Content $resultA -Raw | ConvertFrom-Json } else { $null }
if ($p.ExitCode -ne 0 -or -not $resA -or $resA.status -ne "applied") {
  $resText = if (Test-Path $resultA) { (Get-Content $resultA -Raw) -replace "\r?\n", " " } else { "<missing>" }
  $hl = Join-Path $WorkDir "updater.log"
  $hlText = if (Test-Path $hl) { ((Get-Content $hl -Tail 30) -join " | ") } else { "<no helper log>" }
  $instLog = if (Test-Path $logA) { ((Get-Content $logA -Tail 30) -join " | ") } else { "<no installer log>" }
  $msg = "fixed helper failed: exit=$($p.ExitCode) result=$resText helperlog=$hlText installerlog=$instLog"
  $msg = $msg -replace "\r?\n", " "
  if ($msg.Length -gt 3000) { $msg = $msg.Substring(0, 3000) }
  throw $msg
}
$vA = Get-Version $fixDir
if ($vA -ne "0xTerm $targetVersion") { throw "fixed helper installed version mismatch: $vA" }
if ("$($resA.detail)" -notmatch "updated app started") { throw "fixed helper did not confirm restart: $($resA.detail)" }
Write-Host "::notice title=RealUpdater::STEP: Scenario A waiting for relaunched GUI"
$guiA = Wait-ForGuiProcess $fixDir 15
if (-not $guiA) { throw "fixed helper update did not leave a running 0xTerm.exe process under $fixDir" }
if (-not (Test-Path $sentinel) -or (Get-Content $sentinel -Raw).Trim() -ne '{"keep":"0xTerm-user-config"}') { throw "fixed helper update changed user config" }
$uplog = Join-Path $WorkDir "updater.log"
if (-not (Test-Path $uplog)) { throw "persistent updater.log missing after GUI-safe update" }
foreach ($phase in @("helper_start","verify_manifest","stage_installer","backup","installer_launch","installer_exit","verify_version","verified","restart")) {
  if (-not (Select-String -Path $uplog -SimpleMatch "phase $phase" -Quiet)) { throw "updater.log missing phase $phase" }
}
Stop-AppsUnder $fixDir
Write-Host "PASS Scenario A: fixed helper + real Inno v$targetVersion installer, spaces/Unicode path, restart, version, config, persistent log"

# ---------- Scenario B: legacy published v1.0.10 helper fallback ----------
Write-Host "::notice title=RealUpdater::STEP: Scenario B baseline install"
$legacyDir = Join-Path $WorkDir "0xTerm Legacy Тест Каталог"
Install-Baseline $legacyDir "legacy"
$legacyHelper = Join-Path $legacyDir "xterm-update-helper.exe"
if (-not (Test-Path $legacyHelper)) { throw "installed legacy helper missing at $legacyHelper" }
$planB = Join-Path $WorkDir "plan-legacy.json"
$resultB = Join-Path $WorkDir "legacy-result.json"
$logB = Join-Path $WorkDir "legacy-install.log"
$env:PLAN_HELPER = $legacyHelper
Write-Plan $legacyDir $planB $resultB $logB
Write-Host "::notice title=RealUpdater::STEP: Scenario B legacy helper apply"
$pB = Start-Process -FilePath $legacyHelper -ArgumentList @("--plan", "`"$planB`"") -RedirectStandardOutput (Join-Path $WorkDir "legacy-helper.out") -RedirectStandardError (Join-Path $WorkDir "legacy-helper.err") -PassThru
$deadline = (Get-Date).AddSeconds(150)
$installed = $false
while ((Get-Date) -lt $deadline) {
  $ver = $null
  try { $ver = Invoke-VersionRaw (Join-Path $legacyDir "0xTerm.exe") } catch { $ver = $null }
  if ($ver -eq "0xTerm $targetVersion") { $installed = $true; break }
  if ($pB.HasExited -and -not (Get-Process -Name "0xTerm" -ErrorAction SilentlyContinue | Where-Object { $_.Path -and $_.Path.StartsWith($legacyDir, [System.StringComparison]::OrdinalIgnoreCase) })) {
    Start-Sleep -Seconds 2
    try { $ver = Invoke-VersionRaw (Join-Path $legacyDir "0xTerm.exe") } catch { $ver = $null }
    if ($ver -eq "0xTerm $targetVersion") { $installed = $true }
    break
  }
  Start-Sleep -Milliseconds 500
}
if (-not $installed) {
  $resB = if (Test-Path $resultB) { Get-Content $resultB -Raw } else { "<missing>" }
  throw "legacy v1.0.10 helper did not complete real v$targetVersion install; result=$resB bytelen=$(if (Test-Path $logB) { (Get-Item $logB).Length } else { 0 })"
}
Write-Host "::notice title=RealUpdater::STEP: Scenario B waiting for relaunched GUI"
$guiB = Wait-ForGuiProcess $legacyDir 20
if (-not $guiB) {
  $resB = if (Test-Path $resultB) { Get-Content $resultB -Raw } else { "<missing>" }
  throw "legacy v1.0.10 updater installed v$targetVersion but did not relaunch 0xTerm; result=$resB"
}
if (-not (Test-Path $sentinel) -or (Get-Content $sentinel -Raw).Trim() -ne '{"keep":"0xTerm-user-config"}') { throw "legacy helper update changed user config" }
Stop-AppsUnder $legacyDir
if ($pB -and -not $pB.HasExited) { Stop-Process -Id $pB.Id -Force -ErrorAction SilentlyContinue }
Write-Host "PASS Scenario B: legacy published v1.0.10 helper -> real Inno v$targetVersion installer (silent-upgrade relaunch fallback), version, config, GUI running"
Write-Host "windows-real-updater-ok"
