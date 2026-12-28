param(
    [switch]$SkipBuild
)
$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
Set-Location $root
$env:DOTNET_CLI_TELEMETRY_OPTOUT = '1'
$env:DOTNET_NOLOGO = '1'
$env:MCSEEDR_TEST_FEED = $null
$env:CFLAGS = "/d1trimfile:$HOME\"
$home_path = $HOME -replace '\\', '\\'
$private = @('--config', "target.x86_64-pc-windows-msvc.rustflags=[`"--remap-path-prefix=$home_path=~`"]")

if (-not (Get-Command dotnet -ErrorAction SilentlyContinue)) {
    throw 'The installer is made with Velopack, which needs the .NET SDK 8 or newer. Get it from https://dotnet.microsoft.com/download'
}
if ([IO.File]::ReadAllText("$root/Cargo.toml") -notmatch '(?m)^version\s*=\s*"([^"]+)"') { throw 'workspace version not found' }
$version = $Matches[1]
$tag = "v$version"
$released = git rev-parse -q --verify "refs/tags/$tag^{commit}"
if ($released -and $released -ne (git rev-parse HEAD)) {
    throw "$tag is already tagged at another commit. Raise the version in Cargo.toml and add it to CHANGELOG.md first."
}
$changes = [IO.File]::ReadAllText("$root/CHANGELOG.md")
$section = [regex]::Match($changes, "(?ms)^## $([regex]::Escape($version))(?![\w.])[^\r\n]*\r?\n(.*?)(?=^## |\z)")
if (-not $section.Success) { throw "CHANGELOG.md has no section for $version" }

if (-not $SkipBuild) {
    cargo build --workspace --release @private
    if ($LASTEXITCODE -ne 0) { throw 'cargo build --workspace --release failed' }
}
$env:MCSEEDR_PAYLOAD = $null
cargo build --release -p mcseedr-setup @private
if ($LASTEXITCODE -ne 0) { throw 'cargo build --release -p mcseedr-setup failed' }

$stage = "$root/target/package/$tag"
if (Test-Path $stage) { Remove-Item $stage -Recurse -Force }
New-Item -ItemType Directory -Path $stage -Force | Out-Null
$files = @(
    'target/release/mcseedr-ui.exe',
    'target/release/mcseedr.exe',
    'native/dxc/x64/dxcompiler.dll',
    'tools/package/README.txt',
    'LICENSE',
    'THIRD_PARTY_NOTICES.md'
)
foreach ($file in $files) {
    if (-not (Test-Path $file)) { throw "missing package input $file" }
    Copy-Item $file $stage
}
Copy-Item 'target/release/mcseedr-setup.exe' "$stage/uninstall.exe"
foreach ($name in 'mcseedr-ui.exe', 'mcseedr.exe', 'uninstall.exe') {
    if ([Text.Encoding]::ASCII.GetString([IO.File]::ReadAllBytes("$stage/$name")) -match 'VCRUNTIME\d+\.dll') {
        throw "$name needs the Visual C++ runtime, which a fresh Windows does not have"
    }
}
$program = [Text.Encoding]::ASCII.GetString([IO.File]::ReadAllBytes("$stage/mcseedr-ui.exe"))
if (-not $program.Contains('https://github.com/PatrickJnr/MCSEEDR/releases')) {
    throw 'mcseedr-ui.exe does not look for updates in the official place'
}

$releases = "$root/dist/releases"
$upload = "$root/dist/$tag"
$notes = "$root/dist/notes-$tag.md"
New-Item -ItemType Directory -Path $releases -Force | Out-Null
if (Test-Path $upload) { Remove-Item $upload -Recurse -Force }
New-Item -ItemType Directory -Path $upload | Out-Null
[IO.File]::WriteAllText($notes, $section.Groups[1].Value.Trim() + "`n")

dotnet tool restore
if ($LASTEXITCODE -ne 0) { throw 'dotnet tool restore failed' }
$options = @(
    '--packId', 'GrimTech.MCSEEDR',
    '--packVersion', $version,
    '--packDir', $stage,
    '--mainExe', 'mcseedr-ui.exe',
    '--packTitle', 'MCSEEDR',
    '--packAuthors', 'GrimTech',
    '--runtime', 'win-x64',
    '--icon', 'assets/branding/icon/mcseedr-icon.ico',
    '--releaseNotes', $notes,
    '--outputDir', $releases
)
dotnet vpk --skip-updates --yes --legacyConsole pack @options
if ($LASTEXITCODE -ne 0) { throw 'vpk pack failed' }

$assets = ([IO.File]::ReadAllText("$releases/releases.win.json") | ConvertFrom-Json).Assets
if ($assets[0].Version -ne $version) {
    throw "dist/releases already holds $($assets[0].Version), which is higher than $version"
}
foreach ($asset in $assets | Where-Object { $_.Version -eq $version }) {
    $package = "$releases/$($asset.FileName)"
    if ((Get-FileHash $package -Algorithm SHA256).Hash -ne $asset.SHA256) { throw "$package does not match its hash in the feed" }
    Copy-Item $package $upload
}
Copy-Item "$releases/releases.win.json" $upload
$carried = "$releases/GrimTech.MCSEEDR-win-Setup.exe"
$env:MCSEEDR_PAYLOAD = $carried
try {
    cargo build --release -p mcseedr-setup @private
    if ($LASTEXITCODE -ne 0) { throw 'cargo build --release -p mcseedr-setup failed' }
} finally {
    $env:MCSEEDR_PAYLOAD = $null
}
$setup = "$upload/MCSEEDR-windows-x64-setup.exe"
Copy-Item 'target/release/mcseedr-setup.exe' $setup
if ((Get-Item $setup).Length -le (Get-Item $carried).Length) { throw 'the setup does not carry the program' }
Remove-Item $carried
$portable = "$upload/MCSEEDR-windows-x64-portable.zip"
Move-Item "$releases/GrimTech.MCSEEDR-win-Portable.zip" $portable

Add-Type -AssemblyName System.IO.Compression, System.IO.Compression.FileSystem
$archive = $null
for ($try = 1; -not $archive; $try++) {
    try {
        $archive = [IO.Compression.ZipFile]::Open($portable, 'Update')
    } catch {
        if ($try -eq 30) { throw }
        Start-Sleep -Seconds 1
    }
}
try {
    $archive.GetEntry('current/uninstall.exe').Delete()
    [void][IO.Compression.ZipFileExtensions]::CreateEntryFromFile($archive, "$stage/README.txt", 'README.txt')
    $names = @($archive.Entries | ForEach-Object { $_.FullName })
} finally {
    $archive.Dispose()
}
$expected = @('.portable', 'MCSEEDR.exe', 'Update.exe', 'README.txt', 'current/sq.version')
$expected += $files | ForEach-Object { 'current/' + (Split-Path -Leaf $_) }
if (Compare-Object $expected $names) { throw "the portable zip holds other files than expected: $($names -join ', ')" }

Write-Output ''
Write-Output "MCSEEDR $version is packed in dist\$tag. All of these files belong to the release:"
Get-ChildItem $upload | ForEach-Object {
    $hash = (Get-FileHash $_.FullName -Algorithm SHA256).Hash.ToLowerInvariant()
    '{0,6:N1} MB  {1}  {2}' -f ($_.Length / 1MB), $hash, $_.Name
}
Write-Output ''
if ($section.Value -match 'not released yet') { Write-Output "CHANGELOG.md still says that $version is not released yet." }
Write-Output 'Nothing has been published. Test the update with tools\test-update.ps1 before you publish.'
