param(
  [Parameter(Mandatory = $true)][string]$BaselineInstaller,
  [Parameter(Mandatory = $true)][string]$TargetInstaller,
  [Parameter(Mandatory = $true)][string]$BaselineVersion,
  [Parameter(Mandatory = $true)][string]$TargetVersion,
  [Parameter(Mandatory = $true)][string]$E2EXterm,
  [Parameter(Mandatory = $true)][string]$E2EHelper,
  [Parameter(Mandatory = $true)][string]$TestKeyFile,
  [string]$WorkDir = ""
)
# REAL INSTALLER updater validation for 0xTerm on Windows 11.
# Uses the production Inno Setup installers (not fake installer stubs), a
# loopback-only update endpoint and an isolated test Ed25519 key compiled into
# an `updater-e2e` build. Never publishes anything to GitHub.
#
# Build isolated inputs (on a Windows 11 test machine):
#   1. Baseline installer: release v1.0.10 built with scripts/package-windows.ps1.
#   2. Target installer: build from a temporary COPY of the repository with
#      Cargo.toml workspace version set to e.g. 1.0.11 (do NOT bump/commit the
#      production tree); run scripts/package-windows.ps1 -Version 1.0.11.
#   3. updater-e2e binaries with an ephemeral test key:
#        $env:XTERM_UPDATE_PUBKEY_E2E = <hex public key>
#        cargo build --features updater-e2e --bin xterm --bin xterm-update-helper
#      (a throwaway test key; the production key in release builds is untouched)
#   4. Generate a throwaway PKCS#8 Ed25519 key PEM and pass it as -TestKeyFile.
# Then:
#   pwsh -File scripts/validate-updater-windows.ps1 ...
$ErrorActionPreference = "Stop"
if (-not (Test-Path $BaselineInstaller)) { throw "baseline installer missing: $BaselineInstaller" }
if (-not (Test-Path $TargetInstaller)) { throw "target installer missing: $TargetInstaller" }
if (-not (Test-Path $E2EXterm)) { throw "updater-e2e xterm missing: $E2EXterm" }
if (-not (Test-Path $E2EHelper)) { throw "updater-e2e helper missing: $E2EHelper" }
if (-not (Test-Path $TestKeyFile)) { throw "test signing key missing: $TestKeyFile" }
if (-not $WorkDir) { $WorkDir = Join-Path $env:TEMP ("0xterm-real-updater-" + [Guid]::NewGuid().ToString("N")) }
New-Item -ItemType Directory -Force -Path $WorkDir | Out-Null
$cfgRoot = Join-Path $WorkDir "appdata"
$install = Join-Path $WorkDir "install"
$state = Join-Path $WorkDir "state"
$runner = Join-Path $WorkDir "runner"
New-Item -ItemType Directory -Force -Path $cfgRoot, $install, $state, $runner | Out-Null
Copy-Item $E2EXterm (Join-Path $runner "xterm.exe")
Copy-Item $E2EHelper (Join-Path $runner "xterm-update-helper.exe")

# 1. Silent install of the real baseline Inno Setup installer into an isolated folder.
$p = Start-Process -FilePath $BaselineInstaller -Wait -PassThru -ArgumentList @(
  "/VERYSILENT", "/SUPPRESSMSGBOXES", "/NORESTART", "/NORELAUNCH", "/SP-",
  "/CLOSEAPPLICATIONS", "/RESTARTAPPLICATIONS=no", "/DIR=$install",
  "/LOG=$WorkDir\baseline-install.log"
)
if ($p.ExitCode -ne 0) { throw "baseline installer exited with $($p.ExitCode)" }
$installed = & (Join-Path $install "0xTerm.exe") --version
if ("$installed".Trim() -ne "0xTerm $BaselineVersion") { throw "baseline version mismatch: $installed" }
$marker = Join-Path $cfgRoot "xterm-rs\marker-settings.json"
New-Item -ItemType Directory -Force -Path (Split-Path $marker) | Out-Null
Set-Content -Path $marker -Value '{"preserved":true}' -Encoding UTF8

