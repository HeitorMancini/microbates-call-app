[CmdletBinding()]
param(
    [Parameter(Mandatory)]
    [string] $BaseUrl
)

$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest

function New-DeterministicZip {
    param(
        [Parameter(Mandatory)]
        [string] $SourceDirectory,

        [Parameter(Mandatory)]
        [string] $Destination
    )

    Add-Type -AssemblyName System.IO.Compression
    $zipStream = [IO.File]::Open(
        $Destination,
        [IO.FileMode]::CreateNew,
        [IO.FileAccess]::Write,
        [IO.FileShare]::None
    )
    try {
        $archive = [IO.Compression.ZipArchive]::new(
            $zipStream,
            [IO.Compression.ZipArchiveMode]::Create,
            $false
        )
        try {
            $sourcePrefix = $SourceDirectory.TrimEnd('\') + '\'
            $files = @(
                Get-ChildItem -LiteralPath $SourceDirectory -Recurse -Force -File |
                    ForEach-Object {
                        [pscustomobject] @{
                            SourcePath = $_.FullName
                            ArchivePath = $_.FullName.Substring($sourcePrefix.Length).Replace('\', '/')
                        }
                    } |
                    Sort-Object -Property ArchivePath -CaseSensitive
            )

            $fixedTimestamp = [DateTimeOffset]::new(
                1980,
                1,
                1,
                0,
                0,
                0,
                [TimeSpan]::Zero
            )
            foreach ($file in $files) {
                $entry = $archive.CreateEntry(
                    $file.ArchivePath,
                    [IO.Compression.CompressionLevel]::Optimal
                )
                $entry.LastWriteTime = $fixedTimestamp

                $source = [IO.File]::Open(
                    $file.SourcePath,
                    [IO.FileMode]::Open,
                    [IO.FileAccess]::Read,
                    [IO.FileShare]::Read
                )
                try {
                    $entryStream = $entry.Open()
                    try {
                        $source.CopyTo($entryStream)
                    } finally {
                        $entryStream.Dispose()
                    }
                } finally {
                    $source.Dispose()
                }
            }
        } finally {
            $archive.Dispose()
        }
    } finally {
        $zipStream.Dispose()
    }
}

function Invoke-FileReplace {
    param(
        [Parameter(Mandatory)]
        [string] $SourcePath,

        [Parameter(Mandatory)]
        [string] $DestinationPath,

        [Parameter(Mandatory)]
        [string] $BackupPath
    )

    [IO.File]::Replace($SourcePath, $DestinationPath, $BackupPath)
}

function Publish-ManifestAtomically {
    param(
        [Parameter(Mandatory)]
        [string] $StagedPath,

        [Parameter(Mandatory)]
        [string] $FinalPath
    )

    $backupPath = "$StagedPath.backup"
    if (-not (Test-Path -LiteralPath $FinalPath -PathType Leaf)) {
        try {
            [IO.File]::Move($StagedPath, $FinalPath)
            return
        } catch [IO.IOException] {
            if (-not (Test-Path -LiteralPath $FinalPath -PathType Leaf)) {
                throw
            }
        }
    }

    $replacementSucceeded = $false
    try {
        Invoke-FileReplace $StagedPath $FinalPath $backupPath
        $replacementSucceeded = $true
    } catch {
        $replaceError = $_
        if (
            -not (Test-Path -LiteralPath $FinalPath -PathType Leaf) -and
            (Test-Path -LiteralPath $backupPath -PathType Leaf)
        ) {
            try {
                [IO.File]::Move($backupPath, $FinalPath)
            } catch [IO.IOException] {
                if (-not (Test-Path -LiteralPath $FinalPath -PathType Leaf)) {
                    throw
                }
            }
        }

        if (
            (Test-Path -LiteralPath $FinalPath -PathType Leaf) -and
            (Test-Path -LiteralPath $StagedPath -PathType Leaf)
        ) {
            Remove-Item -LiteralPath $StagedPath -Force
        }
        throw $replaceError
    } finally {
        if (
            $replacementSucceeded -and
            (Test-Path -LiteralPath $backupPath -PathType Leaf)
        ) {
            Remove-Item -LiteralPath $backupPath -Force
        }
    }
}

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
$manifestPath = Join-Path $outputDirectory.FullName 'ui-manifest.json'
$stageId = [guid]::NewGuid().ToString('N')
$stagedZipPath = Join-Path $outputDirectory.FullName ".$zipName.$stageId.stage"
$stagedManifestPath = Join-Path $outputDirectory.FullName ".ui-manifest.json.$stageId.stage"
$manifestPublicationAttempted = $false

try {
    New-DeterministicZip -SourceDirectory $uiDist -Destination $stagedZipPath
    $sha256 = (Get-FileHash -LiteralPath $stagedZipPath -Algorithm SHA256).Hash.ToLowerInvariant()
    $manifest = [ordered] @{
        version = $version
        url = "$($baseUri.AbsoluteUri.TrimEnd('/'))/$zipName"
        sha256 = $sha256
    }
    $manifestJson = ($manifest | ConvertTo-Json) + [Environment]::NewLine
    [IO.File]::WriteAllText(
        $stagedManifestPath,
        $manifestJson,
        [Text.UTF8Encoding]::new($false)
    )

    if (Test-Path -LiteralPath $zipPath -PathType Leaf) {
        $existingHash = (Get-FileHash -LiteralPath $zipPath -Algorithm SHA256).Hash.ToLowerInvariant()
        if ($existingHash -cne $sha256) {
            throw "UI version '$version' already exists with different ZIP bytes."
        }
    } else {
        try {
            [IO.File]::Move($stagedZipPath, $zipPath)
        } catch [IO.IOException] {
            if (-not (Test-Path -LiteralPath $zipPath -PathType Leaf)) {
                throw
            }
            $existingHash = (Get-FileHash -LiteralPath $zipPath -Algorithm SHA256).Hash.ToLowerInvariant()
            if ($existingHash -cne $sha256) {
                throw "UI version '$version' was concurrently published with different ZIP bytes."
            }
        }
    }

    $manifestPublicationAttempted = $true
    Publish-ManifestAtomically -StagedPath $stagedManifestPath -FinalPath $manifestPath
} finally {
    if (Test-Path -LiteralPath $stagedZipPath) {
        Remove-Item -LiteralPath $stagedZipPath -Force
    }
    if (
        (Test-Path -LiteralPath $stagedManifestPath) -and
        (
            -not $manifestPublicationAttempted -or
            (Test-Path -LiteralPath $manifestPath -PathType Leaf)
        )
    ) {
        Remove-Item -LiteralPath $stagedManifestPath -Force
    }
}

Get-Item -LiteralPath $zipPath, $manifestPath
