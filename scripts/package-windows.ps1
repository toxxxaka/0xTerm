# Build the 0xTerm Windows installer (Inno Setup 6.3+) and portable ZIP.
param(
    [Parameter(Mandatory = $true)][string]$Version,
    [string]$Arch = "x86_64",
    [string]$BinDir = "target\release",
    [string]$OutDir = "dist",
    [string]$Iscc = "",
    # Directory with bundled Win32-OpenSSH client tools (ssh.exe,
    # ssh-keygen.exe, ssh-add.exe, ssh-agent.exe, libcrypto.dll, LICENSE.txt).
    # When provided, the package is self-contained: no manual OpenSSH
    # installation is required for SSH/SFTP functionality.
    [string]$OpenSSHBundle = ""
)

$ErrorActionPreference = "Stop"
$Root = Split-Path -Parent $PSScriptRoot
if (-not [System.IO.Path]::IsPathRooted($BinDir)) { $BinDir = Join-Path $Root $BinDir }
if (-not [System.IO.Path]::IsPathRooted($OutDir)) { $OutDir = Join-Path $Root $OutDir }
if (-not (Test-Path (Join-Path $BinDir "xterm.exe"))) { throw "Missing $BinDir\xterm.exe" }
if (-not (Test-Path (Join-Path $BinDir "xtermd.exe"))) { throw "Missing $BinDir\xtermd.exe" }
if (-not (Test-Path (Join-Path $BinDir "xterm-update-helper.exe"))) { throw "Missing $BinDir\xterm-update-helper.exe" }
if ($Version -notmatch '^\d+\.\d+\.\d+$') { throw "Version must be numeric major.minor.patch: $Version" }
$Arch = $Arch.ToLowerInvariant()
switch ($Arch) {
    { $_ -in @("x86_64", "amd64", "x64") } { $ArtifactArch = "x64" }
    default { throw "Unsupported Windows architecture: $Arch (x86_64/x64 is the only shipped Windows target)" }
}
$NumericVersion = "$Version.0"
New-Item -ItemType Directory -Force -Path $OutDir | Out-Null

$Stage = Join-Path $Root "target\windows-stage"
if (Test-Path $Stage) { Remove-Item -Recurse -Force $Stage }
New-Item -ItemType Directory -Force -Path $Stage | Out-Null
foreach ($file in @("xterm.exe", "xtermd.exe", "xterm-update-helper.exe")) {
    Copy-Item (Join-Path $BinDir $file) (Join-Path $Stage $file)
}
# Primary Windows executable name: 0xTerm.exe (also resolves the `0xterm`
# command case-insensitively when the install directory is on PATH). Keep
# xterm.exe as a byte-identical legacy alias and xtermd.exe for the daemon.
Copy-Item (Join-Path $Stage "xterm.exe") (Join-Path $Stage "0xTerm.exe")
Copy-Item (Join-Path $Root "LICENSE") (Join-Path $Stage "LICENSE")
Copy-Item (Join-Path $Root "README.md") (Join-Path $Stage "README.md")

# Self-contained SSH: bundle pinned Win32-OpenSSH client tools into an
# OpenSSH\ subdirectory (discovered automatically by the application before
# the system PATH). Client tools only — no sshd/server components.
$OpenSSHFiles = ""
if ($OpenSSHBundle) {
    if (-not [System.IO.Path]::IsPathRooted($OpenSSHBundle)) { $OpenSSHBundle = Join-Path $Root $OpenSSHBundle }
    $required = @("ssh.exe", "ssh-keygen.exe", "libcrypto.dll", "LICENSE.txt")
    foreach ($file in $required) {
        if (-not (Test-Path (Join-Path $OpenSSHBundle $file))) { throw "OpenSSH bundle is missing $file" }
    }
    $SshStage = Join-Path $Stage "OpenSSH"
    New-Item -ItemType Directory -Force -Path $SshStage | Out-Null
    Copy-Item (Join-Path $OpenSSHBundle "*") $SshStage
    # Installer [Files] entry; uses the real stage path (placeholders are
    # replaced before this line is inserted).
    $OpenSSHFiles = "Source: `"$SshStage\*`"; DestDir: `"{app}\OpenSSH`"; Flags: ignoreversion recursesubdirs createallsubdirs"
    Write-Host "Bundled OpenSSH client tools into $SshStage"
}

