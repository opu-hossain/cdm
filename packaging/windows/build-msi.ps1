# Build a per-user cdm MSI with WiX v4+.
#
#   ./build-msi.ps1 -Version 0.4.0 -SourceDir build\stage -Out dist
#
# SourceDir must contain cdm.exe, cdm-gui.exe, cdm_native_host.exe, and any
# resources. The script stages the winget install-source marker, builds the MSI,
# and signs it when SIGNTOOL_CERT is set.
[CmdletBinding()]
param(
    [Parameter(Mandatory = $true)][string]$Version,
    [Parameter(Mandatory = $true)][string]$SourceDir,
    [string]$Out = "dist",
    [string]$Architecture = "x86_64"
)

$ErrorActionPreference = "Stop"
$wxs = Join-Path $PSScriptRoot "cdm.wxs"

# MSI ProductVersion is numeric (1-4 fields). Encode an RC as the fourth field:
# 0.4.0 -> 0.4.0.0, 0.4.0-rc1 -> 0.4.0.1.
$msiVersion = $Version
if ($msiVersion -match '^(\d+)\.(\d+)\.(\d+)-rc(\d+)$') {
    $msiVersion = "$($Matches[1]).$($Matches[2]).$($Matches[3]).$($Matches[4])"
} elseif ($msiVersion -match '^\d+\.\d+\.\d+$') {
    $msiVersion = "$msiVersion.0"
} elseif ($msiVersion -notmatch '^\d+\.\d+\.\d+\.\d+$') {
    throw "Version must be SemVer or four numeric fields: $Version"
}

if (-not (Get-Command wix -ErrorAction SilentlyContinue)) {
    throw "WiX v4 is required: dotnet tool install --global wix"
}
if (-not (Test-Path $SourceDir)) {
    throw "source directory not found: $SourceDir"
}

New-Item -ItemType Directory -Force -Path $Out | Out-Null
$markerDir = Join-Path ([System.IO.Path]::GetTempPath()) ("cdm-marker-" + [guid]::NewGuid())
New-Item -ItemType Directory -Force -Path $markerDir | Out-Null
$marker = Join-Path $markerDir "install-source"
Set-Content -NoNewline -Path $marker -Value "winget`n"

$wixArch = switch ($Architecture) {
    "x86_64" { "x64" }
    "aarch64" { "arm64" }
    default { throw "Architecture must be x86_64 or aarch64: $Architecture" }
}
$msi = Join-Path $Out "cdm-$Version-windows-$Architecture.msi"
try {
    wix build -arch $wixArch `
        -d Version=$msiVersion `
        -d SourceDir=$SourceDir `
        -d MarkerSource=$marker `
        $wxs -o $msi
    if ($LASTEXITCODE -ne 0) { throw "wix build failed" }
} finally {
    Remove-Item -Recurse -Force $markerDir
}

if ($env:SIGNTOOL_CERT) {
    & signtool sign /fd SHA256 /td SHA256 `
        /tr $env:SIGNTOOL_TIMESTAMP_URL `
        /f $env:SIGNTOOL_CERT /p $env:SIGNTOOL_PASSWORD `
        $msi
    if ($LASTEXITCODE -ne 0) { throw "signtool failed" }
    & signtool verify /pa $msi
}

Write-Host "msi: $msi"
