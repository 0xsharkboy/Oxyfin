<#
.SYNOPSIS
Downloads the pinned libmpv development build for Windows and makes an MSVC import library for it.

.DESCRIPTION
Extracts the headers and libmpv-2.dll into the destination directory, then writes mpv.def
and mpv.lib there from the exports of the DLL. Point the linker at that directory with the
LIB environment variable, and put it on PATH to run the tests.
#>
param(
    [Parameter(Mandatory = $true)]
    [string]$Destination
)

$ErrorActionPreference = 'Stop'

# packaging/windows/licenses lists what this build links: update both together (see "License notices" in CONTRIBUTING.md).
$Name = 'mpv-dev-x86_64-20261108-git-55d3feb45c.7z'
$Sha256 = '7C147CB7CEABA717414E782EF4398DE728F679DB6E86DAAA8AEB175670CB7994'
$Url = "https://downloads.sourceforge.net/project/mpv-player-windows/libmpv/$Name"

New-Item -ItemType Directory -Force -Path $Destination | Out-Null
$Destination = (Resolve-Path $Destination).Path
$archive = Join-Path $Destination $Name

function Get-Sha256([string]$Path) {
    (Get-FileHash -Algorithm SHA256 -Path $Path).Hash
}

if (-not (Test-Path $archive) -or (Get-Sha256 $archive) -ne $Sha256) {
    & curl.exe --fail --silent --show-error --location --retry 5 --retry-all-errors --output $archive $Url
    if ($LASTEXITCODE -ne 0) { throw "cannot download $Url" }
}
$actual = Get-Sha256 $archive
if ($actual -ne $Sha256) {
    throw "SHA-256 mismatch for ${Name}: expected $Sha256, got $actual"
}

& 7z x -y "-o$Destination" $archive | Out-Null
if ($LASTEXITCODE -ne 0) { throw "cannot extract $archive" }

# The archive ships no license text, so mpv's come from the commit that the DLL reports.
$MpvCommit = '55d3feb45c3dda1afd02b3087d3463c57d6514f7'
$MpvLicenses = [ordered]@{
    'Copyright'    = 'BFE9EE4CCEABCB8ECBFADF208D04156F73D801E6A57369A5606BB8341E204A23'
    'LICENSE.GPL'  = 'EDAEF632CBB643E4E7A221717A6C441A4C1A7C918E6E4D56DEBC3D8739B233F6'
    'LICENSE.LGPL' = '72B672113D642CBB8EF5DCC76938DB801983C56E50B1400AB930F1A64D6DC8D9'
}
$licenseDir = Join-Path $Destination 'licenses\libmpv'
New-Item -ItemType Directory -Force -Path $licenseDir | Out-Null
foreach ($file in $MpvLicenses.Keys) {
    $target = Join-Path $licenseDir $file
    & curl.exe --fail --silent --show-error --location --retry 5 --retry-all-errors --output $target "https://raw.githubusercontent.com/mpv-player/mpv/$MpvCommit/$file"
    if ($LASTEXITCODE -ne 0) { throw "cannot download $file of mpv" }
    if ((Get-Sha256 $target) -ne $MpvLicenses[$file]) { throw "SHA-256 mismatch for $file of mpv" }
}

$vswhere = Join-Path ${env:ProgramFiles(x86)} 'Microsoft Visual Studio\Installer\vswhere.exe'
$vs = & $vswhere -latest -products * -requires Microsoft.VisualStudio.Component.VC.Tools.x86.x64 -property installationPath
if (-not $vs) { throw 'the MSVC build tools are not installed' }
$msvc = Get-ChildItem (Join-Path $vs 'VC\Tools\MSVC') | Sort-Object Name -Descending | Select-Object -First 1
$bin = Join-Path $msvc.FullName 'bin\Hostx64\x64'

$dll = Join-Path $Destination 'libmpv-2.dll'
$exports = & (Join-Path $bin 'dumpbin.exe') /nologo /exports $dll
if ($LASTEXITCODE -ne 0) { throw "cannot read the exports of $dll" }
$symbols = $exports | ForEach-Object {
    if ($_ -match '^\s+\d+\s+[0-9A-F]+\s+[0-9A-F]+\s+(mpv_\w+)') { $Matches[1] }
}
if (-not $symbols) { throw "no mpv symbol exported by $dll" }

$def = Join-Path $Destination 'mpv.def'
@('LIBRARY libmpv-2.dll', 'EXPORTS') + $symbols | Set-Content -Encoding ascii -Path $def
& (Join-Path $bin 'lib.exe') /nologo "/def:$def" /name:libmpv-2.dll /machine:x64 "/out:$(Join-Path $Destination 'mpv.lib')"
if ($LASTEXITCODE -ne 0) { throw 'cannot make mpv.lib' }

Write-Output "libmpv $($symbols.Count) symbols in $Destination"
