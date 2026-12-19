<#
.SYNOPSIS
Packs the release build of Oxyfin and libmpv into a zip that runs on a clean Windows.

.DESCRIPTION
Copies oxyfin.exe, libmpv-2.dll, README.txt, the license and the licenses folder of the third-party
notices (made by packaging/licenses/assemble.sh) into a folder, checks with
dumpbin that every DLL they import is either in the folder or part of Windows, and zips
the folder. Build the binary with the static C runtime so that it does not need the
Visual C++ redistributable.
#>
param(
    [Parameter(Mandatory = $true)]
    [string]$Binary,
    [Parameter(Mandatory = $true)]
    [string]$MpvDir,
    [Parameter(Mandatory = $true)]
    [string]$Licenses,
    [Parameter(Mandatory = $true)]
    [string]$Version,
    [Parameter(Mandatory = $true)]
    [string]$OutDir
)

$ErrorActionPreference = 'Stop'

$root = Resolve-Path (Join-Path $PSScriptRoot '../..')
$name = "oxyfin-$Version-windows-x86_64"
New-Item -ItemType Directory -Force -Path $OutDir | Out-Null
$OutDir = (Resolve-Path $OutDir).Path
$stage = Join-Path $OutDir $name
if (Test-Path $stage) { Remove-Item -Recurse -Force $stage }
New-Item -ItemType Directory -Path $stage | Out-Null

Copy-Item $Binary (Join-Path $stage 'oxyfin.exe')
Copy-Item (Join-Path $MpvDir 'libmpv-2.dll') $stage
Copy-Item (Join-Path $PSScriptRoot 'README.txt') $stage
Copy-Item (Join-Path $root 'LICENSE') (Join-Path $stage 'LICENSE.txt')
Copy-Item -Recurse $Licenses (Join-Path $stage 'licenses')
if (-not (Test-Path (Join-Path $stage 'licenses\THIRD-PARTY-NOTICES.txt'))) { throw 'the licenses folder has no THIRD-PARTY-NOTICES.txt' }

$vswhere = Join-Path ${env:ProgramFiles(x86)} 'Microsoft Visual Studio\Installer\vswhere.exe'
$vs = & $vswhere -latest -products * -requires Microsoft.VisualStudio.Component.VC.Tools.x86.x64 -property installationPath
$msvc = Get-ChildItem (Join-Path $vs 'VC\Tools\MSVC') | Sort-Object Name -Descending | Select-Object -First 1
$dumpbin = Join-Path $msvc.FullName 'bin\Hostx64\x64\dumpbin.exe'

# Present in System32 of the runner, yet not part of a clean Windows.
$redistributable = '^(vcruntime|msvcp|concrt|vccorlib|libgcc|libstdc\+\+|libwinpthread)'
$system32 = Join-Path $env:SystemRoot 'System32'
$problems = @()
foreach ($file in Get-ChildItem $stage -Include '*.exe', '*.dll' -Recurse) {
    $output = & $dumpbin /nologo /dependents $file.FullName
    if ($LASTEXITCODE -ne 0) { throw "cannot read the imports of $($file.Name)" }
    $imports = $output | ForEach-Object { if ($_ -match '^\s+(\S+\.dll)\s*$') { $Matches[1] } }
    Write-Output "$($file.Name) imports: $($imports -join ', ')"
    foreach ($import in $imports) {
        $bundled = Test-Path (Join-Path $stage $import)
        $apiSet = $import -match '^(api|ext)-ms-'
        $system = Test-Path (Join-Path $system32 $import)
        if ($import -match $redistributable -or -not ($bundled -or $apiSet -or $system)) {
            $problems += "$($file.Name) needs $import"
        }
    }
}
if ($problems) { throw "missing from the package: $($problems -join '; ')" }

$zip = Join-Path $OutDir "$name.zip"
if (Test-Path $zip) { Remove-Item -Force $zip }
Compress-Archive -Path $stage -DestinationPath $zip
Write-Output $zip
