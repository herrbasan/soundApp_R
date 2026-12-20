param(
    [string]$Root = (Split-Path -Parent $PSScriptRoot)
)

$ErrorActionPreference = 'Stop'
$releaseTag = 'deps-v2'
$assetName = 'soundapp-r-deps-v2.zip'
$expectedSha256 = '3f5d48949b2812d4d35257ee80f429f0fa3e6a28100838fc0e30ca6ce2c2c12c'
$expectedFfmpegVersion = 'n8.1.4-43-gfc652537fd'
$deps = Join-Path $Root '.deps'
$archive = Join-Path $deps $assetName
New-Item -ItemType Directory -Path $deps -Force | Out-Null

if (-not (Test-Path $archive)) {
    $url = "https://github.com/herrbasan/soundApp_R/releases/download/$releaseTag/$assetName"
    Write-Output "downloading $url"
    Invoke-WebRequest -Uri $url -OutFile $archive -UseBasicParsing
}
$actual = (Get-FileHash $archive -Algorithm SHA256).Hash.ToLower()
if ($actual -ne $expectedSha256) {
    throw "release dependency checksum mismatch: $actual"
}

$stage = Join-Path $deps 'release'
if (Test-Path $stage) { Remove-Item $stage -Recurse -Force }
Expand-Archive -LiteralPath $archive -DestinationPath $stage

$ffmpeg = Join-Path $stage 'ffmpeg'
$ffmpegExe = Join-Path $ffmpeg 'bin\ffmpeg.exe'
$ffmpegLicense = Join-Path $ffmpeg 'LICENSE.txt'
$ffmpegSourceNotice = Join-Path $ffmpeg 'SOURCE-NOTICE.txt'
$soundfont = Join-Path $stage 'soundfonts\default.sf2'
$requiredPaths = @(
    (Join-Path $ffmpeg 'include'),
    (Join-Path $ffmpeg 'lib'),
    (Join-Path $ffmpeg 'bin'),
    $ffmpegExe,
    $ffmpegLicense,
    $ffmpegSourceNotice,
    $soundfont
)
foreach ($name in @(
    'avformat-62.dll', 'avcodec-62.dll', 'avutil-60.dll', 'swresample-6.dll',
    'avfilter-11.dll', 'avdevice-62.dll', 'swscale-9.dll'
)) {
    $requiredPaths += Join-Path $ffmpeg "bin\$name"
}
foreach ($path in $requiredPaths) {
    if (-not (Test-Path $path)) { throw "release dependency missing after extract: $path" }
}

$licenseText = [System.IO.File]::ReadAllText($ffmpegLicense)
if ($licenseText -notmatch 'GNU LESSER GENERAL PUBLIC LICENSE' -or
    $licenseText -notmatch 'Version 3, 29 June 2007') {
    throw "pinned FFmpeg license is not LGPL v3: $ffmpegLicense"
}
$versionOutput = (& $ffmpegExe -hide_banner -version 2>&1 | Out-String)
$ffmpegExit = $LASTEXITCODE
if ($ffmpegExit -ne 0 -or $versionOutput -notmatch [regex]::Escape($expectedFfmpegVersion)) {
    throw "pinned FFmpeg executable version check failed (exit $ffmpegExit): $versionOutput"
}
if ($versionOutput -notmatch '--enable-version3' -or $versionOutput -match '--enable-gpl') {
    throw "pinned FFmpeg build configuration is not the verified LGPL build: $versionOutput"
}

$values = [ordered]@{
    SOUNDAPP_FFMPEG_INCLUDE = (Join-Path $ffmpeg 'include')
    SOUNDAPP_FFMPEG_LIB = (Join-Path $ffmpeg 'lib')
    SOUNDAPP_FFMPEG_BIN = (Join-Path $ffmpeg 'bin')
    SOUNDAPP_SOUNDFONT = $soundfont
}
foreach ($item in $values.GetEnumerator()) {
    [Environment]::SetEnvironmentVariable($item.Key, $item.Value, 'Process')
    if ($env:GITHUB_ENV) {
        [System.IO.File]::AppendAllText(
            $env:GITHUB_ENV,
            "$($item.Key)=$($item.Value)`n",
            (New-Object System.Text.UTF8Encoding $false)
        )
    }
}
Write-Output "release dependencies ready in $stage"
