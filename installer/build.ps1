# Builds build\termwall-setup-<version>.exe: termwall.exe and termwallw.exe (cargo, release) with
# the page, packed by Inno Setup. Runs locally (Rust, Python and Inno Setup installed) and in GitHub
# Actions.
#
#     powershell -ExecutionPolicy Bypass -File installer\build.ps1
#
# The version comes from Cargo.toml. ISCC.exe is looked up on PATH and in Inno Setup's usual
# folders; $env:ISCC overrides. The MSVC toolchain links WebView2's loader into the exe; with the
# GNU toolchain WebView2Loader.dll is staged next to it.
#
# Signed releases (docs/signing.md) take two steps, because the signing happens somewhere else:
#
#     build.ps1 -Step unsigned      build\unsigned: termwall.exe, termwallw.exe, uninstaller.exe
#     (those three come back signed)
#     build.ps1 -Step pack -Signed DIR    the installer from the signed ones; sign that too

param(
    [ValidateSet('all', 'unsigned', 'pack')][string]$Step = 'all',
    [string]$Signed = ''
)

$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot -Parent
$build = Join-Path $root 'build'
$stage = Join-Path $build 'stage'
$uninst = Join-Path $build 'uninstaller'   # where Inno Setup keeps the uninstaller to be signed

$version = (Select-String -Path (Join-Path $root 'Cargo.toml') -Pattern '^version = "(.+)"').Matches[0].Groups[1].Value
Write-Host "termwall $version"

$iscc = $env:ISCC
if (-not $iscc) { $iscc = (Get-Command ISCC.exe -ErrorAction SilentlyContinue).Source }
foreach ($c in "${env:ProgramFiles(x86)}\Inno Setup 6\ISCC.exe", "$env:ProgramFiles\Inno Setup 6\ISCC.exe",
               "$env:LOCALAPPDATA\Programs\Inno Setup 6\ISCC.exe") {
    if (-not $iscc -and (Test-Path $c)) { $iscc = $c }
}
if (-not $iscc) { throw 'ISCC.exe (Inno Setup 6) not found - winget install JRSoftware.InnoSetup' }
$iss = Join-Path $PSScriptRoot 'termwall.iss'

if ($Step -ne 'pack') {
    # 1. the program
    Push-Location $root
    try {
        cargo build --release --locked
        if ($LASTEXITCODE -ne 0) { throw 'cargo build failed' }
    } finally { Pop-Location }
    $target = if ($env:CARGO_TARGET_DIR) { $env:CARGO_TARGET_DIR } else { Join-Path $root 'target' }
    $release = Join-Path $target 'release'

    # 2. the stage: what gets installed
    if (Test-Path $stage) { Remove-Item $stage -Recurse -Force }
    New-Item -ItemType Directory -Force $stage | Out-Null
    foreach ($f in 'termwall.exe', 'termwallw.exe') { Copy-Item (Join-Path $release $f) $stage }
    if (rustc -vV | Select-String 'host: .*-gnu') {
        $loader = Get-ChildItem $release -Filter 'WebView2Loader.dll' -Recurse | Select-Object -First 1
        if (-not $loader) { throw 'WebView2Loader.dll not found for the GNU build' }
        Copy-Item $loader.FullName $stage
    }
    foreach ($f in 'index.html', 'logos.js', 'project.json', 'README.md', 'LICENSE') {
        Copy-Item (Join-Path $root $f) $stage
    }
    Copy-Item (Join-Path $root 'fonts') $stage -Recurse  # bundled web fonts and their licenses

    # 3. the staged program must really run
    & (Join-Path $stage 'termwall.exe') --selftest
    if ($LASTEXITCODE -ne 0) { throw 'selftest failed in the staged program' }
    Remove-Item (Join-Path $stage 'selftest-tmp') -Recurse -Force -ErrorAction SilentlyContinue

    # and not only here: nothing it needs may be missing on a fresh Windows
    python (Join-Path $root 'tools\check_imports.py') (Join-Path $stage 'termwall.exe') (Join-Path $stage 'termwallw.exe')
    if ($LASTEXITCODE -ne 0) { throw 'a staged program needs a DLL that Windows does not have' }
}

if ($Step -eq 'unsigned') {
    # Inno Setup writes its uninstaller out and stops, asking for a signature: that stop is expected
    if (Test-Path $uninst) { Remove-Item $uninst -Recurse -Force }
    New-Item -ItemType Directory -Force $uninst | Out-Null
    & $iscc "/DAppVersion=$version" "/DSignedUninstallerDir=$uninst" $iss | Out-Host
    $e32 = @(Get-ChildItem $uninst -Filter '*.e32')
    if ($e32.Count -ne 1) { throw "expected one uninstaller to sign in $uninst, found $($e32.Count)" }
    $out = Join-Path $build 'unsigned'
    if (Test-Path $out) { Remove-Item $out -Recurse -Force }
    New-Item -ItemType Directory -Force $out | Out-Null
    foreach ($f in 'termwall.exe', 'termwallw.exe') { Copy-Item (Join-Path $stage $f) $out }
    Copy-Item $e32[0].FullName (Join-Path $out 'uninstaller.exe')
    Write-Host "to be signed: $out"
    exit 0
}

$defines = @("/DAppVersion=$version")
if ($Step -eq 'pack') {
    foreach ($f in 'termwall.exe', 'termwallw.exe', 'uninstaller.exe') {
        $s = Join-Path $Signed $f
        if ((Get-AuthenticodeSignature $s).Status -eq 'NotSigned') { throw "$s is not signed" }
    }
    foreach ($f in 'termwall.exe', 'termwallw.exe') { Copy-Item (Join-Path $Signed $f) $stage -Force }
    $e32 = @(Get-ChildItem $uninst -Filter '*.e32')
    if ($e32.Count -ne 1) { throw "run -Step unsigned first: no uninstaller in $uninst" }
    Copy-Item (Join-Path $Signed 'uninstaller.exe') $e32[0].FullName -Force
    $defines += "/DSignedUninstallerDir=$uninst"
}

# 4. Inno Setup
& $iscc @defines $iss
if ($LASTEXITCODE -ne 0) { throw 'Inno Setup failed' }

$exe = Join-Path $build "termwall-setup-$version.exe"
$hash = (Get-FileHash $exe -Algorithm SHA256).Hash
Write-Host "built $exe"
Write-Host "sha256 $hash"
