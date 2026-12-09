# Pass -Build to compile the updater-free Store executable, or omit it to package a prebuilt executable.
# Copy the three identity values exactly as shown under Product identity in Partner Center.
[CmdletBinding()]
param(
    [Parameter(Mandatory)]
    [ValidatePattern('^[A-Za-z0-9.-]{3,50}$')]
    [string] $PackageName,

    [Parameter(Mandatory)]
    [string] $Publisher,

    [Parameter(Mandatory)]
    [string] $PublisherDisplayName,

    [Parameter(Mandatory)]
    [string] $DisplayName,

    [ValidatePattern('^[0-9]+\.[0-9]+\.[0-9]+\.0$')]
    [string] $PackageVersion,

    [switch] $Build,

    [string] $Executable = 'C:\t\release\sheeshcord-app.exe',

    [string] $OutputDirectory = (Join-Path $PSScriptRoot '..\dist\msix')
)

$ErrorActionPreference = 'Stop'
$repoRoot = Split-Path $PSScriptRoot

if ($Build) {
    if ([string]::IsNullOrWhiteSpace($env:CARGO_TARGET_DIR)) {
        $env:CARGO_TARGET_DIR = 'C:\t'
    } elseif (-not [IO.Path]::IsPathRooted($env:CARGO_TARGET_DIR)) {
        $env:CARGO_TARGET_DIR = [IO.Path]::GetFullPath((Join-Path $repoRoot $env:CARGO_TARGET_DIR))
    }

    Push-Location $repoRoot
    try {
        # The doubled separator makes Tauri forward --no-default-features to Cargo.
        & pnpm tauri build --no-bundle --features msstore -- -- --no-default-features
        if ($LASTEXITCODE -ne 0) {
            throw "Store-feature Tauri build failed (exit code $LASTEXITCODE)."
        }
    } finally {
        Pop-Location
    }

    $Executable = Join-Path $env:CARGO_TARGET_DIR 'release\sheeshcord-app.exe'
}

$exe = (Resolve-Path -LiteralPath $Executable).ProviderPath
if (-not $PackageVersion) {
    $config = Get-Content (Join-Path $repoRoot 'src-tauri\tauri.conf.json') -Raw | ConvertFrom-Json
    $PackageVersion = "$($config.version).0"
}

$sdkBin = Join-Path ${env:ProgramFiles(x86)} 'Windows Kits\10\bin'
$makeAppx = Get-ChildItem $sdkBin -Directory |
    Where-Object { $_.Name -match '^\d+\.\d+\.\d+\.\d+$' } |
    Sort-Object { [version]$_.Name } -Descending |
    ForEach-Object { Join-Path $_.FullName 'x64\makeappx.exe' } |
    Where-Object { Test-Path -LiteralPath $_ -PathType Leaf } |
    Select-Object -First 1
if (-not $makeAppx) {
    throw 'MakeAppx.exe was not found in the Windows SDK.'
}

$output = New-Item -ItemType Directory -Force -Path $OutputDirectory
$destination = Join-Path $output.FullName "$PackageName-$PackageVersion-x64.msix"
$staging = Join-Path ([IO.Path]::GetTempPath()) ("microchat-msix-" + [guid]::NewGuid())
$publisherXml = [Security.SecurityElement]::Escape($Publisher)
$publisherDisplayNameXml = [Security.SecurityElement]::Escape($PublisherDisplayName)
$displayNameXml = [Security.SecurityElement]::Escape($DisplayName)

try {
    $payload = New-Item -ItemType Directory -Path (Join-Path $staging 'package')
    $assets = New-Item -ItemType Directory -Path (Join-Path $payload.FullName 'Assets')
    $icons = Join-Path $repoRoot 'src-tauri\icons'
    foreach ($icon in 'StoreLogo.png', 'Square44x44Logo.png', 'Square150x150Logo.png') {
        Copy-Item -LiteralPath (Join-Path $icons $icon) -Destination $assets.FullName
    }
    Copy-Item -LiteralPath $exe -Destination (Join-Path $payload.FullName 'microchat.exe')

    $manifest = @"
<?xml version="1.0" encoding="utf-8"?>
<Package xmlns="http://schemas.microsoft.com/appx/manifest/foundation/windows10"
         xmlns:uap="http://schemas.microsoft.com/appx/manifest/uap/windows10"
         xmlns:uap11="http://schemas.microsoft.com/appx/manifest/uap/windows10/11"
         xmlns:rescap="http://schemas.microsoft.com/appx/manifest/foundation/windows10/restrictedcapabilities"
         IgnorableNamespaces="uap uap11 rescap">
  <Identity Name="$PackageName" Publisher="$publisherXml" Version="$PackageVersion" ProcessorArchitecture="x64" />
  <Properties>
    <DisplayName>$displayNameXml</DisplayName>
    <PublisherDisplayName>$publisherDisplayNameXml</PublisherDisplayName>
    <Logo>Assets\StoreLogo.png</Logo>
  </Properties>
  <Dependencies>
    <TargetDeviceFamily Name="Windows.Desktop" MinVersion="10.0.19041.0" MaxVersionTested="10.0.26100.0" />
  </Dependencies>
  <Resources>
    <Resource Language="pt-BR" />
  </Resources>
  <Applications>
    <Application Id="MicroChat" Executable="microchat.exe" EntryPoint="Windows.FullTrustApplication">
      <uap:VisualElements DisplayName="$displayNameXml" Description="Chamadas e chat para pequenos grupos."
                          Square150x150Logo="Assets\Square150x150Logo.png"
                          Square44x44Logo="Assets\Square44x44Logo.png"
                          BackgroundColor="transparent" />
    </Application>
  </Applications>
  <Capabilities>
    <uap11:Capability Name="graphicsCaptureWithoutBorder" />
    <rescap:Capability Name="runFullTrust" />
  </Capabilities>
</Package>
"@
    [IO.File]::WriteAllText((Join-Path $payload.FullName 'AppxManifest.xml'), $manifest)

    $package = Join-Path $staging 'package.msix'
    & $makeAppx pack /d $payload.FullName /p $package /h SHA256
    if ($LASTEXITCODE -ne 0) {
        throw "MakeAppx failed (exit code $LASTEXITCODE)."
    }
    Move-Item -LiteralPath $package -Destination $destination -Force
    Get-Item -LiteralPath $destination
} finally {
    if (Test-Path -LiteralPath $staging) {
        Remove-Item -LiteralPath $staging -Recurse -Force
    }
}
