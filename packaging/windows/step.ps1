#Requires -Version 7.2
<#
.SYNOPSIS
Build the x64 STEP adapter with Visual Studio, CMake and vcpkg.
.EXAMPLE
pwsh -NoProfile -File packaging/windows/step.ps1 -Stage stage -DebugDir target/debug
.NOTES
Use a dedicated installer stage. Set VCPKG_DEFAULT_BINARY_CACHE to an absolute
directory for reuse across runs. The SDK and build trees are temporary.
#>
[CmdletBinding()]
param(
    [Parameter(Mandatory)][string] $Stage,
    [string] $DebugDir,
    [string] $VcpkgRoot
)

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'
if (-not $IsWindows -or [Runtime.InteropServices.RuntimeInformation]::ProcessArchitecture -ne 'X64') {
    throw 'Build the STEP adapter on Windows with x64 PowerShell.'
}

function Invoke-StepTool([string] $Tool, [string[]] $Arguments) {
    & $Tool @Arguments
    if ($LASTEXITCODE -ne 0) { throw "$Tool failed with exit code $LASTEXITCODE" }
}

function Test-StepRuntime([string] $Package, [string] $Fixture) {
    # Match the app's binary pipe protocol and restricted DLL search environment.
    $Info = [Diagnostics.ProcessStartInfo]::new((Join-Path $Package 'layerwork-step.exe'))
    $Info.UseShellExecute = $false
    $Info.WorkingDirectory = $Package
    $Info.Environment.Clear()
    $Info.Environment['SystemRoot'] = $env:SystemRoot
    $Info.RedirectStandardInput = $true
    $Info.RedirectStandardOutput = $true
    $Info.RedirectStandardError = $true
    $Process = [Diagnostics.Process]::Start($Info)
    $Buffer = [IO.MemoryStream]::new()
    try {
        $OutputTask = $Process.StandardOutput.BaseStream.CopyToAsync($Buffer)
        $ErrorTask = $Process.StandardError.ReadToEndAsync()
        $InputBytes = [IO.File]::ReadAllBytes($Fixture)
        $WriteTask = $Process.StandardInput.BaseStream.WriteAsync($InputBytes, 0, $InputBytes.Length)
        if (-not $WriteTask.Wait(15000)) { throw 'The STEP adapter did not read the fixture.' }
        $Process.StandardInput.Close()
        if (-not $Process.WaitForExit(45000)) { throw 'The STEP adapter timed out.' }
        if ($Process.ExitCode -ne 0) { throw "STEP adapter failed ($($Process.ExitCode)). $($ErrorTask.Result)" }
        $OutputTask.Wait()
        $Bytes = $Buffer.ToArray()
        # blocks.step contains two solids, each with 12 triangles of 9 doubles.
        $Stride = 4 + 12 * 9 * 8
        if ($Bytes.Length -ne 8 + 2 * $Stride -or [Text.Encoding]::ASCII.GetString($Bytes, 0, 4) -ne 'LWS1' -or
            [BitConverter]::ToUInt32($Bytes, 4) -ne 12 -or [BitConverter]::ToUInt32($Bytes, 4 + $Stride) -ne 12 -or
            [BitConverter]::ToUInt32($Bytes, $Bytes.Length - 4) -ne 0) {
            throw 'The packaged STEP reader did not return both expected solids.'
        }
    } finally {
        if (-not $Process.HasExited) { $Process.Kill($true) }
        $Process.Dispose()
        $Buffer.Dispose()
    }
}

function Write-StepNotices([string] $Package, [string] $Prefix) {
    $Licenses = Join-Path $Package 'licenses/step'
    $null = [IO.Directory]::CreateDirectory($Licenses)
    Copy-Item -LiteralPath (Join-Path $Prefix 'share/opencascade/copyright') -Destination (Join-Path $Licenses 'OCCT.txt')
    $Header = Get-Content -Raw -LiteralPath (Join-Path $Prefix 'include/opencascade/Standard_Version.hxx')
    if ($Header -notmatch '(?m)^#define\s+OCC_VERSION_COMPLETE\s+"(\d+\.\d+\.\d+)"') {
        throw 'Could not identify the OCCT release for the distribution notices.'
    }
    $Version = $Matches[1]
    $SourceTag = 'V' + $Version.Replace('.', '_')
    $Notices = @(
        "Layerwork uses Open CASCADE Technology $Version for STEP import."
        'The STEP helper dynamically links OCCT under the GNU LGPL 2.1 with the Open CASCADE exception.'
        'The license and exception are included in OCCT.txt.'
        "Source available at https://github.com/Open-Cascade-SAS/OCCT/tree/$SourceTag"
        'Built with https://github.com/microsoft/vcpkg/tree/master/ports/opencascade'
        ''
        'Microsoft Visual C++ Redistributable (v14)'
        'https://learn.microsoft.com/visualstudio/releases/2026/redistribution'
        'https://learn.microsoft.com/visualstudio/releases/2022/redistribution'
    )
    foreach ($File in Get-ChildItem -LiteralPath $Package -File -Filter '*.dll' | Sort-Object Name) {
        if ($File.Name -match '^TK\w+\.dll$') {
            $Original = Get-FileHash -LiteralPath (Join-Path $Prefix "bin/$($File.Name)")
            if ((Get-FileHash -LiteralPath $File.FullName).Hash -ne $Original.Hash) {
                throw "Unexpected source for $($File.Name)"
            }
        } elseif ($File.Name -match '^(concrt|msvcp|vcruntime)140(_\w+)?\.dll$' -and
                  $File.VersionInfo.CompanyName -eq 'Microsoft Corporation') {
            $Notices += "$($File.Name) $($File.VersionInfo.FileVersion)  $($File.VersionInfo.LegalCopyright)"
        } else {
            throw "Review the runtime and license of unexpected dependency $($File.Name)"
        }
    }
    Set-Content -LiteralPath (Join-Path $Licenses 'NOTICE.txt') -Value $Notices -Encoding utf8
}

