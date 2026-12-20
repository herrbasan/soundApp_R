# Build a runnable distribution of soundapp_r: everything the app needs at
# runtime, nothing else.
#
#   .\make-dist.ps1                 # assemble (and refresh) dist\soundapp_r\
#   .\make-dist.ps1 -NoZip         # skip the archive
#   .\make-dist.ps1 -NoSmokeTest   # skip the launch verification
#
# Contents:
#   soundapp_r.exe                  GUI-subsystem player
#   av*-62/60.dll, sw*-6/9.dll      FFmpeg 8.1 runtime DLLs (LGPL v3)
#   libfluidsynth-3.dll, sndfile.dll  FluidSynth runtime (LGPL)
#   soundfonts\default.sf2          General MIDI SoundFont (reference tree)
#   metronome\*.wav                 metronome clicks (falls back to synthesized)
#   licenses\                       upstream license + source notices
#   README.txt                      what this is
#
# libopenmpt (BSD-3-Clause) and Bungee Basic (MPL-2.0) are statically linked
# into the exe (no DLL).

param(
    [switch]$NoZip,
    [switch]$NoSmokeTest,
    [string]$SoundFont = ''
)

$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot  # repo root
Set-Location $root

$dist = Join-Path $root 'dist\soundapp_r'
$release = Join-Path $root 'target\release'
$refTree = 'D:\Work\_GIT\SoundApp'
$assetRoot = Join-Path $root 'crates\soundapp\assets'
$ffmpegRoot = if ($env:SOUNDAPP_FFMPEG_BIN) {
    Split-Path -Parent $env:SOUNDAPP_FFMPEG_BIN
} else {
    Join-Path $root '.deps\release\ffmpeg'
}
$ffmpegLicense = Join-Path $ffmpegRoot 'LICENSE.txt'
$ffmpegSourceNotice = Join-Path $ffmpegRoot 'SOURCE-NOTICE.txt'

# --- 0. Release build (skipped when fresh, forced by missing exe) ------------
$exe = Join-Path $release 'soundapp_r.exe'
if (-not (Test-Path $exe)) {
    Write-Output 'building release...'
    cargo build --release -p soundapp
    if ($LASTEXITCODE -ne 0) { throw 'cargo build --release failed' }
}

# --- 1. Clean staging ---------------------------------------------------------
if (Test-Path $dist) { Remove-Item $dist -Recurse -Force }
New-Item -ItemType Directory -Path $dist | Out-Null
New-Item -ItemType Directory -Path (Join-Path $dist 'soundfonts') | Out-Null
New-Item -ItemType Directory -Path (Join-Path $dist 'metronome') | Out-Null
New-Item -ItemType Directory -Path (Join-Path $dist 'licenses') | Out-Null
New-Item -ItemType Directory -Path (Join-Path $dist 'icons') | Out-Null

# --- 2. Binary + runtime DLLs -------------------------------------------------
$dlls = @(
    'avformat-62.dll', 'avcodec-62.dll', 'avutil-60.dll', 'swresample-6.dll',
    'avfilter-11.dll', 'avdevice-62.dll', 'swscale-9.dll',
    'libfluidsynth-3.dll', 'sndfile.dll'
)
Copy-Item $exe $dist
foreach ($dll in $dlls) {
    $src = Join-Path $release $dll
    if (-not (Test-Path $src)) { throw "runtime DLL missing (build first): $src" }
    Copy-Item $src $dist
}

# --- 2b. File-association and application icons -------------------------------
$iconDir = Join-Path $assetRoot 'icons'
Copy-Item (Join-Path $iconDir '*.ico') (Join-Path $dist 'icons')

# --- 3. SoundFont (General MIDI; required for MIDI playback) ------------------
$sf2 = if ($SoundFont) {
    $SoundFont
} elseif ($env:SOUNDAPP_SOUNDFONT) {
    $env:SOUNDAPP_SOUNDFONT
} elseif (Test-Path (Join-Path $assetRoot 'soundfonts\default.sf2')) {
    Join-Path $assetRoot 'soundfonts\default.sf2'
} else {
    Join-Path $refTree 'bin\soundfonts\default.sf2'
}
if (-not (Test-Path $sf2)) {
    throw "SoundFont missing: $sf2 - pass -SoundFont, set SOUNDAPP_SOUNDFONT, or put a GM .sf2 into dist\soundapp_r\soundfonts\"
}
Copy-Item $sf2 (Join-Path $dist 'soundfonts\default.sf2')

# --- 4. Metronome clicks (optional; app falls back to synthesized clicks) -----
foreach ($name in 'metronome-high.wav', 'metronome-low.wav') {
    $local = Join-Path $assetRoot "metronome\$name"
    $dev = Join-Path $refTree "bin\metronome\$name"
    $src = if (Test-Path $local) { $local } else { $dev }
    if (Test-Path $src) {
        Copy-Item $src (Join-Path $dist "metronome\$name")
    } else {
        Write-Output "note: $name missing - metronome will use synthesized clicks"
    }
}

