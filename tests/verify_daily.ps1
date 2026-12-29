#requires -Version 7.0
param([Parameter(Mandatory)][string]$Folder,[Parameter(Mandatory)][uint32]$InputPid)
Set-StrictMode -Version Latest
$ErrorActionPreference='Stop'
$ProgressPreference='SilentlyContinue'
$rust=Split-Path -Parent $PSScriptRoot
$key=$env:SPACE_TEST_RUN
if ($key -cnotmatch '^[0-9a-f]{12}$' -or !$key) {throw 'Test run ID required'}
$run=Join-Path $rust ".artifacts\runs\$key"
$work=Join-Path $run '.artifacts'
if ((Split-Path -Parent $Folder) -ne $work) {throw 'Not in this test run'}
foreach ($p in (Join-Path $rust '.artifacts'),(Split-Path -Parent $run),$run,$work,$Folder,(Join-Path $run 'owner.json')) {
    if ([IO.File]::GetAttributes($p) -band [IO.FileAttributes]::ReparsePoint) {throw 'Linked test path'}
}
$owner=Get-Content -LiteralPath "$run\owner.json" -Raw | ConvertFrom-Json
if ($owner.key -cne $key -or $owner.workspace -ne $rust -or $owner.format -cne 'SpaceTome test run v1' -or
    (Split-Path -Leaf $Folder) -notmatch '^pairs-daily-[0-9a-f]{32}$' -or
    (Get-Content -LiteralPath "$Folder\prepared" -Raw) -ne 'daily-private') {throw 'Private desktop only'}
$bin=Join-Path $Folder 'Modules'
$daily=Join-Path $Folder 'Profile'
. (Join-Path $rust 'scripts\migration\desktop-checks.ps1')
$started=Get-Process -Id $InputPid
if ($started.Path -ne "$Folder\SpaceTome.exe") {throw 'Wrong program'}
$meta=Confirm-Current $started
if (!$meta.pid) {throw 'No service'}
Write-Output 'PASS PowerShell cutover verification against staged Rust binaries'
