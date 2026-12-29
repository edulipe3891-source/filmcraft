<#
.SYNOPSIS
  Build PhotoMesa for Windows x64 and package it as an installer and a portable zip.
.DESCRIPTION
  Same static C runtime (+crt-static) and features as package.ps1, so a computer without the Visual
  C++ redistributable can run it. The build stops if a program still asks for a runtime DLL.
.EXAMPLE
  powershell -File packaging/windows/photomesa.ps1 -Iscc C:\tools\inno\ISCC.exe -Examples ..\PhotoMesa\Exemplos
#>
param(
  [Parameter(Mandatory)] [string] $Iscc,
  [Parameter(Mandatory)] [string] $Examples,
  [string] $OutDir,
  [switch] $SkipBuild
)
$ErrorActionPreference = 'Stop'
$Root = (Resolve-Path (Join-Path $PSScriptRoot '..\..')).Path
if (-not $OutDir) { $OutDir = Join-Path $Root 'target\photomesa' }
$Target = 'x86_64-pc-windows-msvc'
$Bin = Join-Path $Root "target\$Target\release"
if (-not $SkipBuild) {
  $env:CARGO_TARGET_X86_64_PC_WINDOWS_MSVC_RUSTFLAGS = '-C target-feature=+crt-static'
  $env:FILMCRAFT_REQUIRE_WINRES = '1'
  $env:CARGO_PROFILE_RELEASE_LTO = 'off'
  $env:CARGO_PROFILE_RELEASE_CODEGEN_UNITS = '16'
  Push-Location $Root
  try { cargo build --release --locked -p filmcraft -p filmcraft-cli --features filmcraft/neural-voices --target $Target } finally { Pop-Location }
  if ($LASTEXITCODE -ne 0) { throw 'cargo build failed' }
}

$Stage = Join-Path $Root 'target\photomesa\PhotoMesa'
if (Test-Path $Stage) { Remove-Item -Recurse -Force $Stage }
New-Item -ItemType Directory -Force "$Stage\Exemplos", "$Stage\Licencas", $OutDir | Out-Null
Copy-Item "$Bin\filmcraft.exe" "$Stage\PhotoMesa.exe"
Copy-Item "$Bin\filmcraft-cli.exe" "$Stage\photomesa-cli.exe"
New-Item -ItemType File "$Stage\portable.txt" | Out-Null
Copy-Item (Join-Path $Examples '*') "$Stage\Exemplos"
foreach ($f in 'ATTRIBUTION.md', 'LICENSE-APACHE', 'LICENSE-MIT', 'NOTICE') { Copy-Item (Join-Path $Root $f) "$Stage\Licencas" }

# The name of an imported DLL is stored as plain text in the program.
foreach ($exe in 'PhotoMesa.exe', 'photomesa-cli.exe') {
  $text = [Text.Encoding]::ASCII.GetString([IO.File]::ReadAllBytes("$Stage\$exe"))
  $found = [regex]::Match($text, '(?i)\0(vcruntime\d+(_\d+)?|msvcp\d+|api-ms-win-crt-[a-z0-9-]+)\.dll\0')
  if ($found.Success) { throw "$exe still needs $($found.Value.Trim([char]0))" }
}

$Version = [regex]::Match([IO.File]::ReadAllText("$Root\Cargo.toml"), '(?m)^version\s*=\s*"([^"]+)"').Groups[1].Value
& $Iscc /Q "/DStage=$Stage" "/DOutDir=$OutDir" "/DVersion=$Version" (Join-Path $PSScriptRoot 'photomesa.iss')
if ($LASTEXITCODE -ne 0) { throw 'the installer could not be built' }
$Zip = Join-Path $OutDir 'PhotoMesa.zip'
if (Test-Path $Zip) { Remove-Item $Zip }
Compress-Archive -Path $Stage -DestinationPath $Zip
Get-Item "$OutDir\PhotoMesa-Instalador.exe", $Zip | Format-Table Name, Length
