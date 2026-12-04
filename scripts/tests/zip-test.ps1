# Test for scripts/windows/package-zip.ps1. Run on Windows: pwsh scripts/tests/zip-test.ps1
$ErrorActionPreference = 'Stop'
$root = (Resolve-Path (Join-Path $PSScriptRoot '..\..')).Path
$script = Join-Path $root 'scripts\windows\package-zip.ps1'
$work = Join-Path ([System.IO.Path]::GetTempPath()) ("22nd-ziptest-" + [guid]::NewGuid().ToString('N'))
$fakeTarget = Join-Path $work 'target'
$fakeRel = Join-Path $fakeTarget 'x86_64-pc-windows-msvc\release'
New-Item -ItemType Directory -Force -Path $fakeRel | Out-Null
Set-Content -Path (Join-Path $fakeRel '22nd.exe') -Value 'MZ fake'
$env:CARGO_TARGET_DIR = $fakeTarget
function Fail([string]$m) { Write-Error "FAIL $m"; exit 1 }
function Pass([string]$m) { Write-Host "PASS $m" }
$powershell = (Get-Process -Id $PID).Path
try {
    $out = Join-Path $work 'dist'
    $zip = (& $powershell -NoProfile -File $script -NoBuild -OutDir $out | Select-Object -Last 1)
    if ($LASTEXITCODE -ne 0) { Fail 'package-zip exited non-zero' }
    if ((Split-Path $zip -Leaf) -notmatch '^22nd-\d+\.\d+\.\d+.*-windows-x64\.zip$') { Fail "bad name: $zip" }
    Pass 'name pattern'
    Add-Type -AssemblyName System.IO.Compression.FileSystem
    $z = [System.IO.Compression.ZipFile]::OpenRead($zip)
    try { $names = $z.Entries | ForEach-Object { $_.FullName -replace '/', '\' } | Sort-Object } finally { $z.Dispose() }
    $want = @('22nd.exe', '22nd.ico', 'LICENSE', 'README-windows.txt',
              'licenses\LICENSE-Lucide.txt', 'licenses\OFL-Doto.txt', 'licenses\OFL-IBMPlexMono.txt') | Sort-Object
    if (($names -join '|') -ne ($want -join '|')) { Fail "file list: $($names -join ', ')" }
    Pass 'exact file list'
    if (Get-ChildItem $out -Force | Where-Object { $_.Name -like '*.tmp*' }) { Fail 'temp file left behind' }
    Pass 'no temp left'

    # a stale exe (older than the sources) must fail
    (Get-Item (Join-Path $fakeRel '22nd.exe')).LastWriteTime = (Get-Date).AddYears(-1)
    $msg = (& $powershell -NoProfile -File $script -NoBuild -OutDir (Join-Path $work 'dist3') 2>&1 | Out-String)
    if ($LASTEXITCODE -eq 0) { Fail 'stale exe did not fail' }
    if ($msg -notmatch 'stale exe') { Fail "wrong failure reason: $msg" }
    Pass 'stale exe fails'
    (Get-Item (Join-Path $fakeRel '22nd.exe')).LastWriteTime = Get-Date

    # missing licence must fail: point the script at a copy of the repo layout without it
    $fake = Join-Path $work 'repo'
    New-Item -ItemType Directory -Force -Path (Join-Path $fake 'scripts\windows') | Out-Null
    Copy-Item $script (Join-Path $fake 'scripts\windows\')
    Copy-Item (Join-Path $root 'scripts\windows\README-windows.txt') (Join-Path $fake 'scripts\windows\')
    Copy-Item (Join-Path $root 'LICENSE') $fake
    Copy-Item (Join-Path $root 'crates') (Join-Path $fake 'crates') -Recurse
    Remove-Item (Join-Path $fake 'crates\ui\assets\fonts\OFL-Doto.txt') -Force
    $msg = (& $powershell -NoProfile -File (Join-Path $fake 'scripts\windows\package-zip.ps1') -NoBuild -OutDir (Join-Path $work 'dist2') 2>&1 | Out-String)
    if ($LASTEXITCODE -eq 0) { Fail 'missing licence did not fail' }
    if ($msg -notmatch 'missing input: .*OFL-Doto\.txt') { Fail "wrong failure reason: $msg" }
    Pass 'missing licence fails'
} finally {
    Remove-Item -LiteralPath $work -Recurse -Force -ErrorAction SilentlyContinue
}
