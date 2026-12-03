# Build every local nUI_rust workspace member, then soundApp_R.
#   .\scripts\build-local.ps1                    # release binaries
#   .\scripts\build-local.ps1 -Package           # + installer and portable ZIP
#   .\scripts\build-local.ps1 -Package -Publish  # + publish those assets
param(
    [switch]$Package,
    [switch]$Publish
)

$ErrorActionPreference = 'Stop'
. (Join-Path $PSScriptRoot 'local-env.ps1')

Push-Location $nuiRepo
try {
    Write-Output "==> Building nUI_rust workspace (release) in $nuiRepo"
    cargo build --workspace --release
    if ($LASTEXITCODE -ne 0) { throw "nUI_rust release build failed: $LASTEXITCODE" }
} finally {
    Pop-Location
}

Push-Location $soundAppRepo
try {
    Write-Output "==> Building soundApp_R (release) in $soundAppRepo"
    cargo build --workspace --release
    if ($LASTEXITCODE -ne 0) { throw "soundApp_R release build failed: $LASTEXITCODE" }

    if ($Package -or $Publish) {
        $releaseArgs = @{ SkipBuild = $true }
        if ($Publish) { $releaseArgs.Publish = $true }
        & (Join-Path $soundAppRepo 'scripts\make-release.ps1') @releaseArgs
    }
} finally {
    Pop-Location
}

Write-Output "==> Local build ready"
Write-Output "    nui-demo:  $(Join-Path $nuiRepo 'target\release\nui_demo.exe')"
Write-Output "    soundapp:  $(Join-Path $soundAppRepo 'target\release\soundapp_r.exe')"
if ($Package -or $Publish) {
    Write-Output "    packages:  $(Join-Path $soundAppRepo 'dist')"
}
