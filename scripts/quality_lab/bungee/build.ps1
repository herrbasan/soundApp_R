param(
    [string]$BungeeSource = "",
    [string]$BuildDir = "",
    [string]$OutDir = ""
)
$ErrorActionPreference = "Stop"

$here = Split-Path -Parent $MyInvocation.MyCommand.Path
$repo = (Resolve-Path (Join-Path $here "..\..\..")).Path
if (-not $BungeeSource) { $BungeeSource = Join-Path $repo ".deps\bungee" }
if (-not $BuildDir) { $BuildDir = Join-Path $repo "target\quality-lab\bungee-build" }
if (-not $OutDir) { $OutDir = Join-Path $repo "target\release" }

$pin = "f52feafedd8e7423982daba1a9a48f7ddfd76f85"
if (-not (Test-Path (Join-Path $BungeeSource ".git"))) {
    throw "Bungee checkout not found at $BungeeSource (clone https://github.com/bungee-audio-stretch/bungee.git and check out $pin)"
}
$head = (& git -C $BungeeSource rev-parse HEAD).Trim()
if ($LASTEXITCODE -ne 0 -or $head -ne $pin) {
    throw "Bungee checkout HEAD $head does not match pinned commit $pin"
}
$sub = (& git -C $BungeeSource submodule status) -join "`n"
if ($sub -match '(^|\n)[+\-U]') { throw "Bungee submodules are not cleanly initialized at the pinned gitlinks:`n$sub" }

New-Item -ItemType Directory -Force -Path $BuildDir | Out-Null
New-Item -ItemType Directory -Force -Path $OutDir | Out-Null

& cmake -S $here -B $BuildDir -G "Visual Studio 17 2022" -A x64 "-DBUNGEE_SOURCE_DIR=$BungeeSource"
if ($LASTEXITCODE -ne 0) { throw "cmake configure failed ($LASTEXITCODE)" }
& cmake --build $BuildDir --config Release --parallel
if ($LASTEXITCODE -ne 0) { throw "cmake build failed ($LASTEXITCODE)" }

$exe = Get-ChildItem -Path $BuildDir -Recurse -Filter "bungee-render.exe" |
    Where-Object { $_.FullName -match "Release" } |
    Select-Object -First 1
if (-not $exe) { throw "built bungee-render.exe not found under $BuildDir" }
$dst = Join-Path $OutDir "bungee-render.exe"
Copy-Item -Force $exe.FullName $dst
Write-Output "built: $dst"
Write-Output "source pin: $head"