# --- 5. License notices (vendored sources + runtime libraries) ----------------
$lic = Join-Path $dist 'licenses'
$bungeeRoot = Join-Path $root '.deps\bungee'
$bungeePinTag = 'v2.4.43'
$bungeePinCommit = 'f52feafedd8e7423982daba1a9a48f7ddfd76f85'
$bungeeLicense = Join-Path $bungeeRoot 'LICENSE'
if (-not (Test-Path $bungeeLicense)) {
    throw "Bungee license missing: $bungeeLicense (run .\scripts\prepare-bungee.ps1)"
}
Copy-Item $bungeeLicense (Join-Path $lic 'Bungee-MPL-2.0.txt')
Copy-Item (Join-Path $root 'crates\soundapp\vendor\fluidsynth\LICENSE') (Join-Path $lic 'FluidSynth-LGPL-2.1.txt')
Copy-Item (Join-Path $root 'crates\soundapp\vendor\libopenmpt\LICENSE') (Join-Path $lic 'libopenmpt-BSD-3-Clause.txt')
Copy-Item (Join-Path $root 'crates\soundapp\vendor\ffmpeg-decoder\LICENSE') (Join-Path $lic 'FFmpeg-Decoder-MIT.txt')
foreach ($path in @($ffmpegLicense, $ffmpegSourceNotice)) {
    if (-not (Test-Path $path)) {
        throw "FFmpeg license/provenance missing: $path (run .\scripts\prepare-ci-deps.ps1)"
    }
}
$ffmpegLicenseText = [System.IO.File]::ReadAllText($ffmpegLicense)
if ($ffmpegLicenseText -notmatch 'GNU LESSER GENERAL PUBLIC LICENSE' -or
    $ffmpegLicenseText -notmatch 'Version 3, 29 June 2007') {
    throw "FFmpeg runtime is not the verified LGPL v3 package: $ffmpegLicense"
}
Copy-Item $ffmpegLicense (Join-Path $lic 'FFmpeg-LGPL-3.0.txt')
Copy-Item $ffmpegSourceNotice (Join-Path $lic 'FFmpeg-SOURCE-NOTICE.txt')

$bungeeSourceNotice = @"
Bungee Basic - MPL-2.0 source and provenance notice
===================================================

Component : Bungee Basic (Bungee::Stretcher<Bungee::Basic> / Bungee::Stream)
License   : Mozilla Public License 2.0 (see Bungee-MPL-2.0.txt in this folder)
Upstream  : https://github.com/bungee-audio-stretch/bungee
Tag       : $bungeePinTag
Commit    : $bungeePinCommit
Submodules: submodules/eigen @ c29c800126982c561e8d0b9255dc65474cd98de3
            submodules/pffft @ 02fe7715a5bf8bfd914681c53429600f94e0f536

Bungee Basic is third-party MPL-2.0 source (file-level copyleft), statically
linked into soundapp_r.exe. It was compiled unmodified from a pinned checkout
of the upstream commit above; no Bungee file is vendored in this repository and
no Bungee source file was modified. The corresponding Bungee source code is
available from the upstream URL at the exact commit above.

Our only authored Bungee-facing file is:
  crates/soundapp/src/bungee_shim.cpp
It is a small extern "C" adapter over Bungee::Stream<Bungee::Basic> for the
SoundApp stretcher thread (create/destroy/process/outputPosition/version).
The build wiring lives in crates/soundapp/build.rs (build_bungee).

If any Bungee file is ever modified in a future build, MPL-2.0 requires
publishing that modified file.
"@
[System.IO.File]::WriteAllText((Join-Path $lic 'Bungee-SOURCE-NOTICE.txt'), $bungeeSourceNotice, (New-Object System.Text.UTF8Encoding $false))

