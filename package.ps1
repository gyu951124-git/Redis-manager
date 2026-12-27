param([switch]$SkipBuild)

$ErrorActionPreference = 'Stop'
$taskPackageRoot = $PSScriptRoot
Set-Location -LiteralPath $taskPackageRoot

$taskCargoText = Get-Content -LiteralPath 'Cargo.toml' -Raw
$taskVersionMatch = [regex]::Match($taskCargoText, '(?m)^version\s*=\s*"(\d+\.\d+\.\d+)"\s*$')
if (-not $taskVersionMatch.Success) { throw 'Cargo.toml must specify a three-part package version.' }
$taskVersion = $taskVersionMatch.Groups[1].Value

$taskNsisCandidates = @(
    (Join-Path $taskPackageRoot '.tools\nsis\nsis-3.13\Bin\makensis.exe'),
    (Join-Path $taskPackageRoot '.tools\nsis\nsis-3.13\makensis.exe'),
    'C:\Program Files (x86)\NSIS\makensis.exe',
    'C:\Program Files\NSIS\makensis.exe'
)
$taskNsisCommand = Get-Command makensis -ErrorAction SilentlyContinue
if ($taskNsisCommand) { $taskNsisCandidates = @($taskNsisCommand.Source) + $taskNsisCandidates }
$taskNsisPath = $taskNsisCandidates | Where-Object { Test-Path -LiteralPath $_ } | Select-Object -First 1
if (-not $taskNsisPath) { throw 'NSIS 3 is required to build the installer. Install NSIS or unpack its portable ZIP under .tools\nsis.' }

if (-not $SkipBuild) {
    # dev.ps1 exits its PowerShell process; invoke it in a separate process.
    $taskPowerShellExecutable = (Get-Process -Id $PID).Path
    & $taskPowerShellExecutable -NoProfile -File (Join-Path $taskPackageRoot 'dev.ps1') build -Release
    if ($LASTEXITCODE -ne 0) { throw 'Release build failed.' }
}

$taskExe = Join-Path $taskPackageRoot 'target\release\redis-manager.exe'
if (-not (Test-Path -LiteralPath $taskExe)) { throw 'Release executable is missing.' }
$taskDist = Join-Path $taskPackageRoot 'dist'
New-Item -ItemType Directory -Force -Path $taskDist | Out-Null
$taskInstaller = Join-Path $taskDist "RedisManager-$taskVersion-setup-x64.exe"
$taskIcon = Join-Path $taskPackageRoot 'assets\redis-manager.ico'

& $taskNsisPath '/INPUTCHARSET' 'UTF8' '/WX' '/V3' "/DAPP_VERSION=$taskVersion" "/DAPP_EXE=$taskExe" "/DAPP_ICON=$taskIcon" "/DOUTPUT_PATH=$taskInstaller" (Join-Path $taskPackageRoot 'installer\redis-manager.nsi')
if ($LASTEXITCODE -ne 0) { throw 'Installer compilation failed.' }

Get-Item -LiteralPath $taskInstaller | Select-Object FullName,Length
