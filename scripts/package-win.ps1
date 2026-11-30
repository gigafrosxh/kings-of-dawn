# Reproducible Windows release package (x64): Shipping build + Inno Setup installer.
# Usage (PowerShell, repository root or anywhere):
#   scripts\package-win.ps1 -UeRoot "C:\Program Files\Epic Games\UE_5.8" `
#     -CacheDir D:\kod\data-cache\cliopatria-v0.2.2 -Version 0.3.0 [-Config Shipping] [-OutDir unreal\Saved\Release]
#
# Needs: UE 5.8.4, Visual Studio 2022 (Game development with C++), Rust 1.100.0 (rustup),
# Git for Windows (bash, unzip, shasum for scripts\build-atlas.sh), Python 3 with
# `py` or `python` on PATH, Inno Setup 6 (ISCC.exe). See docs\install\windows-build.md.
#
# Data cache layout (siblings of -CacheDir, same as on macOS):
#   cliopatria-v0.2.2\cliopatria-v0.2.2.zip, natural-earth-v5.1.2\ne_50m_land.geojson,
#   gebco-2026\gebco_2026_terrain_4096x2048_i16le.raw,
#   koppen-geiger-v2\koppen_geiger_1991_2020_3600x1800_u8.raw
#   country-layer\ne_admin0_3600x1800_u8.raw, country-layer\countries.json
# Output (release assets): KingsOfDawn-v<version>-windows-x64-<config>-setup.exe and
# SHA256SUMS-windows.txt.
param(
  [Parameter(Mandatory = $true)][string]$UeRoot,
  [Parameter(Mandatory = $true)][string]$CacheDir,
  [Parameter(Mandatory = $true)][string]$Version,
  [ValidateSet("Shipping", "Development")][string]$Config = "Shipping",
  [string]$OutDir = "unreal\Saved\Release"
)
$ErrorActionPreference = "Stop"
Set-Location (Join-Path $PSScriptRoot "..")
$root = (Get-Location).Path

function Require($name, $hint) {
  if (-not (Get-Command $name -ErrorAction SilentlyContinue)) { throw "$name not found: $hint" }
}
Require cargo "install Rust via rustup"
Require git "install Git for Windows (adds bash, unzip, shasum)"
# Use Git Bash explicitly: a plain `bash` on PATH is often WSL (System32\bash.exe), which
# cannot see the Windows cargo/python. shasum lives in usr\bin\core_perl.
$gitRoot = Split-Path (Split-Path (Get-Command git).Source -Parent) -Parent
$bash = Join-Path $gitRoot "bin\bash.exe"
if (-not (Test-Path $bash)) { throw "Git Bash not found at $bash" }
$env:PATH = "$gitRoot\usr\bin\core_perl;$gitRoot\usr\bin;$env:PATH"
$python = Get-Command py -ErrorAction SilentlyContinue
if (-not $python) { $python = Get-Command python -ErrorAction SilentlyContinue }
if (-not $python) { throw "Python 3 not found (py or python)" }
$iscc = @("${env:ProgramFiles(x86)}\Inno Setup 6\ISCC.exe", "$env:ProgramFiles\Inno Setup 6\ISCC.exe", "$env:LOCALAPPDATA\Programs\Inno Setup 6\ISCC.exe") |
  Where-Object { Test-Path $_ } | Select-Object -First 1
if (-not $iscc) { throw "Inno Setup 6 (ISCC.exe) not found" }
$uat = Join-Path $UeRoot "Engine\Build\BatchFiles\RunUAT.bat"
if (-not (Test-Path $uat)) { throw "RunUAT.bat not found under $UeRoot" }

$configured = (Select-String -Path unreal\Config\DefaultEngine.ini -Pattern '^VersionInfo=(.*)$').Matches[0].Groups[1].Value
if ($configured -ne $Version) { throw "VersionInfo in DefaultEngine.ini is $configured, expected $Version" }

