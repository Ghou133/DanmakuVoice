#requires -Version 7
param([Parameter(Mandatory)][string]$OutputDirectory,[switch]$Renderer)
$ErrorActionPreference='Stop'
$installation = & "${env:ProgramFiles(x86)}\Microsoft Visual Studio\Installer\vswhere.exe" -latest -products '*' -requires Microsoft.VisualStudio.Component.VC.Tools.x86.x64 -property installationPath
if(!$installation){throw 'MSVC x64 Build Tools required'}
Import-Module "$installation\Common7\Tools\Microsoft.VisualStudio.DevShell.dll"
Enter-VsDevShell -VsInstallPath $installation -SkipAutomaticLocation -DevCmdArguments '-arch=x64 -host_arch=x64 -no_logo'
$root=(New-Item -ItemType Directory -Path $OutputDirectory).FullName
Push-Location $root
try {
    if($Renderer){
        cl.exe /nologo /O2 /MT /EHsc /std:c++20 /utf-8 /permissive- /DUNICODE /D_UNICODE "$PSScriptRoot\render-peer.cpp" d3d11.lib dxgi.lib d3dcompiler.lib shell32.lib user32.lib dwmapi.lib /Fe:render-peer.exe /link /SUBSYSTEM:WINDOWS
    }else{
        cl.exe /nologo /O2 /MT /EHsc /std:c++20 /utf-8 /permissive- "$PSScriptRoot\capture-overlay.cpp" windowsapp.lib d3d11.lib user32.lib /Fe:capture-overlay.exe
    }
    if ($LASTEXITCODE) {throw "Compiler returned $LASTEXITCODE"}
} finally {Pop-Location}