function Invoke-Python { & python @args; if ($LASTEXITCODE -ne 0) { throw "python failed: $LASTEXITCODE" } }
$manifestPy = Join-Path $state "unsigned.json"
$signed = Join-Path $state "signed.json"
$notes = Join-Path $state "notes.txt"
Set-Content -Path $notes -Value "isolated real-installer validation" -Encoding UTF8
$targetSize = (Get-Item $TargetInstaller).Length
Invoke-Python scripts/make-update-manifest.py --version $TargetVersion --channel pre --platform windows --arch x86_64 `
  --package-type windows-inno-installer --artifact $TargetInstaller --release-id 424242 `
  --release-url "https://github.com/toxxxaka/0xTerm/releases/tag/v$TargetVersion" `
  --published-at "2026-12-23T00:00:00Z" --notes-file $notes --min-version 1.0.0 --out $manifestPy
Invoke-Python scripts/sign-update-manifest.py --key $TestKeyFile --in $manifestPy --out $signed
$installerCopy = Join-Path $state "installer.exe"
Copy-Item $TargetInstaller $installerCopy
$manifestName = "0xTerm-v$TargetVersion-windows-x64-update.json"
$installerName = "0xTerm-v$TargetVersion-windows-x64-setup.exe"
Copy-Item $signed (Join-Path $state $manifestName)
Copy-Item $installerCopy (Join-Path $state $installerName)

$serverPy = Join-Path $state "server.py"
@'
import http.server, pathlib, socketserver, sys, json
state = pathlib.Path(sys.argv[1]); portfile = pathlib.Path(sys.argv[2])
class H(http.server.BaseHTTPRequestHandler):
    def log_message(self, *a): pass
    def do_GET(self):
        path = self.path.split("?", 1)[0]
        if path == "/releases":
            data = (state / "releases.json").read_bytes()
        elif path.endswith("-update.json") or path.endswith("-setup.exe"):
            data = (state / path.rsplit("/", 1)[-1]).read_bytes()
        else:
            self.send_response(404); self.end_headers(); return
        self.send_response(200); self.send_header("Content-Length", str(len(data))); self.end_headers(); self.wfile.write(data)
class S(socketserver.ThreadingTCPServer):
    allow_reuse_address = True; daemon_threads = True
with S(("127.0.0.1", 0), H) as srv:
    portfile.write_text(str(srv.server_address[1])); srv.serve_forever()
'@ | Set-Content -Path $serverPy -Encoding UTF8
$portFile = Join-Path $state "port.txt"
$server = Start-Process python -ArgumentList @("-u", $serverPy, $state, $portFile) -WindowStyle Hidden -PassThru
try {
  for ($i = 0; $i -lt 100 -and -not (Test-Path $portFile); $i++) { Start-Sleep -Milliseconds 100 }
  if (-not (Test-Path $portFile)) { throw "mock server failed to start" }
  $port = (Get-Content $portFile -Raw).Trim()
  $release = @([ordered]@{
    tag_name = "v$TargetVersion"; name = "v$TargetVersion isolated real-installer validation"; prerelease = $true; draft = $false
    body = "isolated"; html_url = "https://github.com/toxxxaka/0xTerm/releases/tag/v$TargetVersion"
    published_at = "2026-12-23T00:00:00Z"; id = 424242
    assets = @(
      [ordered]@{ name = $manifestName; browser_download_url = "http://127.0.0.1:$port/$manifestName"; size = (Get-Item (Join-Path $state $manifestName)).Length },
      [ordered]@{ name = $installerName; browser_download_url = "http://127.0.0.1:$port/$installerName"; size = $targetSize }
    )
  }) | ConvertTo-Json -Depth 8 -AsArray
  Set-Content -Path (Join-Path $state "releases.json") -Value $release -Encoding UTF8

  # 2. Exercise the real updater lifecycle: discovery -> signed manifest ->
  #    download -> staged verification -> detached helper outside install dir ->
  #    real Inno Setup installer -> --version check -> restart attempt.
  $env:APPDATA = $cfgRoot
  $env:LOCALAPPDATA = (Join-Path $WorkDir "localappdata")
  $env:XTERM_UPDATE_API_BASE = "http://127.0.0.1:$port/releases"
  $env:XTERM_UPDATE_E2E_INSTALLED = $BaselineVersion
  $env:XTERM_UPDATE_E2E_INSTALL_DIR = $install
  $summary = Join-Path $state "summary.json"
  & (Join-Path $runner "xterm.exe") --update-e2e --channel pre --apply --restart --json-out $summary | Out-Null
  if ($LASTEXITCODE -ne 0) { throw "updater e2e invocation failed: $LASTEXITCODE" }
  $s = Get-Content $summary -Raw | ConvertFrom-Json
  if ($s.helper_exit -ne 0 -or $s.result.status -ne "applied") { throw "helper did not apply real installer: $(Get-Content $summary -Raw)" }
  $after = & (Join-Path $install "0xTerm.exe") --version
  if ("$after".Trim() -ne "0xTerm $TargetVersion") { throw "updated version mismatch: $after" }
  if (-not (Test-Path $marker) -or (Get-Content $marker -Raw).Trim() -ne '{"preserved":true}') { throw "user configuration was not preserved" }
  $log = Join-Path $cfgRoot "xterm-rs\updates\updater.log"
  if (-not (Test-Path $log)) { throw "persistent updater.log was not written" }
  foreach ($phase in @("helper_start", "verify_manifest", "stage_installer", "backup", "installer_launch", "installer_exit", "verify_version", "verified", "restart")) {
    if (-not (Select-String -Path $log -SimpleMatch "phase $phase" -Quiet)) { throw "updater.log missing phase $phase" }
  }
  if ((Get-Content $summary -Raw) -notmatch "updated app started") { throw "restart was not attempted/confirmed in helper result: $(Get-Content $summary -Raw)" }
  Write-Host "PASS real Inno installer update: $BaselineVersion -> $TargetVersion; config preserved; persistent log and restart verified"
} finally {
  if ($server -and -not $server.HasExited) { Stop-Process -Id $server.Id -Force -ErrorAction SilentlyContinue }
  Get-Process -Name "0xTerm" -ErrorAction SilentlyContinue | Where-Object { $_.Path -and $_.Path.StartsWith($install, [System.StringComparison]::OrdinalIgnoreCase) } | Stop-Process -Force -ErrorAction SilentlyContinue
}
