$ErrorActionPreference = 'Stop'
$vs = & "${env:ProgramFiles(x86)}\Microsoft Visual Studio\Installer\vswhere.exe" -latest -products * -requires Microsoft.VisualStudio.Component.VC.Tools.x86.x64 -property installationPath
$crt = Get-ChildItem "$vs\VC\Redist\MSVC\*\x64\Microsoft.VC*.CRT" -Directory | Sort-Object FullName -Descending | Select-Object -First 1
if (!$crt) { throw 'MSVC redistributable not found' }
foreach ($name in 'msvcp140.dll','vcruntime140.dll','vcruntime140_1.dll') {
 Copy-Item -LiteralPath (Join-Path $crt.FullName $name) -Destination src-tauri/native
}
