#Requires -Version 7.2
# Run only on a disposable, 64-bit Windows CI account with Git on PATH.
[CmdletBinding()]
param(
    [Parameter(Mandatory)][string] $Installer,
    [Parameter(Mandatory)][string] $Version,
    [string] $PreviousInstaller,
    [switch] $RequireStep
)

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'
if (-not $IsWindows -or -not [Environment]::Is64BitProcess -or $env:CI -ne 'true') {
    throw 'This installer test requires a disposable 64-bit Windows CI profile.'
}
$null = Get-Command git.exe -CommandType Application
$Setup = (Resolve-Path -LiteralPath $Installer).Path
$First = if ($PreviousInstaller) { (Resolve-Path -LiteralPath $PreviousInstaller).Path } else { $Setup }
$InstallRoot = Join-Path ([Environment]::GetFolderPath('LocalApplicationData')) 'Programs\Layerwork'
$Shortcut = Join-Path ([Environment]::GetFolderPath('Programs')) 'Layerwork.lnk'
$Registration = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\Layerwork'
$App = Join-Path $InstallRoot 'layerwork.exe'
$Remove = Join-Path $InstallRoot 'Uninstall.exe'
foreach ($Path in @($InstallRoot, $Shortcut, $Registration)) {
    if (Test-Path -LiteralPath $Path) { throw "Refusing to change an existing installation at $Path" }
}

$RunId = [guid]::NewGuid().ToString('N')
$Scratch = Join-Path ([IO.Path]::GetTempPath()) "Layerwork CI $RunId"
$ProfileRoot = Join-Path $Scratch 'Test profile'
$Project = Join-Path $Scratch 'My pin set'
$Exports = Join-Path $Scratch 'Exported plates'
$Marker = Join-Path $InstallRoot "$RunId.keep"

function Invoke-Setup([string] $File) {
    $Process = Start-Process -FilePath $File -ArgumentList '/S' -Wait -PassThru
    if ($Process.ExitCode -ne 0) { throw "Setup exited with $($Process.ExitCode)" }
}

function Invoke-Layerwork([string[]] $Arguments) {
    # Restrict profile changes to the child CLI process. NSIS always uses
    # the real, disposable CI user's shell folders for its registration.
    $Info = [Diagnostics.ProcessStartInfo]::new($App)
    $Info.UseShellExecute = $false
    $Info.RedirectStandardOutput = $true
    $Info.RedirectStandardError = $true
    $Info.WorkingDirectory = $Scratch
    foreach ($Arg in $Arguments) { $Info.ArgumentList.Add($Arg) }
    foreach ($Key in @('HOME', 'USERPROFILE')) { $Info.Environment[$Key] = $ProfileRoot }
    foreach ($Key in @('APPDATA', 'LOCALAPPDATA', 'XDG_DATA_HOME', 'XDG_CONFIG_HOME')) {
        $Info.Environment[$Key] = Join-Path $ProfileRoot $Key
    }
    $Process = [Diagnostics.Process]::Start($Info)
    try {
        $Out = $Process.StandardOutput.ReadToEndAsync()
        $Err = $Process.StandardError.ReadToEndAsync()
        if (-not $Process.WaitForExit(90000)) {
            $Process.Kill($true)
            throw "Timed out during $($Arguments[0])"
        }
        if ($Process.ExitCode -ne 0) {
            throw "Layerwork $($Arguments[0]) failed. $($Err.Result)"
        }
        return $Out.Result.Trim()
    } finally {
        $Process.Dispose()
    }
}

function Assert-Install([string] $ExpectedVersion) {
    $Entry = Get-ItemProperty -LiteralPath $Registration
    if ($Entry.DisplayName -ne 'Layerwork' -or $Entry.InstallLocation -ne $InstallRoot -or
        $Entry.UninstallString -ne ('"' + $Remove + '"') -or
        $Entry.QuietUninstallString -ne ('"' + $Remove + '" /S')) {
        throw 'Incorrect per-user uninstall registration.'
    }
    foreach ($Path in @($App, $Remove, $Shortcut, $Entry.DisplayIcon,
                        "$InstallRoot\LICENSE.txt", "$InstallRoot\docs\dependency-licenses.csv",
                        "$InstallRoot\docs\licenses\Roboto-OFL.txt", "$InstallRoot\docs\licenses\Lucide-LICENSE.txt")) {
        if (-not (Test-Path -LiteralPath $Path -PathType Leaf)) { throw "Missing $Path" }
    }
    $Shell = New-Object -ComObject WScript.Shell
    if ($Shell.CreateShortcut($Shortcut).TargetPath -ne $App) { throw 'Start menu target mismatch.' }
    $Reported = Invoke-Layerwork @('--version')
    if ($Reported -ne $Entry.DisplayVersion -or ($ExpectedVersion -and $Reported -ne $ExpectedVersion)) {
        throw "Unexpected installed version $Reported"
    }
}

