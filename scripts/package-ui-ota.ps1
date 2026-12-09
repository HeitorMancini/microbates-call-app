[CmdletBinding()]
param(
    [Parameter(Mandatory)]
    [string] $BaseUrl
)

$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest

[uri] $baseUri = $null
if (
    -not [uri]::TryCreate($BaseUrl, [UriKind]::Absolute, [ref] $baseUri) -or
    $baseUri.Scheme -cne [uri]::UriSchemeHttps -or
    $baseUri.Query -or
    $baseUri.Fragment
) {
    throw 'BaseUrl must be an absolute HTTPS URL without a query or fragment.'
}

$repoRoot = (Resolve-Path -LiteralPath (Join-Path $PSScriptRoot '..')).ProviderPath
$uiRoot = Join-Path $repoRoot 'ui'
$uiDist = Join-Path $uiRoot 'dist'
$packageJsonPath = Join-Path $uiRoot 'package.json'

Push-Location $repoRoot
try {
    & pnpm --filter '@sheeshcord/ui' build
    if ($LASTEXITCODE -ne 0) {
        throw "UI build failed (exit code $LASTEXITCODE)."
    }
} finally {
    Pop-Location
}

$packageJson = Get-Content -LiteralPath $packageJsonPath -Raw | ConvertFrom-Json
$version = $packageJson.version
if ($version -isnot [string] -or [string]::IsNullOrWhiteSpace($version)) {
    throw 'ui/package.json must contain a non-empty string version.'
}

$indexPath = Join-Path $uiDist 'index.html'
$metadataPath = Join-Path $uiDist 'ui-version.json'
if (-not (Test-Path -LiteralPath $indexPath -PathType Leaf)) {
    throw 'UI build did not produce ui/dist/index.html.'
}
if (-not (Test-Path -LiteralPath $metadataPath -PathType Leaf)) {
    throw 'UI build did not produce ui/dist/ui-version.json.'
}

$metadata = Get-Content -LiteralPath $metadataPath -Raw | ConvertFrom-Json
$metadataFields = @($metadata.PSObject.Properties.Name)
if (
    $metadataFields.Count -ne 1 -or
    $metadataFields[0] -cne 'version' -or
    $metadata.version -isnot [string] -or
    $metadata.version -cne $version
) {
    throw "ui-version.json must contain exactly the ui/package.json version '$version'."
}

$outputDirectory = New-Item -ItemType Directory -Force -Path (Join-Path $repoRoot 'dist\ui-ota')
$zipName = "ui-$version.zip"
$zipPath = Join-Path $outputDirectory.FullName $zipName
if (Test-Path -LiteralPath $zipPath) {
    Remove-Item -LiteralPath $zipPath -Force
}

Add-Type -AssemblyName System.IO.Compression.FileSystem
[IO.Compression.ZipFile]::CreateFromDirectory(
    $uiDist,
    $zipPath,
    [IO.Compression.CompressionLevel]::Optimal,
    $false
)

$sha256 = (Get-FileHash -LiteralPath $zipPath -Algorithm SHA256).Hash.ToLowerInvariant()
$manifest = [ordered] @{
    version = $version
    url = "$($baseUri.AbsoluteUri.TrimEnd('/'))/$zipName"
    sha256 = $sha256
}
$manifestPath = Join-Path $outputDirectory.FullName 'ui-manifest.json'
$manifestJson = ($manifest | ConvertTo-Json) + [Environment]::NewLine
[IO.File]::WriteAllText($manifestPath, $manifestJson, [Text.UTF8Encoding]::new($false))

Get-Item -LiteralPath $zipPath, $manifestPath
