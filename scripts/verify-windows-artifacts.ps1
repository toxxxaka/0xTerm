# Inspect PE architecture/imports and validate Windows installer/portable artifacts.
# No external tools (dumpbin, Python) are required: PE headers are parsed directly.
param(
    [Parameter(Mandatory = $true)][string]$Version,
    [Parameter(Mandatory = $true)][string]$Dist,
    [string]$ArtifactArch = "x64",
    [switch]$RequireChecksums,
    [switch]$RequireSbom
)

$ErrorActionPreference = "Stop"
Add-Type -AssemblyName System.IO.Compression.FileSystem

function Read-U16([byte[]]$Bytes, [int]$Offset) {
    if ($Offset -lt 0 -or $Offset + 2 -gt $Bytes.Length) { throw "PE read out of bounds (u16 at $Offset)" }
    return [BitConverter]::ToUInt16($Bytes, $Offset)
}
function Read-U32([byte[]]$Bytes, [int]$Offset) {
    if ($Offset -lt 0 -or $Offset + 4 -gt $Bytes.Length) { throw "PE read out of bounds (u32 at $Offset)" }
    return [BitConverter]::ToUInt32($Bytes, $Offset)
}
function Read-AsciiZ([byte[]]$Bytes, [int]$Offset) {
    if ($Offset -lt 0 -or $Offset -ge $Bytes.Length) { throw "PE string offset out of bounds" }
    $end = $Offset
    while ($end -lt $Bytes.Length -and $Bytes[$end] -ne 0) { $end++ }
    if ($end -ge $Bytes.Length) { throw "Unterminated PE import name" }
    return [System.Text.Encoding]::ASCII.GetString($Bytes, $Offset, $end - $Offset)
}
function Convert-RvaToOffset([uint32]$Rva, [object[]]$Sections, [int]$HeaderSize) {
    foreach ($s in $Sections) {
        $size = [Math]::Max($s.VirtualSize, $s.RawSize)
        if ($Rva -ge $s.VirtualAddress -and $Rva -lt ($s.VirtualAddress + $size)) {
            return [int]($s.RawPointer + ($Rva - $s.VirtualAddress))
        }
    }
    if ($Rva -lt $HeaderSize) { return [int]$Rva }
    throw ("RVA 0x{0:X} is not mapped by any PE section" -f $Rva)
}

function Get-PeInfo([string]$Path, [switch]$AllowAnyArch) {
    $bytes = [System.IO.File]::ReadAllBytes($Path)
    if ($bytes.Length -lt 0x40 -or (Read-U16 $bytes 0) -ne 0x5A4D) { throw "$Path is not a PE executable" }
    $pe = [int](Read-U32 $bytes 0x3C)
    if ((Read-U32 $bytes $pe) -ne 0x00004550) { throw "$Path has no PE signature" }
    $machine = Read-U16 $bytes ($pe + 4)
    $sectionCount = Read-U16 $bytes ($pe + 6)
    $optionalSize = Read-U16 $bytes ($pe + 20)
    $optional = $pe + 24
    $magic = Read-U16 $bytes $optional
    if ($magic -ne 0x20B -and $magic -ne 0x10B) { throw ("{0} has an unknown PE optional header magic 0x{1:X4}" -f $Path, $magic) }
    if (-not $AllowAnyArch) {
        if ($machine -ne 0x8664) { throw ("{0} is not x86_64 (machine=0x{1:X4})" -f $Path, $machine) }
        if ($magic -ne 0x20B) { throw ("{0} is not PE32+ (magic=0x{1:X4})" -f $Path, $magic) }
    }
    # Inno Setup's installer executable is a 32-bit stub (PE32) even when it
    # installs 64-bit payloads, so only the installed application binaries are
    # required to be x64 PE32+. Import directory is data-directory entry 1:
    # optional+120 for PE32+, optional+104 for PE32.
    $importDirOffset = if ($magic -eq 0x20B) { $optional + 120 } else { $optional + 104 }
    $importRva = Read-U32 $bytes $importDirOffset
    $sections = @()
    $sectionStart = $optional + $optionalSize
    for ($i = 0; $i -lt $sectionCount; $i++) {
        $base = $sectionStart + $i * 40
        $sections += [pscustomobject]@{
            VirtualSize = Read-U32 $bytes ($base + 8)
            VirtualAddress = Read-U32 $bytes ($base + 12)
            RawSize = Read-U32 $bytes ($base + 16)
            RawPointer = Read-U32 $bytes ($base + 20)
        }
    }
    $imports = New-Object System.Collections.Generic.List[string]
    if ($importRva -ne 0) {
        $descriptor = Convert-RvaToOffset $importRva $sections $optional
        while ($true) {
            if ((Read-U32 $bytes $descriptor) -eq 0 -and (Read-U32 $bytes ($descriptor + 12)) -eq 0 -and (Read-U32 $bytes ($descriptor + 16)) -eq 0) { break }
            $nameRva = Read-U32 $bytes ($descriptor + 12)
            $nameOffset = Convert-RvaToOffset $nameRva $sections $optional
            $name = (Read-AsciiZ $bytes $nameOffset).ToLowerInvariant()
            if (-not $imports.Contains($name)) { $imports.Add($name) }
            $descriptor += 20
        }
    }
    return [pscustomobject]@{ Machine = $machine; Imports = $imports.ToArray() }
}

