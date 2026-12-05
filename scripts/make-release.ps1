param(
    [string]$Version = '',
    [switch]$SkipBuild,
    [switch]$NoPortable,
    [switch]$NoInstaller,
    [switch]$Publish
)

$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
. (Join-Path $root 'scripts\local-env.ps1')
Set-Location $root

if (-not $Version) {
    $match = Select-String -Path (Join-Path $root 'crates\soundapp\Cargo.toml') -Pattern '^version\s*=\s*"([^"]+)"' | Select-Object -First 1
    if (-not $match) { throw 'could not read soundapp version from Cargo.toml' }
    $Version = $match.Matches[0].Groups[1].Value
}

# --- 1. Build + runtime distribution -----------------------------------------
if (-not $SkipBuild) {
    cargo build --release -p soundapp
    if ($LASTEXITCODE -ne 0) { throw 'cargo build --release failed' }
}
$distArgs = @{ NoZip = $true }
if ($env:SOUNDAPP_SOUNDFONT) { $distArgs.SoundFont = $env:SOUNDAPP_SOUNDFONT }
& (Join-Path $root 'scripts\make-dist.ps1') @distArgs

# --- 2. Setup file (nui-shell) ------------------------------------------------
$setup = $null
$manifest = $null
if (-not $NoInstaller) {
    $nuiRepo = [System.IO.Path]::GetFullPath((Join-Path $root '..\nUI_rust'))
    if (-not (Test-Path (Join-Path $nuiRepo 'crates\nui-shell\Cargo.toml'))) {
        throw "nUI_rust must be checked out next to soundApp_R. Expected: $nuiRepo"
    }

    cargo build --release -p soundapp-setup
    if ($LASTEXITCODE -ne 0) { throw 'building the setup program failed' }

    cargo build --release -p nui-shell --bin nui-pack --manifest-path (Join-Path $nuiRepo 'Cargo.toml')
    if ($LASTEXITCODE -ne 0) { throw 'building nui-pack failed' }
    $pack = Join-Path $nuiRepo 'target\release\nui-pack.exe'
    if (-not (Test-Path $pack)) { throw "nui-pack missing: $pack" }

    & $pack --id SoundAppR `
        --manifest (Join-Path $root 'crates\soundapp\Cargo.toml') `
        --app-dir (Join-Path $root 'dist\soundapp_r') `
        --setup (Join-Path $root 'target\release\soundapp_r_setup.exe') `
        --out (Join-Path $root 'dist') `
        --algorithm lzms
    if ($LASTEXITCODE -ne 0) { throw 'nui-pack failed' }

    $setup = Join-Path $root "dist\SoundAppR-$Version-setup.exe"
    $manifest = Join-Path $root 'dist\latest.json'
    if (-not (Test-Path $setup)) { throw "setup output missing: $setup" }
    if (-not (Test-Path $manifest)) { throw "manifest output missing: $manifest" }
}
# --- 3. Portable archive ------------------------------------------------------
$portable = $null
if (-not $NoPortable) {
    Add-Type -AssemblyName System.IO.Compression.FileSystem
    $portable = Join-Path $root "dist\SoundAppR-$Version-portable.zip"
    if (Test-Path $portable) { Remove-Item $portable -Force }
    [System.IO.Compression.ZipFile]::CreateFromDirectory(
        (Join-Path $root 'dist\soundapp_r'),
        $portable,
        [System.IO.Compression.CompressionLevel]::Optimal,
        $false
    )
}

# --- 4. Checksums -------------------------------------------------------------
$files = @($setup, $manifest, $portable) | Where-Object { $_ -and (Test-Path $_) }
$sums = Join-Path $root 'dist\SHA256SUMS.txt'
$lines = foreach ($file in $files) {
    $hash = (Get-FileHash $file -Algorithm SHA256).Hash.ToLower()
    "$hash  $(Split-Path -Leaf $file)"
}
[System.IO.File]::WriteAllLines($sums, $lines, (New-Object System.Text.UTF8Encoding $false))
$files = @($files) + $sums

Write-Output "release $Version ready:"
foreach ($file in $files) {
    Write-Output ("  {0,10:N1} MB  {1}" -f ((Get-Item $file).Length / 1MB), $file)
}

if ($Publish) {
    $tag = if ($Version.StartsWith('v')) { $Version } else { "v$Version" }
    $assets = $files | ForEach-Object { $_ }
    # `gh release view` reports a missing release on STDERR, and PowerShell 5.1
    # turns a native command's stderr into an ErrorRecord — fatal under the
    # script's EAP=Stop, which killed the publish step on the first release of
    # every new version. Probe with cmdlet-style error handling instead.
    $ErrorActionPreference = 'Continue'
    & gh release view $tag *> $null
    $exists = ($LASTEXITCODE -eq 0)
    $ErrorActionPreference = 'Stop'
    if ($exists) {
        & gh release upload $tag @assets --clobber
    } else {
        & gh release create $tag @assets --title "SoundApp R $Version" --generate-notes
    }
    if ($LASTEXITCODE -ne 0) { throw "gh release publish failed (exit $LASTEXITCODE)" }
    Write-Output "published release $tag"
}
