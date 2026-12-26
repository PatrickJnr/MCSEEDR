param(
    [switch]$Broken
)
$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
Set-Location $root
$env:DOTNET_CLI_TELEMETRY_OPTOUT = '1'
$env:DOTNET_NOLOGO = '1'

if ([IO.File]::ReadAllText("$root/Cargo.toml") -notmatch '(?m)^version\s*=\s*"([^"]+)"') { throw 'workspace version not found' }
$version = $Matches[1]
$packed = "$root/dist/v$version"
if (-not (Test-Path "$packed/releases.win.json")) { throw "dist\v$version is missing. Run build.bat first." }

$lab = "$root/target/update-test"
$port = 8765
$env:MCSEEDR_TEST_FEED = "http://127.0.0.1:$port/releases"
$env:CARGO_PROFILE_RELEASE_LTO = 'off'
cargo build --release -p mcseedr-ui --target-dir $lab
if ($LASTEXITCODE -ne 0) { throw 'the test build failed' }
$env:MCSEEDR_TEST_FEED = $null
$env:CARGO_PROFILE_RELEASE_LTO = $null

foreach ($folder in 'stage', 'old', 'app', 'feed') {
    if (Test-Path "$lab/$folder") { Remove-Item "$lab/$folder" -Recurse -Force }
    New-Item -ItemType Directory -Path "$lab/$folder" | Out-Null
}
Copy-Item "$lab/release/mcseedr-ui.exe", 'native/dxc/x64/dxcompiler.dll' "$lab/stage"
dotnet tool restore
dotnet vpk --skip-updates --yes --legacyConsole pack --packId GrimTech.MCSEEDR --packVersion 0.0.1 --packDir "$lab/stage" --mainExe mcseedr-ui.exe --packTitle MCSEEDR --runtime win-x64 --noInst --outputDir "$lab/old"
if ($LASTEXITCODE -ne 0) { throw 'vpk pack failed' }
Expand-Archive "$lab/old/GrimTech.MCSEEDR-win-Portable.zip" "$lab/app"

$latest = "$lab/feed/releases/latest/download"
$files = "$lab/feed/releases/download/v$version"
New-Item -ItemType Directory -Path $latest, $files -Force | Out-Null
Copy-Item "$packed/releases.win.json" $latest
Copy-Item "$packed/*.nupkg" $files
if ($Broken) {
    foreach ($package in Get-ChildItem $files) {
        $bytes = [IO.File]::ReadAllBytes($package.FullName)
        $middle = [int]($bytes.Length / 2)
        $bytes[$middle] = $bytes[$middle] -bxor 255
        [IO.File]::WriteAllBytes($package.FullName, $bytes)
    }
}

$server = Start-Process python -ArgumentList '-m', 'http.server', $port, '--bind', '127.0.0.1', '--directory', "`"$lab/feed`"" -WindowStyle Hidden -PassThru
try {
    $env:MCSEEDR_USER_DIR = "$lab/user"
    Start-Process "$lab/app/MCSEEDR.exe"
    Write-Output ''
    Write-Output "MCSEEDR 0.0.1 starts with its own settings folder and offers $version. Press 'Update and restart' in the notice."
    if ($Broken) {
        Write-Output 'One byte of the package is wrong. The notice has to say that the file is damaged, and 0.0.1 has to go on running.'
    } else {
        Write-Output "The window has to close and open again as version $version, with the seed and the settings from before."
    }
    [void](Read-Host 'Press Enter here when that is done')
    $about = [xml][IO.File]::ReadAllText("$lab/app/current/sq.version")
    $now = $about.package.metadata.version
    $wanted = if ($Broken) { '0.0.1' } else { $version }
    if ($now -ne $wanted) { throw "the folder holds $now, but it should be $wanted" }
    Write-Output "Right: the folder holds $now."
} finally {
    $env:MCSEEDR_USER_DIR = $null
    Stop-Process $server
}