$Stage = [IO.Path]::GetFullPath($Stage, $PWD.ProviderPath)
if ($DebugDir) { $DebugDir = [IO.Path]::GetFullPath($DebugDir, $PWD.ProviderPath) }
if (-not $VcpkgRoot) { $VcpkgRoot = $env:VCPKG_INSTALLATION_ROOT }
if (-not $VcpkgRoot) { $VcpkgRoot = $env:VCPKG_ROOT }
# Hosted runners include multiple CMake installations. Follow PATH order and
# pass one executable to PowerShell's call operator, even with spaces in PATH.
if (-not $VcpkgRoot) { $VcpkgRoot = Split-Path (Get-Command vcpkg.exe -CommandType Application -TotalCount 1).Source }
$Vcpkg = (Resolve-Path -LiteralPath (Join-Path $VcpkgRoot 'vcpkg.exe')).Path
$CMake = (Get-Command cmake.exe -CommandType Application -TotalCount 1).Source
Invoke-StepTool $CMake @('--version')
$Import = (Resolve-Path -LiteralPath "$PSScriptRoot/../../crates/import").Path
if ($env:VCPKG_DEFAULT_BINARY_CACHE) {
    $null = [IO.Directory]::CreateDirectory($env:VCPKG_DEFAULT_BINARY_CACHE)
}
$TempRoot = if ($env:RUNNER_TEMP) { $env:RUNNER_TEMP } else { [IO.Path]::GetTempPath() }
$Scratch = Join-Path $TempRoot ([IO.Path]::GetRandomFileName())
$Triplet = 'x64-windows-lw'
$Prefix = Join-Path $Scratch "installed/$Triplet"
$Build = Join-Path $Scratch 'build'
$Package = Join-Path $Scratch 'payload'
$null = New-Item -ItemType Directory -Path $Scratch
try {
    # Limit the SDK to the STEP toolkit and its own closure. Release-only PCH
    # builds keep both the first compilation and the cached package smaller.
    $Triplets = Join-Path $Scratch 'triplets'
    $null = [IO.Directory]::CreateDirectory($Triplets)
    @'
set(VCPKG_TARGET_ARCHITECTURE x64)
set(VCPKG_CRT_LINKAGE dynamic)
set(VCPKG_LIBRARY_LINKAGE dynamic)
set(VCPKG_BUILD_TYPE release)
if(PORT STREQUAL "opencascade")
    set(VCPKG_CMAKE_CONFIGURE_OPTIONS
        -DBUILD_ADDITIONAL_TOOLKITS=TKDESTEP
        -DBUILD_MODULE_FoundationClasses=OFF
        -DBUILD_MODULE_ModelingData=OFF
        -DBUILD_MODULE_ModelingAlgorithms=OFF
        -DBUILD_MODULE_Visualization=OFF
        -DBUILD_MODULE_ApplicationFramework=OFF
        -DBUILD_MODULE_DataExchange=OFF
        -DUSE_OPENGL=OFF
        -DCMAKE_EXPORT_NO_PACKAGE_REGISTRY=ON
        -DBUILD_USE_PCH=ON)
endif()
'@ | Set-Content -LiteralPath (Join-Path $Triplets "$Triplet.cmake") -Encoding ascii
    Invoke-StepTool $Vcpkg @(
        'install', '--classic', "opencascade[core]:$Triplet", "--overlay-triplets=$Triplets",
        "--x-install-root=$Scratch/installed", "--x-buildtrees-root=$Scratch/trees",
        "--x-packages-root=$Scratch/packages", '--disable-metrics'
    )
    if ($env:GITHUB_OUTPUT) { 'sdk_ready=true' >> $env:GITHUB_OUTPUT }
    # Let CMake discover the installed Visual Studio generation. The hosted
    # image and local workstations can have different versions of MSVC.
    Invoke-StepTool $CMake @(
        '-S', "$Import/step", '-B', $Build, '-A', 'x64',
        "-DOCCT_INCLUDE_DIR:PATH=$Prefix/include/opencascade"
    )
    Invoke-StepTool $CMake @('--build', $Build, '--config', 'Release', '--parallel')
    Invoke-StepTool $CMake @('--install', $Build, '--config', 'Release', '--prefix', $Package)
    foreach ($Name in @('TKDESTEP.dll', 'TKernel.dll', 'msvcp140.dll', 'vcruntime140.dll', 'vcruntime140_1.dll')) {
        if (-not (Test-Path -LiteralPath (Join-Path $Package $Name) -PathType Leaf)) { throw "Missing $Name" }
    }
    Write-StepNotices $Package $Prefix
    Test-StepRuntime $Package "$Import/tests/fixtures/blocks.step"

    $null = [IO.Directory]::CreateDirectory($Stage)
    $Binaries = Get-ChildItem -LiteralPath $Package -File
    $Binaries | Copy-Item -Destination $Stage -Force
    Copy-Item -LiteralPath (Join-Path $Package 'licenses') -Destination $Stage -Recurse -Force
    if ($DebugDir) {
        $null = [IO.Directory]::CreateDirectory($DebugDir)
        $Binaries | Copy-Item -Destination $DebugDir -Force
    }
    Write-Host "Verified and staged the x64 STEP reader, runtime DLLs and notices in $Stage."
} finally {
    Remove-Item -LiteralPath $Scratch -Recurse -Force
}
