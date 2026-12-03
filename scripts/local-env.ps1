# Shared local/CI build environment. Dot-source this file; it never starts a
# build or changes machine-wide state. Existing dependency overrides win.
$ErrorActionPreference = 'Stop'

$soundAppRepo = Split-Path -Parent $PSScriptRoot
$nuiRepo = [System.IO.Path]::GetFullPath((Join-Path $soundAppRepo '..\nUI_rust'))
if (-not (Test-Path (Join-Path $nuiRepo 'crates\nui\Cargo.toml'))) {
    throw "nUI_rust must be checked out next to soundApp_R. Expected: $nuiRepo`nClone with: git clone https://github.com/herrbasan/nUI_rust `"$nuiRepo`""
}

$ffmpeg = Join-Path $soundAppRepo '.deps\release\ffmpeg'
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
        throw "Build dependency missing: $path`nRun .\scripts\prepare-ci-deps.ps1 once to download the pinned FFmpeg/SoundFont bundle."
    }
}