function Assert-Retained {
    if ((Get-Content -LiteralPath $Marker -Raw).Trim() -ne $RunId) { throw 'An unrelated file was changed.' }
    if (-not (Test-Path -LiteralPath "$Project\.git")) { throw 'The project was removed.' }
    if ((Get-FileHash -LiteralPath $Library).Hash -ne $LibraryHash) { throw 'The library changed.' }
}

try {
    $null = New-Item -ItemType Directory -Path $ProfileRoot -Force
    Invoke-Setup $First
    Assert-Install ''
    Set-Content -LiteralPath $Marker -Value $RunId
    # The previous installer may predate the grouped test commands.
    $FirstVersion = [version](Invoke-Layerwork @('--version'))
    if ($FirstVersion -lt [version]'0.20.1') {
        $null = Invoke-Layerwork @('demo', $Project)
        $null = Invoke-Layerwork @('five-pins', $Project)
    } else {
        $null = Invoke-Layerwork @('test', 'demo', $Project)
        $null = Invoke-Layerwork @('test', 'five-pins', $Project)
    }
    $Libraries = @(Get-ChildItem -LiteralPath $ProfileRoot -Recurse -File -Filter 'library.sqlite3')
    if ($Libraries.Count -ne 1) { throw 'Expected one library under the test profile.' }
    $Library = $Libraries[0].FullName
    $LibraryHash = (Get-FileHash -LiteralPath $Library).Hash

    # Exercise the upgrade path even when only a single release is available.
    Invoke-Setup $Setup
    Assert-Retained
    Assert-Install $Version
    $null = Invoke-Layerwork @('inspect', $Project)
    $null = Invoke-Layerwork @('export', $Project, 'HEAD', $Exports)
    $Files = @(Get-ChildItem -LiteralPath $Exports -Recurse -File -Filter '*.3mf')
    if ($Files.Count -ne 1) { throw 'Expected one exported 3MF.' }
    $Archive = [IO.Compression.ZipFile]::OpenRead($Files[0].FullName)
    try {
        if (-not ($Archive.Entries.FullName -like '*.model')) { throw 'The 3MF has no model.' }
    } finally {
        $Archive.Dispose()
    }

    $Step = Join-Path $InstallRoot 'layerwork-step.exe'
    if ($RequireStep -or (Test-Path -LiteralPath $Step)) {
        if (-not (Test-Path -LiteralPath $Step -PathType Leaf)) { throw 'The STEP helper is missing.' }
        $Fixture = (Resolve-Path -LiteralPath "$PSScriptRoot\..\..\crates\import\tests\fixtures\blocks.step").Path
        $StepProject = Join-Path $Scratch 'STEP example'
        $null = Invoke-Layerwork @('new', $StepProject)
        $null = Invoke-Layerwork @('import', $StepProject, $Fixture, '1', '--apply')
    }

    $LibraryHash = (Get-FileHash -LiteralPath $Library).Hash
    Invoke-Setup $Remove
    Assert-Retained
    if (-not (Test-Path -LiteralPath $Files[0].FullName)) { throw 'The export was removed.' }
    $Remaining = @(
        if (Test-Path -LiteralPath $Registration) { $Registration }
        if (Test-Path -LiteralPath $Shortcut) { $Shortcut }
        Get-ChildItem -LiteralPath $InstallRoot -Force | Where-Object FullName -ne $Marker |
            ForEach-Object FullName
    )
    if ($Remaining.Count) {
        throw "Uninstall left these items behind: $($Remaining -join ', ')"
    }
    Write-Host "Layerwork $Version passed install, upgrade, export, uninstall and retention checks."
} finally {
    if ((Test-Path -LiteralPath $Registration) -and (Test-Path -LiteralPath $Remove -PathType Leaf)) {
        Invoke-Setup $Remove
    }
    if (Test-Path -LiteralPath $Marker -PathType Leaf) { [IO.File]::Delete($Marker) }
    if ((Test-Path -LiteralPath $InstallRoot) -and -not (Get-ChildItem -LiteralPath $InstallRoot -Force)) {
        [IO.Directory]::Delete($InstallRoot)
    }
    # Only this run's temporary project tree contains read-only Git objects.
    if (Test-Path -LiteralPath $Scratch) { Remove-Item -LiteralPath $Scratch -Recurse -Force }
}
