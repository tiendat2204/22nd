# Build the portable 22nd Windows zip.
# usage: pwsh scripts/windows/package-zip.ps1 [-Profile release] [-OutDir dist] [-NoBuild]
# Output: <OutDir>\22nd-<version>-windows-x64.zip (last stdout line is its path).
# PowerShell 5.1+; no external tools besides cargo.
param([string]$Profile = 'release', [string]$OutDir = 'dist', [switch]$NoBuild)
$ErrorActionPreference = 'Stop'

function Fail([string]$msg) { [Console]::Error.WriteLine("package-zip.ps1: $msg"); exit 1 }

$root = (Resolve-Path (Join-Path $PSScriptRoot '..\..')).Path
$targetDir = if ($env:CARGO_TARGET_DIR) { $env:CARGO_TARGET_DIR } else { Join-Path $root 'target' }
# Always build and package for an explicit triple: an explicit --target overrides
# CARGO_BUILD_TARGET and build.target, so the exe is always at target\<triple>\<profile>.
$triple = 'x86_64-pc-windows-msvc'
# cargo's "dev" profile lands in target\debug
$profileDir = if ($Profile -eq 'dev') { 'debug' } else { $Profile }

if (-not $NoBuild) {
    Push-Location $root
    try {
        if ($Profile -eq 'release') { & cargo build --release --target $triple -p twenty2nd }
        else { & cargo build --profile $Profile --target $triple -p twenty2nd }
        if ($LASTEXITCODE -ne 0) { Fail 'cargo build failed' }
    } finally { Pop-Location }
}

# destination name -> source (same licence set as scripts/bundle.sh, plus Lucide)
$files = [ordered]@{
    '22nd.exe'                        = Join-Path $targetDir "$triple\$profileDir\22nd.exe"
    '22nd.ico'                        = Join-Path $root 'crates\app\assets\icon\22nd.ico'
    'LICENSE'                         = Join-Path $root 'LICENSE'
    'licenses\OFL-IBMPlexMono.txt'    = Join-Path $root 'crates\app\assets\fonts\OFL.txt'
    'licenses\OFL-Doto.txt'           = Join-Path $root 'crates\ui\assets\fonts\OFL-Doto.txt'
    'licenses\LICENSE-Lucide.txt'     = Join-Path $root 'crates\ui\assets\fonts\LICENSE-Lucide.txt'
    'README-windows.txt'              = Join-Path $PSScriptRoot 'README-windows.txt'
}
foreach ($k in $files.Keys) {
    if (-not (Test-Path -LiteralPath $files[$k] -PathType Leaf)) { Fail "missing input: $($files[$k])" }
}

# -NoBuild only: refuse an exe older than the sources (a heuristic; after our own successful
# cargo build the exe is current by definition, even if a test-only file is newer).
$exe = Get-Item -LiteralPath $files['22nd.exe']
if ($NoBuild) {
$newest = Get-ChildItem -Path (Join-Path $root 'crates') -Recurse -File -Include '*.rs', 'Cargo.toml' |
    Sort-Object LastWriteTimeUtc -Descending | Select-Object -First 1
foreach ($extra in 'Cargo.toml', 'Cargo.lock') {
    $f = Get-Item -LiteralPath (Join-Path $root $extra) -ErrorAction SilentlyContinue
    if ($f -and (-not $newest -or $f.LastWriteTimeUtc -gt $newest.LastWriteTimeUtc)) { $newest = $f }
}
if ($newest -and $exe.LastWriteTimeUtc -lt $newest.LastWriteTimeUtc) {
    Fail "stale exe: $($exe.FullName) is older than $($newest.FullName); rebuild"
}
}

Push-Location $root
try {
    $pkg = (& cargo pkgid -p twenty2nd) | Select-Object -First 1
    if ($LASTEXITCODE -ne 0 -or -not $pkg) { Fail 'cargo pkgid failed' }
} finally { Pop-Location }
$version = ($pkg.Trim() -split '[@#]')[-1]
if (-not $version) { Fail "cannot derive version from '$pkg'" }

if (-not [System.IO.Path]::IsPathRooted($OutDir)) { $OutDir = Join-Path (Get-Location).Path $OutDir }
New-Item -ItemType Directory -Force -Path $OutDir | Out-Null
$zip = Join-Path $OutDir "22nd-$version-windows-x64.zip"
$tmpZip = Join-Path $OutDir ".22nd-$version.tmp.zip"  # Compress-Archive needs a .zip name
$stage = Join-Path ([System.IO.Path]::GetTempPath()) ("22nd-zip-" + [guid]::NewGuid().ToString('N'))
try {
    New-Item -ItemType Directory -Force -Path (Join-Path $stage 'licenses') | Out-Null
    foreach ($k in $files.Keys) { Copy-Item -LiteralPath $files[$k] -Destination (Join-Path $stage $k) }
    if (Test-Path -LiteralPath $tmpZip) { Remove-Item -LiteralPath $tmpZip -Force }
    Compress-Archive -Path (Join-Path $stage '*') -DestinationPath $tmpZip -Force
    Move-Item -LiteralPath $tmpZip -Destination $zip -Force
} catch {
    Fail "packaging failed: $($_.Exception.Message)"
} finally {
    Remove-Item -LiteralPath $stage -Recurse -Force -ErrorAction SilentlyContinue
    if (Test-Path -LiteralPath $tmpZip) { Remove-Item -LiteralPath $tmpZip -Force -ErrorAction SilentlyContinue }
}
Write-Output $zip