# Portable ZIP: unpack, run xterm.exe, keep config in %APPDATA%\0xTerm.
$PortableName = "0xTerm-v$Version-windows-$ArtifactArch-portable"
$PortableRoot = Join-Path $Root "target\portable\$PortableName"
if (Test-Path $PortableRoot) { Remove-Item -Recurse -Force $PortableRoot }
New-Item -ItemType Directory -Force -Path $PortableRoot | Out-Null
# -Recurse обязателен: без него Copy-Item не переносит подкаталоги (OpenSSH\).
Copy-Item (Join-Path $Stage "*") $PortableRoot -Recurse -Force
$ZipPath = Join-Path $OutDir "$PortableName.zip"
if (Test-Path $ZipPath) { Remove-Item -Force $ZipPath }
Compress-Archive -Path $PortableRoot -DestinationPath $ZipPath -CompressionLevel Optimal
Write-Host "Built $ZipPath"

if (-not $Iscc) {
    $candidates = @()
    if (${env:ProgramFiles(x86)}) { $candidates += (Join-Path ${env:ProgramFiles(x86)} "Inno Setup 6\ISCC.exe") }
    if ($env:ProgramFiles) { $candidates += (Join-Path $env:ProgramFiles "Inno Setup 6\ISCC.exe") }
    foreach ($candidate in $candidates) {
        if (Test-Path $candidate) { $Iscc = $candidate; break }
    }
    if (-not $Iscc) {
        $cmd = Get-Command iscc.exe -ErrorAction SilentlyContinue
        if ($cmd) { $Iscc = $cmd.Source }
    }
}
if (-not $Iscc -or -not (Test-Path $Iscc)) {
    throw "Inno Setup 6 compiler (ISCC.exe, 6.3+ required) not found. Install Inno Setup 6.3+ or pass -Iscc."
}

$template = [System.IO.File]::ReadAllText((Join-Path $Root "packaging\windows\0xterm.iss.in"))
$license = Join-Path $Root "LICENSE"
$icon = Join-Path $Root "assets\icons\0xterm.ico"
$script = $template.Replace("@VERSION_NUMERIC@", $NumericVersion)
$script = $script.Replace("@VERSION@", $Version)
$script = $script.Replace("@ARCH@", $Arch)
$script = $script.Replace("@ARTIFACT_ARCH@", $ArtifactArch)
$script = $script.Replace("@STAGE_DIR@", $Stage)
$script = $script.Replace("@OUTPUT_DIR@", $OutDir)
$script = $script.Replace("@OPENSSH_FILES@", $OpenSSHFiles)
$script = $script.Replace("@LICENSE_FILE@", $license)
$script = $script.Replace("@ICON_FILE@", $icon)
$iss = Join-Path $Stage "0xterm.iss"
[System.IO.File]::WriteAllText($iss, $script, [System.Text.UTF8Encoding]::new($false))
& $Iscc $iss
if ($LASTEXITCODE -ne 0) { throw "ISCC failed with exit code $LASTEXITCODE" }
$Setup = Join-Path $OutDir "0xTerm-v$Version-windows-$ArtifactArch-setup.exe"
if (-not (Test-Path $Setup)) { throw "Installer was not created: $Setup" }
# Validate PE architecture, embedded version and the self-contained DLL import
# chain (static CRT: no vcruntime/msvcp/ucrtbase imports) before declaring the
# artifacts ready.
& (Join-Path $PSScriptRoot "verify-windows-artifacts.ps1") -Version $Version -Dist $OutDir -ArtifactArch $ArtifactArch
if ($LASTEXITCODE -ne 0) { throw "Windows artifact verification failed with exit code $LASTEXITCODE" }
Write-Host "Built and verified $Setup and $ZipPath"
