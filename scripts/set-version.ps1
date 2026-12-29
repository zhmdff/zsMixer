param(
    [Parameter(Mandatory)][ValidateSet('patch', 'minor', 'major')][string]$Bump,
    [string]$Root = (Join-Path $PSScriptRoot '..')
)

$ErrorActionPreference = 'Stop'

$cargoPath = (Resolve-Path (Join-Path $Root 'Cargo.toml')).Path
$tauriPath = (Resolve-Path (Join-Path $Root 'tauri.conf.json')).Path
$cargo = [IO.File]::ReadAllText($cargoPath)
$tauri = [IO.File]::ReadAllText($tauriPath)

# Only the package version starts a line with `version = `.
$pattern = [regex]'(?m)^version = "(\d+)\.(\d+)\.(\d+)"'
$match = $pattern.Match($cargo)
if (-not $match.Success) { throw 'No package version in Cargo.toml.' }
$major, $minor, $patch = $match.Groups[1..3] | ForEach-Object { [int]$_.Value }
$old = "$major.$minor.$patch"
$new = switch ($Bump) {
    'major' { "$($major + 1).0.0" }
    'minor' { "$major.$($minor + 1).0" }
    'patch' { "$major.$minor.$($patch + 1)" }
}

if (-not $tauri.Contains("`"version`": `"$old`"")) { throw "tauri.conf.json is not at version $old." }

[IO.File]::WriteAllText($cargoPath, $pattern.Replace($cargo, "version = `"$new`"", 1))
[IO.File]::WriteAllText($tauriPath, $tauri.Replace("`"version`": `"$old`"", "`"version`": `"$new`""))
$new
