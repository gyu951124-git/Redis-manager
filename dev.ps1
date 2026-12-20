param(
    [ValidateSet('run', 'check', 'test', 'build', 'fmt', 'clippy')]
    [string]$Action = 'run',
    [switch]$Release,
    [switch]$Live,
    [UInt16]$RedisTestPort = 6398
)
$ErrorActionPreference = 'Stop'
Set-Location -LiteralPath $PSScriptRoot
$localCompiler = Join-Path $PSScriptRoot '.tools\w64devkit\bin'
if (Test-Path -LiteralPath $localCompiler) {
    $env:Path = "$localCompiler;$env:Path"
    $env:CARGO_TARGET_X86_64_PC_WINDOWS_GNU_LINKER = Join-Path $localCompiler 'gcc.exe'
    $env:CARGO_TARGET_X86_64_PC_WINDOWS_GNU_RUSTFLAGS = '-C link-self-contained=yes'
}
$localCargo = Join-Path $PSScriptRoot '.tools\cargo\bin\cargo.exe'
if (Test-Path -LiteralPath $localCargo) {
    $env:CARGO_HOME = Join-Path $PSScriptRoot '.tools\cargo'
    $env:RUSTUP_HOME = Join-Path $PSScriptRoot '.tools\rustup'
    $env:Path = "$PSScriptRoot\.tools\cargo\bin;$env:Path"
    $cargoCommand = $localCargo
} else {
    $cargoCommand = (Get-Command cargo -ErrorAction Stop).Source
}
$cargoArguments = @($Action)
if ($Release -and $Action -in @('run', 'build', 'test')) { $cargoArguments += '--release' }
if ($Action -eq 'clippy') { $cargoArguments += @('--all-targets', '--', '-D', 'warnings') }
if ($Action -eq 'test' -and $Live) {
    $env:REDIS_MANAGER_TEST_PORT = $RedisTestPort.ToString()
    $cargoArguments += @('live_redis_round_trip_and_conflict_protection', '--', '--ignored', '--nocapture')
}
& $cargoCommand @cargoArguments
exit $LASTEXITCODE
