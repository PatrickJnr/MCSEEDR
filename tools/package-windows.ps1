param(
    [switch]$SkipBuild
)
$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
Set-Location $root
if (-not $SkipBuild) {
    cargo build --workspace --release
    if ($LASTEXITCODE -ne 0) { throw 'cargo build --workspace --release failed' }
}
$cargo = Get-Content (Join-Path $root 'Cargo.toml') -Raw
if ($cargo -notmatch '(?m)^version\s*=\s*"([^"]+)"') { throw 'workspace version not found' }
$version = $Matches[1]
$stage = Join-Path $root "target/package/MCSEEDR-$version-windows-x64"
if (Test-Path $stage) { Remove-Item $stage -Recurse -Force }
New-Item -ItemType Directory -Path $stage -Force | Out-Null
$files = @(
    @{ Source = 'target/release/mcseedr-ui.exe'; Name = 'mcseedr-ui.exe' },
    @{ Source = 'target/release/mcseedr.exe'; Name = 'mcseedr.exe' },
    @{ Source = 'native/dxc/x64/dxcompiler.dll'; Name = 'dxcompiler.dll' },
    @{ Source = 'tools/package/README.txt'; Name = 'README.txt' },
    @{ Source = 'tools/package/ASSETS.txt'; Name = 'ASSETS.txt' },
    @{ Source = 'LICENSE'; Name = 'LICENSE' },
    @{ Source = 'THIRD_PARTY_NOTICES.md'; Name = 'THIRD_PARTY_NOTICES.md' }
)
foreach ($file in $files) {
    $source = Join-Path $root $file.Source
    if (-not (Test-Path $source)) { throw "missing package input $($file.Source)" }
    Copy-Item $source (Join-Path $stage $file.Name)
}
$dist = Join-Path $root 'dist'
New-Item -ItemType Directory -Path $dist -Force | Out-Null
$zip = Join-Path $dist "MCSEEDR-$version-windows-x64.zip"
Get-ChildItem -Path $dist -Force | Where-Object { $_.FullName -ne $zip } | Remove-Item -Recurse -Force
if (Test-Path $zip) { Remove-Item $zip -Force }
Compress-Archive -Path (Join-Path $stage '*') -DestinationPath $zip
$expectedNames = @('mcseedr-ui.exe', 'mcseedr.exe', 'dxcompiler.dll', 'README.txt', 'ASSETS.txt', 'LICENSE', 'THIRD_PARTY_NOTICES.md') | Sort-Object
Add-Type -AssemblyName System.IO.Compression.FileSystem
$archive = [System.IO.Compression.ZipFile]::OpenRead($zip)
try {
    $actualNames = @($archive.Entries | ForEach-Object { $_.FullName } | Sort-Object)
    if (Compare-Object $expectedNames $actualNames) { throw "archive contents mismatch: $($actualNames -join ', ')" }
} finally {
    $archive.Dispose()
}
$leftover = @(Get-ChildItem -Path $dist -Force | Where-Object { $_.Name -ne (Split-Path -Leaf $zip) })
if ($leftover.Count -gt 0) { throw "dist contains extra files: $($leftover.Name -join ', ')" }
$hash = (Get-FileHash $zip -Algorithm SHA256).Hash.ToLowerInvariant()
$size = (Get-Item $zip).Length
Write-Output "package: $zip"
Write-Output "size: $size bytes"
Write-Output "sha256: $hash"