# Rust core (static kod_ffi.lib) and atlas (.koda, F-02 acceptance) as on macOS.
& scripts\build-ffi.ps1
$env:PYTHON = ($python.Source -replace '\\', '/')
$bashCache = ($CacheDir -replace '\\', '/')
& $bash scripts/build-atlas.sh "$bashCache"
if ($LASTEXITCODE -ne 0) { throw "build-atlas.sh failed" }

# Derived rasters from the data cache, checked against data/sources/manifest.json.
$manifest = Get-Content data\sources\manifest.json -Raw -Encoding UTF8 | ConvertFrom-Json
$parent = Split-Path $CacheDir -Parent
foreach ($pair in @(@("J", "gebco-2026"), @("K", "koppen-geiger-v2"), @("L", "country-layer"), @("M", "country-layer"))) {
  $asset = ($manifest.sources | Where-Object { $_.id -eq $pair[0] }).shipped_asset
  $src = Join-Path (Join-Path $parent $pair[1]) $asset.name
  if (-not (Test-Path $src)) { throw "missing $src (build it with the script for source $($pair[0]))" }
  $hash = (Get-FileHash $src -Algorithm SHA256).Hash.ToLowerInvariant()
  if ($hash -ne $asset.sha256) { throw "checksum mismatch for ${src}: $hash != $($asset.sha256)" }
  New-Item -ItemType Directory -Force unreal\Content\Atlas | Out-Null
  Copy-Item $src (Join-Path "unreal\Content\Atlas" $asset.name) -Force
  Write-Host "staged $($asset.name) ($hash)"
}

# Shipping build; -prereqs stages the engine prerequisites installer
# (UE 5.8: Engine\Extras\Redist\en-us\vc_redist.x64.exe, the VC++ runtime).
$staged = Join-Path $root "unreal\Saved\StagedBuilds\Windows"
if (Test-Path $staged) { Remove-Item $staged -Recurse -Force }
& $uat BuildCookRun "-project=$root\unreal\KingsOfDawn.uproject" -platform=Win64 "-clientconfig=$Config" `
  -build -cook -stage -pak -prereqs -unattended -utf8output
if ($LASTEXITCODE -ne 0) { throw "BuildCookRun failed ($LASTEXITCODE)" }
git checkout -q -- unreal/Config/DefaultEngine.ini 2>$null

$launcher = Join-Path $staged "KingsOfDawn.exe"
if (-not (Test-Path $launcher)) { throw "missing $launcher" }
$prereq = Join-Path $staged "Engine\Extras\Redist\en-us\vc_redist.x64.exe"
if (-not (Test-Path $prereq)) { throw "missing $prereq (BuildCookRun -prereqs)" }
$notices = Get-ChildItem $staged -Recurse -Filter "NOTICES.txt" | Select-Object -First 1
if (-not $notices) { throw "no NOTICES.txt in the staged build" }
$rootNotices = Join-Path $staged "NOTICES.txt"
if ($notices.FullName -ne $rootNotices) { Copy-Item $notices.FullName $rootNotices -Force }
Copy-Item docs\install\LIESMICH-Windows.txt (Join-Path $staged "LIESMICH.txt") -Force

# Installer + checksums.
New-Item -ItemType Directory -Force $OutDir | Out-Null
$out = (Resolve-Path $OutDir).Path
$lower = $Config.ToLowerInvariant()
$name = "KingsOfDawn-v$Version-windows-x64-$lower-setup"
Remove-Item (Join-Path $out "KingsOfDawn-v$Version-windows-x64-*"), (Join-Path $out "SHA256SUMS-windows.txt") -ErrorAction SilentlyContinue
& $iscc "/DAppVersion=$Version" "/DStageDir=$staged" "/DOutputDir=$out" "/DOutputName=$name" installer\windows\KingsOfDawn.iss
if ($LASTEXITCODE -ne 0) { throw "ISCC failed ($LASTEXITCODE)" }
$setup = Join-Path $out "$name.exe"
$hash = (Get-FileHash $setup -Algorithm SHA256).Hash.ToLowerInvariant()
"$hash  $name.exe" | Set-Content -Encoding ascii (Join-Path $out "SHA256SUMS-windows.txt")
Get-Content (Join-Path $out "SHA256SUMS-windows.txt")