function Assert-NoRuntimeDependency([string]$Label, [string]$Path) {
    $info = Get-PeInfo $Path
    # The release binaries are linked with the static MSVC CRT (-C target-feature=+crt-static).
    # Any import of the dynamic CRT/redistributable chain means the artifact is no
    # longer self-contained and must not be shipped.
    $forbidden = @('vcruntime', 'msvcp', 'msvcr', 'ucrtbase', 'concrt', 'vccorlib', 'api-ms-win-crt', 'msvcp')
    foreach ($imp in $info.Imports) {
        foreach ($bad in $forbidden) {
            if ($imp -like "$bad*") {
                throw ("{0} imports non-self-contained runtime DLL {1} ({2})" -f $Label, $imp, $Path)
            }
        }
    }
    if (-not ($info.Imports -contains 'kernel32.dll')) {
        throw "$Label does not import kernel32.dll; unexpected PE layout"
    }
    Write-Host ("{0}: x86_64 PE32+, imports: {1}" -f $Label, ($info.Imports -join ', '))
}

if ($Version -notmatch '^\d+\.\d+\.\d+$') { throw "Version must be numeric major.minor.patch: $Version" }
if (-not (Test-Path $Dist)) { throw "Distribution directory not found: $Dist" }
$Dist = (Resolve-Path $Dist).Path
$setupName = "0xTerm-v$Version-windows-$ArtifactArch-setup.exe"
$zipName = "0xTerm-v$Version-windows-$ArtifactArch-portable.zip"
$portableName = "0xTerm-v$Version-windows-$ArtifactArch-portable"
$setup = Join-Path $Dist $setupName
$zip = Join-Path $Dist $zipName
if (-not (Test-Path $setup)) { throw "Installer missing: $setup" }
if (-not (Test-Path $zip)) { throw "Portable ZIP missing: $zip" }

# Installer must be a valid x64 PE and carry the release version metadata.
$setupInfo = Get-PeInfo $setup -AllowAnyArch
if ($setupInfo.Machine -notin @(0x14C, 0x8664)) { throw "Installer has unexpected PE machine: $($setupInfo.Machine)" }
if ((Get-Item $setup).Length -lt 100KB) { throw "Installer is unexpectedly small: $setup" }
$setupVersion = (Get-Item $setup).VersionInfo.ProductVersion
if (-not $setupVersion -or -not ($setupVersion -like "$Version*")) {
    throw "Installer ProductVersion '$setupVersion' does not match $Version"
}

$work = Join-Path ([System.IO.Path]::GetTempPath()) ("0xterm-verify-" + [Guid]::NewGuid().ToString("N"))
New-Item -ItemType Directory -Force -Path $work | Out-Null
try {
    [System.IO.Compression.ZipFile]::ExtractToDirectory($zip, $work)
    $portableDir = Join-Path $work $portableName
    foreach ($name in @("0xTerm.exe", "xterm.exe", "xtermd.exe", "LICENSE", "README.md")) {
        $file = Join-Path $portableDir $name
        if (-not (Test-Path $file)) { throw "Portable ZIP missing $name" }
    }
    $extraDlls = @(Get-ChildItem -Path $portableDir -Filter "*.dll" -ErrorAction SilentlyContinue)
    if ($extraDlls.Count -gt 0) { throw "Portable ZIP unexpectedly bundles DLLs: $($extraDlls.Name -join ', ')" }
    foreach ($exe in @("0xTerm.exe", "xterm.exe", "xtermd.exe")) {
        $path = Join-Path $portableDir $exe
        Assert-NoRuntimeDependency $exe $path
    }
    $primary = (Get-FileHash -Algorithm SHA256 -Path (Join-Path $portableDir "0xTerm.exe")).Hash
    $legacy = (Get-FileHash -Algorithm SHA256 -Path (Join-Path $portableDir "xterm.exe")).Hash
    if ($primary -ne $legacy) { throw "0xTerm.exe and legacy xterm.exe differ" }
    $exeVersion = (Get-Item (Join-Path $portableDir "0xTerm.exe")).VersionInfo.ProductVersion
    if (-not $exeVersion -or -not ($exeVersion -like "$Version*")) {
        throw "0xTerm.exe ProductVersion '$exeVersion' does not match $Version"
    }
} finally {
    Remove-Item -Recurse -Force $work -ErrorAction SilentlyContinue
}

if ($RequireChecksums) {
    $sums = Join-Path $Dist "SHA256SUMS.txt"
    if (-not (Test-Path $sums)) { throw "SHA256SUMS.txt is missing from $Dist" }
    foreach ($artifact in @($setupName, $zipName)) {
        $line = Select-String -Path $sums -SimpleMatch $artifact | Select-Object -First 1
        if (-not $line) { throw "SHA256SUMS.txt does not list $artifact" }
        $expected = ($line.Line -split '\s+')[0]
        $actual = (Get-FileHash -Algorithm SHA256 -Path (Join-Path $Dist $artifact)).Hash.ToLowerInvariant()
        if ($expected.ToLowerInvariant() -ne $actual) { throw "SHA-256 mismatch for $artifact" }
    }
}

if ($RequireSbom) {
    $sbom = Join-Path $Dist "0xTerm-v$Version-sbom.cdx.json"
    if (-not (Test-Path $sbom)) { throw "SBOM missing: $sbom" }
    $doc = Get-Content -Raw -Path $sbom | ConvertFrom-Json
    if ($doc.bomFormat -ne "CycloneDX") { throw "SBOM is not CycloneDX: $sbom" }
}

Write-Host "Windows artifact verification passed for $Version ($ArtifactArch)"
