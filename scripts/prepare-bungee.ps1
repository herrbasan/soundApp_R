# Prepare the pinned Bungee Basic checkout that crates/soundapp/build.rs compiles
# into soundapp_r. The source lives in the ignored .deps tree; it is never
# vendored or committed. Network access happens only when this script is run
# explicitly - no build or CI workflow invokes it automatically.
param(
    [string]$Repo = (Split-Path -Parent $PSScriptRoot),
    [string]$Url = 'https://github.com/bungee-audio-stretch/bungee.git',
    [string]$Tag = 'v2.4.43',
    [string]$Commit = 'f52feafedd8e7423982daba1a9a48f7ddfd76f85'
)

$ErrorActionPreference = 'Stop'
$bungee = Join-Path $Repo '.deps\bungee'

if (-not (Test-Path (Join-Path $bungee '.git'))) {
    New-Item -ItemType Directory -Path (Split-Path -Parent $bungee) -Force | Out-Null
    & git clone --no-checkout $Url $bungee
    if ($LASTEXITCODE -ne 0) { throw "git clone failed for $Url" }
}
else {
    $localState = & git -C $bungee status --porcelain
    if ($LASTEXITCODE -ne 0) { throw "Cannot inspect Bungee working-tree state in $bungee" }
    if ($localState) {
        throw "Bungee checkout has local changes; refusing to overwrite them.`n$localState"
    }
    $submoduleLocalState = & git -C $bungee submodule foreach --recursive 'git status --porcelain'
    if ($LASTEXITCODE -ne 0) { throw "Cannot inspect Bungee submodule working-tree state in $bungee" }
    if ($submoduleLocalState) {
        throw "Bungee submodules have local changes; refusing to overwrite them.`n$submoduleLocalState"
    }
}
& git -C $bungee fetch --tags origin
if ($LASTEXITCODE -ne 0) { throw "git fetch failed in $bungee" }
& git -C $bungee checkout --detach $Commit
if ($LASTEXITCODE -ne 0) { throw "git checkout $Commit failed in $bungee (expected tag $Tag)" }
& git -C $bungee submodule update --init --recursive
if ($LASTEXITCODE -ne 0) { throw "git submodule update failed in $bungee" }

$head = (& git -C $bungee rev-parse HEAD).Trim()
if ($head -ne $Commit) {
    throw "Bungee HEAD $head does not match pinned commit $Commit"
}
$sub = (& git -C $bungee submodule status) -join "`n"
if ($sub -match '(^|\n)[+\-U]') {
    throw "Bungee submodules are not cleanly initialized at the pinned gitlinks:`n$sub"
}
Write-Output "Bungee $Tag ($Commit) ready in $bungee"
