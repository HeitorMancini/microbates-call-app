[CmdletBinding()]
param(
    [Parameter(Mandatory)]
    [string] $Source,

    [Parameter(Mandatory)]
    [string] $Destination
)

$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest

if (-not (Test-Path -LiteralPath $Source)) {
    # No OTA release has been added to the Pages source yet.
    return
}

$manifest = Join-Path $Source 'ui-manifest.json'
$release = Get-Content -LiteralPath $manifest -Raw | ConvertFrom-Json -AsHashtable
$version = $null
if ($release -isnot [System.Collections.IDictionary] -or $release.Count -ne 3 -or
    $release.Keys -cnotcontains 'version' -or $release.Keys -cnotcontains 'url' -or
    $release.Keys -cnotcontains 'sha256' -or $release.url -isnot [string] -or
    $release.version -isnot [string] -or
    -not [System.Management.Automation.SemanticVersion]::TryParse($release.version, [ref] $version) -or
    $version.ToString() -cne $release.version -or
    $release.sha256 -isnot [string] -or $release.sha256 -notmatch '^[0-9a-f]{64}\z') {
    throw 'Invalid retained OTA manifest.'
}

$zipName = "ui-$($release.version).zip"
if ($release.url -cne "https://chat.microbates.com/$zipName") {
    throw "The retained OTA manifest must reference https://chat.microbates.com/$zipName."
}
$zip = Join-Path $Source $zipName
if ((Get-FileHash -LiteralPath $zip -Algorithm SHA256).Hash -ine $release.sha256) {
    throw "The retained OTA archive $zipName does not match the manifest SHA-256."
}
if (-not (Test-Path -LiteralPath $Destination -PathType Container)) {
    throw "Pages build directory does not exist: $Destination"
}

Get-ChildItem -LiteralPath $Source -Filter 'ui-*.zip' -File | ForEach-Object {
    Copy-Item -LiteralPath $_.FullName -Destination $Destination
}
Copy-Item -LiteralPath $manifest -Destination $Destination
