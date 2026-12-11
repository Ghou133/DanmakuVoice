#requires -Version 7
param([Parameter(Mandatory)][string]$OutputDirectory)
$ErrorActionPreference='Stop'
$installation = & "${env:ProgramFiles(x86)}\Microsoft Visual Studio\Installer\vswhere.exe" -latest -products '*' -requires Microsoft.VisualStudio.Component.VC.Tools.x86.x64 -property installationPath
if(!$installation){throw 'MSVC x64 Build Tools required'}
Import-Module "$installation\Common7\Tools\Microsoft.VisualStudio.DevShell.dll"
Enter-VsDevShell -VsInstallPath $installation -SkipAutomaticLocation -DevCmdArguments '-arch=x64 -host_arch=x64 -no_logo'
$root=(New-Item -ItemType Directory -Path $OutputDirectory).FullName
Push-Location $root
try {
    cl.exe /nologo /O2 /MT /EHsc /std:c++20 /utf-8 /permissive- "$PSScriptRoot\capture-overlay.cpp" windowsapp.lib d3d11.lib user32.lib /Fe:capture-overlay.exe
    if ($LASTEXITCODE) {throw "Compiler returned $LASTEXITCODE"}
} finally {Pop-Location}
