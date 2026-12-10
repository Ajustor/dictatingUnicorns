# Build dictatingUnicorns-setup.msi from a release build.
#
#   cargo build --release -p app
#   pwsh scripts/build-msi.ps1 -Version 0.1.0 [-Exe target\release\dictating-unicorns.exe] [-Out dictatingUnicorns-setup.msi]
#
# Needs WiX 5 (`dotnet tool install --global wix --version 5.0.2`) and Visual
# Studio's C++ redistributables, whose runtime DLLs go next to the exe.
param(
    [Parameter(Mandatory)] [string] $Version,
    [string] $Exe = 'target\release\dictating-unicorns.exe',
    [string] $Out = 'dictatingUnicorns-setup.msi'
)
$ErrorActionPreference = 'Stop'

# MSI versions are x.y.z only.
$Version = $Version.TrimStart('v').Split('-')[0]

# The newest Microsoft.VC14x.CRT folder of any Visual Studio edition.
$vswhere = "${env:ProgramFiles(x86)}\Microsoft Visual Studio\Installer\vswhere.exe"
$roots = @()
if (Test-Path $vswhere) { $roots += & $vswhere -all -products * -property installationPath }
$crt = $roots |
    ForEach-Object { Get-ChildItem "$_\VC\Redist\MSVC\*\x64\Microsoft.VC14*.CRT" -Directory -ErrorAction SilentlyContinue } |
    Sort-Object { [version]($_.Parent.Parent.Name) } -Descending |
    Select-Object -First 1
if (-not $crt) { throw 'Redistribuables Visual C++ introuvables (VC\Redist\MSVC\*\x64\Microsoft.VC14*.CRT).' }
Write-Host "Runtime Visual C++ : $($crt.FullName)"

wix build -arch x64 -d "ProductVersion=$Version" -d "Exe=$Exe" -d "Crt=$($crt.FullName)" `
    -out $Out packaging\windows\main.wxs
if ($LASTEXITCODE -ne 0) { throw 'wix build a échoué' }
Write-Host "$Out prêt."