$notice = @"
soundapp_r distribution - third-party notices
=============================================

 FFmpeg (avformat/avcodec/avutil/swresample/avfilter/avdevice/swscale DLLs)
   GNU LGPL v3, dynamically linked. Unmodified win64-lgpl-shared binaries
   from FFmpeg-Builds (formerly BtbN), package n8.1.4-43-gfc652537fd.
   Upstream source: https://github.com/FFmpeg/FFmpeg
   Source commit: fc652537fd46691a7f29c9dcd2de4aaca45cec6f
   Build release: autobuild-2026-12-19-13-21
   See FFmpeg-LGPL-3.0.txt and FFmpeg-SOURCE-NOTICE.txt in this folder for
   the license, original archive checksum, and source/build locations.
 FluidSynth (libfluidsynth-3.dll, sndfile.dll)
   LGPL-2.1-or-later. Vendored: crates/soundapp/vendor/fluidsynth
 GeneralUser GS SoundFont (soundfonts/default.sf2)
   S. Christian Collins; permissive redistribution license.
   Source: https://archive.org/download/free-soundfonts-sf2-2019-04/GeneralUser%20GS%20v1.471.sf2
 libopenmpt
   BSD-3-Clause, statically linked. Vendored: crates/soundapp/vendor/libopenmpt
 ffmpeg-napi-interface decoder bridge
   MIT. Vendored: crates/soundapp/vendor/ffmpeg-decoder
 Bungee Basic
   MPL-2.0 (file-level copyleft), statically linked - the default Pitch/Time
   engine. Upstream: https://github.com/bungee-audio-stretch/bungee
   Tag $bungeePinTag, commit $bungeePinCommit. Compiled unmodified from the
   pinned .deps/bungee checkout; our only authored Bungee-facing file is
   crates/soundapp/src/bungee_shim.cpp. See Bungee-MPL-2.0.txt and
   Bungee-SOURCE-NOTICE.txt in this folder.
 nui (this repository's UI library) and soundapp_r: project licensing is
   undecided yet - see docs/handover_2026-10-24.md section 9 item 7 and
   docs/research/time-stretching/19-bungee-default-r3-removal.md.
"@
[System.IO.File]::WriteAllText((Join-Path $lic 'NOTICES.txt'), $notice, (New-Object System.Text.UTF8Encoding $false))

# --- 6. README ----------------------------------------------------------------
$readme = @"
soundapp_r - native audio player
================================

Run: soundapp_r.exe   (double-click; no console window opens)

- Drop or open an audio file/folder: mp3/m4a/flac/wav/ogg/opus via FFmpeg,
  .mod/.s3m/.xm/.it via the built-in tracker engine, .mid/.midi via FluidSynth.
- C toggles the compact player. M monitoring, X mixer, P parameters,
  S settings, H help. +/-/0 or Ctrl+Wheel scales the UI.
- MIDI playback needs the bundled soundfonts\default.sf2 (replace with any
  General MIDI .sf2/.sf3 placed in that folder).
- Diagnostics: perf_log.txt (startup, file-open and frame-pacing timings)
  is written next to the exe when the folder is writable.
"@
[System.IO.File]::WriteAllText((Join-Path $dist 'README.txt'), $readme, (New-Object System.Text.UTF8Encoding $false))

# --- 7. Smoke test: the dist must run standalone ------------------------------
if (-not $NoSmokeTest) {
    $out = Join-Path $env:TEMP 'dist-smoke-out.txt'
    $err = Join-Path $env:TEMP 'dist-smoke-err.txt'
    # --screenshot keeps the run fully cloaked: no window, no focus steal,
    # safe on a machine the owner is actively using (and on headless runners).
    $smokeShot = Join-Path $env:TEMP 'dist-smoke.png'
    $p = Start-Process -FilePath (Join-Path $dist 'soundapp_r.exe') `
        -ArgumentList '--seconds', '3', '--silence', '--screenshot', $smokeShot `
        -WorkingDirectory $dist `
        -RedirectStandardOutput $out -RedirectStandardError $err -PassThru -Wait
    $stdout = Get-Content $out -Raw
    $stderr = Get-Content $err -Raw -ErrorAction SilentlyContinue
    # A headless runner has no audio device: the app then reports
    # `audio init failed: no output device` and never prints `output config`.
    # The smoke test is about the dist running standalone (window created,
    # frame presented, clean exit) — not about the machine having a sound card.
    $noDevice = "$stdout$stderr" -match 'no output device'
    $audioOk = ($stdout -match 'output config') -or $noDevice
    if ($p.ExitCode -ne 0 -or -not $audioOk -or $stdout -notmatch 'first frame') {
        Write-Output $stdout
        Get-Content $err
        throw "dist smoke test failed (exit $($p.ExitCode))"
    }
    Write-Output ($stdout.Trim() -split "`r?`n" | Where-Object { $_ -match 'output config|first frame' })
    if ($noDevice) {
        Write-Output 'smoke test: dist runs standalone (no audio device on this machine)'
    } else {
        Write-Output 'smoke test: dist runs standalone (silent output, no audio)'
    }
}

# --- 8. Archive ---------------------------------------------------------------
# The smoke test (or a manual run) leaves runtime state in the staging folder —
# the archive ships the app, not a used profile. Everything the app writes next
# to `user.json` is runtime state: config, the perf log and the event log.
Remove-Item (Join-Path $dist 'perf_log.txt'), (Join-Path $dist 'user.json'), `
    (Join-Path $dist 'event_log.txt') -Force -ErrorAction SilentlyContinue
if (-not $NoZip) {
    $zip = Join-Path $root 'dist\soundapp_r.zip'
    if (Test-Path $zip) { Remove-Item $zip -Force }
    Compress-Archive -Path (Join-Path $dist '*') -DestinationPath $zip
}

# --- 9. Report ----------------------------------------------------------------
$files = Get-ChildItem $dist -Recurse -File
$mb = [math]::Round(($files | Measure-Object Length -Sum).Sum / 1MB, 1)
Write-Output "=================================================="
Write-Output ("dist ready: {0}  ({1} files, {2} MB)" -f $dist, $files.Count, $mb)
Get-ChildItem $dist -Recurse -File | ForEach-Object {
    Write-Output ("  {0,10:N1} KB  {1}" -f ($_.Length / 1KB), $_.FullName.Substring($dist.Length + 1))
}
if (-not $NoZip) {
    $zip = Get-Item (Join-Path $root 'dist\soundapp_r.zip')
    Write-Output ("archive:    {0} ({1} MB)" -f $zip.FullName, [math]::Round($zip.Length / 1MB, 1))
}
