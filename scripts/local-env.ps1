# Shared local/CI build environment. Dot-source this file; it never starts a
# build or changes machine-wide state. Existing dependency overrides win.
$ErrorActionPreference = 'Stop'

$soundAppRepo = Split-Path -Parent $PSScriptRoot
$nuiRepo = [System.IO.Path]::GetFullPath((Join-Path $soundAppRepo '..\nUI_rust'))
if (-not (Test-Path (Join-Path $nuiRepo 'crates\nui\Cargo.toml'))) {
    throw "nUI_rust must be checked out next to soundApp_R. Expected: $nuiRepo`nClone with: git clone https://github.com/herrbasan/nUI_rust `"$nuiRepo`""
}

$ffmpeg = Join-Path $soundAppRepo '.deps\release\ffmpeg'
$usingPinnedFfmpeg = -not ($env:SOUNDAPP_FFMPEG_INCLUDE -or $env:SOUNDAPP_FFMPEG_LIB -or $env:SOUNDAPP_FFMPEG_BIN)
if (-not $env:SOUNDAPP_FFMPEG_INCLUDE) { $env:SOUNDAPP_FFMPEG_INCLUDE = Join-Path $ffmpeg 'include' }
if (-not $env:SOUNDAPP_FFMPEG_LIB) { $env:SOUNDAPP_FFMPEG_LIB = Join-Path $ffmpeg 'lib' }
if (-not $env:SOUNDAPP_FFMPEG_BIN) { $env:SOUNDAPP_FFMPEG_BIN = Join-Path $ffmpeg 'bin' }
if (-not $env:SOUNDAPP_SOUNDFONT) {
    $env:SOUNDAPP_SOUNDFONT = Join-Path $soundAppRepo '.deps\release\soundfonts\default.sf2'
}

foreach ($path in @(
    $env:SOUNDAPP_FFMPEG_INCLUDE,
    $env:SOUNDAPP_FFMPEG_LIB,
    $env:SOUNDAPP_FFMPEG_BIN,
    $env:SOUNDAPP_SOUNDFONT
)) {
    if (-not (Test-Path $path)) {
        throw "Build dependency missing: $path`nRun .\scripts\prepare-ci-deps.ps1 once to download the pinned LGPL FFmpeg 8.1/SoundFont bundle."
    }
}

if ($usingPinnedFfmpeg) {
    $ffmpegLicense = Join-Path $ffmpeg 'LICENSE.txt'
    $ffmpegSourceNotice = Join-Path $ffmpeg 'SOURCE-NOTICE.txt'
    foreach ($path in @($ffmpegLicense, $ffmpegSourceNotice)) {
        if (-not (Test-Path $path)) {
            throw "Pinned FFmpeg provenance missing: $path`nRun .\scripts\prepare-ci-deps.ps1 to restore the verified LGPL bundle."
        }
    }
    $licenseText = [System.IO.File]::ReadAllText($ffmpegLicense)
    if ($licenseText -notmatch 'GNU LESSER GENERAL PUBLIC LICENSE' -or
        $licenseText -notmatch 'Version 3, 29 June 2007') {
        throw "Pinned FFmpeg license is not LGPL v3: $ffmpegLicense`nRun .\scripts\prepare-ci-deps.ps1 to restore the verified bundle."
    }
}

# Bungee Basic (third-party, MPL-2.0) is statically linked into soundapp_r and is
# the default Pitch/Time engine. The pinned checkout lives in the ignored .deps tree.
$bungee = Join-Path $soundAppRepo '.deps\bungee'
$bungeePin = 'f52feafedd8e7423982daba1a9a48f7ddfd76f85'
$bungeeHint = "Run .\scripts\prepare-bungee.ps1 once to clone Bungee at the pinned commit ($bungeePin) with its eigen/pffft submodules."
foreach ($path in @(
    (Join-Path $bungee 'bungee\Bungee.h'),
    (Join-Path $bungee 'bungee\Stream.h'),
    (Join-Path $bungee 'submodules\eigen\Eigen\Core'),
    (Join-Path $bungee 'submodules\pffft\pffft.c'),
    (Join-Path $bungee 'submodules\pffft\fftpack.c'),
    (Join-Path $bungee 'LICENSE')
)) {
    if (-not (Test-Path $path)) {
        throw "Build dependency missing: $path`n$bungeeHint"
    }
}
if (Test-Path (Join-Path $bungee '.git')) {
    $bungeeHead = (& git -C $bungee rev-parse HEAD 2>$null)
    if ($LASTEXITCODE -ne 0 -or -not $bungeeHead) {
        throw "Cannot read the Bungee checkout commit at $bungee.`n$bungeeHint"
    }
    if ($bungeeHead.Trim() -ne $bungeePin) {
        throw "Bungee checkout at $bungee is at $($bungeeHead.Trim()), expected pinned $bungeePin.`n$bungeeHint"
    }
    $bungeeSub = (& git -C $bungee submodule status) -join "`n"
    if ($LASTEXITCODE -ne 0 -or $bungeeSub -match '(^|\n)[+\-U]') {
        throw "Bungee submodules (eigen, pffft) are missing or not at the pinned gitlinks:`n$bungeeSub`n$bungeeHint"
    }
}
