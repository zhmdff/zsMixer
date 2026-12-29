param(
    [switch]$SkipTests
)

$ErrorActionPreference = 'Stop'

if ([Environment]::OSVersion.Platform -ne [PlatformID]::Win32NT) {
    throw 'The zsMixer installer must be built on Windows.'
}

$repoRoot = (Resolve-Path (Join-Path $PSScriptRoot '..')).Path
$metadataJson = & cargo metadata --no-deps --format-version 1
if ($LASTEXITCODE -ne 0) {
    throw 'cargo metadata failed.'
}
$metadata = ($metadataJson -join "`n") | ConvertFrom-Json
$package = $metadata.packages | Where-Object { $_.name -eq 'zsmixer' } | Select-Object -First 1
if ($null -eq $package) {
    throw 'Could not find the zsmixer package in Cargo metadata.'
}

$isccCommand = Get-Command 'ISCC.exe' -ErrorAction SilentlyContinue
if ($null -ne $isccCommand) {
    $iscc = $isccCommand.Source
} else {
    $knownPaths = @(
        (Join-Path ${env:ProgramFiles(x86)} 'Inno Setup 6\ISCC.exe'),
        (Join-Path $env:ProgramFiles 'Inno Setup 6\ISCC.exe')
    )
    $iscc = $knownPaths | Where-Object { Test-Path $_ } | Select-Object -First 1
}
if ([string]::IsNullOrWhiteSpace($iscc)) {
    throw 'Inno Setup 6 was not found. Install it and ensure ISCC.exe is on PATH.'
}

$distDir = Join-Path $repoRoot 'dist'
New-Item -ItemType Directory -Force -Path $distDir | Out-Null

Push-Location $repoRoot
try {
    if (-not $SkipTests) {
        & cargo test --locked
        if ($LASTEXITCODE -ne 0) {
            throw 'cargo test failed.'
        }
    }

    & cargo build --locked --release
    if ($LASTEXITCODE -ne 0) {
        throw 'cargo build --release failed.'
    }

    $builtExe = Join-Path $metadata.target_directory 'release\zsmixer.exe'
    if (-not (Test-Path $builtExe)) {
        throw "Cargo reported a successful build, but the executable was not found: $builtExe"
    }

    Copy-Item -Force $builtExe (Join-Path $distDir 'zsMixer.exe')
    Copy-Item -Force (Join-Path $repoRoot 'README.md') $distDir
    Copy-Item -Force (Join-Path $repoRoot 'config.example.toml') $distDir

    & $iscc "/DAppVersion=$($package.version)" "/DBuildDir=$distDir" 'installer\zsMixer.iss'
    if ($LASTEXITCODE -ne 0) {
        throw 'Inno Setup compilation failed.'
    }
} finally {
    Pop-Location
}

Write-Host ''
Write-Host 'Build complete:'
Write-Host "  Executable: $(Join-Path $distDir 'zsMixer.exe')"
Write-Host "  Installer:  $(Join-Path $distDir "zsMixer-Setup-$($package.version).exe")"
