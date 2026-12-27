$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
if ([IO.File]::ReadAllText("$root/Cargo.toml") -notmatch '(?m)^version\s*=\s*"(\d+\.\d+\.\d+)"') { throw 'workspace version not found' }
$version = $Matches[1]
$changes = [IO.File]::ReadAllText("$root/CHANGELOG.md")
$heading = [regex]::Match($changes, "(?m)^## $([regex]::Escape($version))(?![\w.])[^\r\n]*")
if (-not $heading.Success) { throw "CHANGELOG.md has no section for $version" }
$tag = git -C $root tag --list "v$version"
if ($LASTEXITCODE -ne 0) { throw 'the tags could not be read' }

$due = $false
if ($env:GITHUB_EVENT_NAME -ne 'push') {
    Write-Output "Only a push to main releases. This run only checks."
} elseif ($tag) {
    Write-Output "$version is released already. This run only checks."
} elseif ($heading.Value -match 'not released yet') {
    Write-Output "CHANGELOG.md says that $version is not released yet. This run only checks."
} else {
    $due = $true
    Write-Output "$version is new and is released after the checks."
}
if ($env:GITHUB_OUTPUT) {
    Add-Content -Path $env:GITHUB_OUTPUT -Value "version=$version", "due=$($due.ToString().ToLowerInvariant())"
}
