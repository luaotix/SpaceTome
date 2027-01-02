#requires -Version 7.0
[CmdletBinding()]
param([switch]$Setup, [switch]$Test, [switch]$Package, [switch]$WithObsidian, [switch]$Performance, [switch]$TestTransfer, [switch]$TestBrowser, [switch]$TestDevices,
    [switch]$Symbols, [switch]$TestNotes, [switch]$CompareNotes, [switch]$Finalize, [switch]$PreviewCleanup, [ValidateNotNullOrEmpty()][string]$ReleaseArchive,
    [switch]$TestPanel, [switch]$TestPanelVisual, [switch]$TestClip, [switch]$TestClipBrowser, [switch]$TestClipRetention, [switch]$TestMonitor, [switch]$TestLayouts, [switch]$TestHooks, [string]$CompareKeyStats, [ValidateRange(1,10)][int]$Rounds=3)
$Edition = 'Desktop'
$ErrorActionPreference = 'Stop'
if ($Finalize -or $PreviewCleanup) {
    if (($Finalize -and $PreviewCleanup) -or ($PSBoundParameters.Keys | Where-Object { $_ -notin 'Finalize','PreviewCleanup','ReleaseArchive' })) {
        throw 'Run -Finalize or -PreviewCleanup separately, optionally with -ReleaseArchive.'
    }
    if ($ReleaseArchive) { $ReleaseArchive = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($ReleaseArchive) }
} elseif ($PSBoundParameters.ContainsKey('ReleaseArchive')) {
    throw '-ReleaseArchive requires -PreviewCleanup or -Finalize.'
}
if ($Symbols -and ($TestMonitor -or $TestPanel -or $TestPanelVisual -or $TestClip -or $TestClipBrowser -or $TestClipRetention -or $TestLayouts -or $TestHooks -or $CompareKeyStats -or $TestNotes -or $CompareNotes -or $TestBrowser -or $TestDevices -or $TestTransfer)) {
    throw 'Use -Symbols with a full build, -Test or -Package. Targeted tests use ordinary release binaries.'
}
$variables = 'SPACE_LAYOUT_ID','SPACE_LAYOUT_REV','SPACE_SYMBOLS','PATH','CARGO_HOME','CARGO_TARGET_DIR','CARGO_TERM_COLOR','PYTHONUTF8','SQLITE3_LIB_DIR','CARGO_ENCODED_RUSTFLAGS','RUST_TEST_BIN','SPACE_TEST_PWSH','SPACE_EDITION','SPACE_TEST_RUN','CARGO_INCREMENTAL','CARGO_PROFILE_TEST_DEBUG'
$prior = @{}
foreach ($key in $variables) { $prior[$key]=[Environment]::GetEnvironmentVariable($key,'Process') }
function Invoke-SpaceTomeStep([string]$File, [string[]]$Arguments) {
    $timer = [Diagnostics.Stopwatch]::StartNew()
    & $File @Arguments
    if ($testRun) {
        $step = if ($File -eq 'python') { $Arguments[1] } else { "$File $($Arguments[0])" }
        $detail = [ordered]@{ edition=$Edition; step=$step; exit=$LASTEXITCODE; ms=$timer.ElapsedMilliseconds }
        [IO.File]::AppendAllText($steps, ($detail | ConvertTo-Json -Compress) + [Environment]::NewLine)
    }
    if ($LASTEXITCODE -ne 0) { throw "Failed ($LASTEXITCODE) $File $Arguments" }
}
function Initialize-SpaceLayout {
    $options = @('-B','scripts/layout.py')
    if ($TestMonitor -or $Test -or $Package -or $WithObsidian) { $options += '--test' }
    $pair = Invoke-SpaceTomeStep python $options
    if ($pair -cnotmatch '^([0-9a-f]{15}) ([0-9a-f]{64})$') { throw 'Invalid layout pair' }
    $env:SPACE_LAYOUT_REV = $Matches[1]
    $env:SPACE_LAYOUT_ID = $Matches[2]
}
function Invoke-SpaceTomeBuild {
    $env:SPACE_LAYOUT_ID = $null
    $env:SPACE_LAYOUT_REV = $null
    $env:SPACE_EDITION = $Edition
    $env:CARGO_TARGET_DIR = Join-Path $PSScriptRoot "target/$Edition"
    $env:SPACE_SYMBOLS = if ($Symbols) { '1' } else { '0' }
    $output = if ($Symbols) { 'stripped' } else { 'release' }
    $env:RUST_TEST_BIN = Join-Path $env:CARGO_TARGET_DIR $output
    $env:SPACE_TEST_PWSH = Join-Path $PSHOME 'pwsh.exe'
    if ($Setup) { Invoke-SpaceTomeStep python @('-B','scripts/sdk.py') }
    . ./env.ps1
    if ($Setup) {
        Invoke-SpaceTomeStep cargo @('fetch','--locked','--target','x86_64-pc-windows-gnu')
        if ($Symbols) {
            Invoke-SpaceTomeStep cargo @('fetch','--manifest-path','scripts/symbolize/Cargo.toml','--locked','--target','x86_64-pc-windows-gnu')
        }
        Invoke-SpaceTomeStep pnpm.cmd @('--dir','web','install','--frozen-lockfile','--ignore-scripts')
    }
    $lock = @('--offline','--locked','--target-dir',$env:CARGO_TARGET_DIR)
    # A targeted run reuses only this edition's assets. Never rebuild over
    # mismatched inputs and accidentally turn a failed validation into a pass.
    if (($TestHooks -or $CompareKeyStats -or $TestNotes -or $CompareNotes) -and
        !(Test-Path -LiteralPath "web/dist/$Edition/index.html")) {
        Invoke-SpaceTomeStep pnpm.cmd @('--dir','web','run','build')
    }
    if ($TestMonitor) {
        Invoke-SpaceTomeStep pnpm.cmd @('--dir','web','run','build')
        Initialize-SpaceLayout
        Invoke-SpaceTomeStep cargo (@('build','--release','-p','space-data','-p','space-monitor','--bins') + $lock)
        Invoke-SpaceTomeStep python @('-B','scripts/editions.py','SpaceData.exe','SpaceMonitor.exe')
        Invoke-SpaceTomeStep python @('-B','scripts/editions.py','--stage-layout')
        Invoke-SpaceTomeStep cargo (@('test','-p','space-data','--bin','SpaceData') + $lock + @('monitor::'))
        Invoke-SpaceTomeStep cargo (@('test','-p','space-monitor-core','-p','space-monitor-win','-p','space-monitor') + $lock)
        Invoke-SpaceTomeStep cargo (@('build','--release','-p','space-tome','--bin','simulate','--features','synthetic') + $lock)
        Invoke-SpaceTomeStep python @('-B','tests/SpaceData/monitor_station.py')
        Invoke-SpaceTomeStep python @('-B','tests/SpaceData/monitor.py')
        return
    }
    if ($TestClip -or $TestClipBrowser -or $TestClipRetention) {
        Invoke-SpaceTomeStep pnpm.cmd @('--dir','web','run','build')
        Initialize-SpaceLayout
        Invoke-SpaceTomeStep cargo (@('build','--release','--workspace','--bins') + $lock)
        Invoke-SpaceTomeStep python @('-B','scripts/editions.py','--stage-layout')
        if ($TestClip) {
            Invoke-SpaceTomeStep python @('-B','tests/clip_images_station.py')
            Invoke-SpaceTomeStep python @('-B','tests/clip_station.py')
            Invoke-SpaceTomeStep cargo (@('test','--release','-p','space-tome','--bin','SpaceTome') + $lock + @('--','clip::','hooks::clipboard_shortcuts','--nocapture'))
            Invoke-SpaceTomeStep cargo (@('test','-p','space-data','-p','space-core') + $lock + @('--','clip::','clipboard_stats::'))
        }
        if ($TestClipBrowser) {
            Invoke-SpaceTomeStep python @('-B','tests/clip_browser.py')
        }
        if ($TestClipRetention) {
            Invoke-SpaceTomeStep python @('-B','tests/SpaceData/clip_retention.py')
            Invoke-SpaceTomeStep python @('-B','tests/clip_cleanup_station.py')
        }
        return
    }
    if ($TestPanelVisual -and !$TestPanel) {
        # A short native rendering pass for artwork iteration. Keep it under
        # the same test lock, isolated desktop and cleanup as the release run.
        $visual = @('test','-p','space-tome','--bin','SpaceTome')
        if ($env:SPACE_PANEL_ROUNDS -or $env:SPACE_MOTION_TIMING) { $visual += '--release' }
        Invoke-SpaceTomeStep cargo ($visual + $lock + @('--','window_tests::visual_check_in_separate_desktop','launcher::desk::','--nocapture'))
        return
    }
    if ($TestPanel) {
        Invoke-SpaceTomeStep pnpm.cmd @('--dir','web','run','build')
        Invoke-SpaceTomeStep cargo (@('test','--release','-p','space-theme','--features','artwork','--lib') + $lock)
        Invoke-SpaceTomeStep cargo (@('test','--release','-p','space-platform','--lib') + $lock + @('--','picker::','navigation::','gdi::bevel::'))
        Initialize-SpaceLayout
        Invoke-SpaceTomeStep cargo (@('build','--release','--workspace','--bins') + $lock)
        Invoke-SpaceTomeStep python @('-B','scripts/editions.py','--stage-layout')
        Invoke-SpaceTomeStep python @('-B','tests/shortcut_station.py')
        Invoke-SpaceTomeStep cargo (@('test','--release','-p','space-tome','--bin','SpaceTome') + $lock)
        Invoke-SpaceTomeStep python @('-B','tests/daily_station.py')
        Invoke-SpaceTomeStep python @('-B','tests/clip_station.py')
        Invoke-SpaceTomeStep python @('-B','tests/launcher_station.py')
        return
    }
    if ($TestLayouts) {
        Invoke-SpaceTomeStep cargo (@('build','--release','-p','space-layout','--bin','SpaceLayout') + $lock)
        Invoke-SpaceTomeStep cargo (@('test','-p','space-layout-core','-p','space-layout') + $lock)
        return
    }
    if ($TestHooks -or $CompareKeyStats) {
        Invoke-SpaceTomeStep cargo (@('test','--release','-p','space-core','--lib') + $lock + @('aggregate::tests'))
        Invoke-SpaceTomeStep cargo (@('test','--release','-p','space-tome','--bin','SpaceTome') + $lock + @('hooks::health::tests'))
        Invoke-SpaceTomeStep cargo (@('build','--release','-p','space-data','--bin','SpaceData') + $lock)
        Invoke-SpaceTomeStep python @('-B','scripts/editions.py','SpaceData.exe')
        $options = @('-B','tests/SpaceInput/compare.py')
        if ($CompareKeyStats) {
            $options += @('--keystats', $CompareKeyStats, '--rounds', "$Rounds")
        }
        Invoke-SpaceTomeStep python $options
        return
    }
    if ($TestNotes -or $CompareNotes) {
        Invoke-SpaceTomeStep cargo (@('build','--release','-p','space-notes','--bin','SpaceNotes') + $lock)
        Invoke-SpaceTomeStep python @('-B','scripts/editions.py','SpaceNotes.exe')
        if ($CompareNotes) {
            Invoke-SpaceTomeStep python @('-B','tests/space_notes_appearance.py','--compare')
        }
        if ($TestNotes) {
            Invoke-SpaceTomeStep cargo (@('test','-p','space-notes','--bin','SpaceNotes') + $lock)
            Invoke-SpaceTomeStep python @('-B','tests/grid_station.py')
            Invoke-SpaceTomeStep python @('-B','tests/space_notes_desktop.py','--release')
            Invoke-SpaceTomeStep python @('-B','tests/space_notes_appearance.py')
        }
        return
    }
    if ($TestBrowser -or $TestDevices) {
        Invoke-SpaceTomeStep cargo (@('build','--release','-p','space-tome','--bin','simulate','--features','synthetic') + $lock)
        Invoke-SpaceTomeStep python @('-B','scripts/editions.py','SpaceData.exe')
    }
    if ($TestBrowser) {
        Invoke-SpaceTomeStep python @('-B','tests/SpaceData/chrome.py')
        return
    }
    if ($TestDevices) {
        Invoke-SpaceTomeStep python @('-B','tests/SpaceData/devices.py')
        Invoke-SpaceTomeStep python @('-B','tests/SpaceData/browser_devices.py')
        return
    }
    if ($TestTransfer) {
        Invoke-SpaceTomeStep python @('-B','scripts/editions.py')
        Invoke-SpaceTomeStep python @('-B','tests/first_run_station.py')
        Invoke-SpaceTomeStep python @('-B','tests/transfer_station.py')
        return
    }
    if ($Package) {
        $params = @('-B','scripts/source_bundle.py','prepare')
        if ($Setup) { $params += '--fetch' }
        $sourceId = Invoke-SpaceTomeStep python $params
        if ($sourceId -cnotmatch '^[0-9a-f]{64}$') { throw 'Invalid source fingerprint' }
    }
    Invoke-SpaceTomeStep pnpm.cmd @('--dir','web','run','build')
    Initialize-SpaceLayout
    $regression = $Test -or $Package -or $WithObsidian
    if ($Symbols) {
        $options = @('-B','scripts/symbols.py','build')
        if ($regression -or $Performance) { $options += '--simulate' }
        Invoke-SpaceTomeStep python $options
        Invoke-SpaceTomeStep cargo @('fmt','--manifest-path','scripts/symbolize/Cargo.toml','--all','--','--check')
        Invoke-SpaceTomeStep python @('-B','tests/diagnostics/check.py')
    } else {
        Invoke-SpaceTomeStep cargo (@('build','--release','--workspace','--bins') + $lock)
    }
    Invoke-SpaceTomeStep python @('-B','scripts/editions.py')
    Invoke-SpaceTomeStep python @('-B','scripts/editions.py','--stage-layout')
    if ($regression -or $Performance) {
        if (!$Symbols) {
            Invoke-SpaceTomeStep cargo (@('build','--release','-p','space-tome','--bin','simulate','--features','synthetic') + $lock)
        }
        Invoke-SpaceTomeStep python @('-B','scripts/editions.py','simulate.exe')
    }
    if ($regression) {
        Invoke-SpaceTomeStep python @('-B','tests/workspace.py')
        Invoke-SpaceTomeStep python @('-B','tests/identity.py')
        Invoke-SpaceTomeStep python @('-B','tests/release_cleanup.py')
        Invoke-SpaceTomeStep cargo @('fmt','--all','--','--check')
        Invoke-SpaceTomeStep cargo (@('test','--workspace','--all-targets') + $lock)
        Invoke-SpaceTomeStep pnpm.cmd @('--dir','web','run','test')
        Invoke-SpaceTomeStep python @('-B','tests/SpaceData/navigation.py')
        Invoke-SpaceTomeStep python @('-B','tests/SpaceData/devices.py')
        Invoke-SpaceTomeStep python @('-B','tests/SpaceData/browser_devices.py')
        Invoke-SpaceTomeStep python @('-B','tests/transfer_station.py')
        Invoke-SpaceTomeStep python @('-B','tests/SpaceData/storage.py')
        Invoke-SpaceTomeStep python @('-B','tests/SpaceData/inventory.py')
        Invoke-SpaceTomeStep python @('-B','tests/SpaceData/sound.py')
        Invoke-SpaceTomeStep python @('-B','tests/SpaceData/monitor_station.py')
        Invoke-SpaceTomeStep python @('-B','tests/SpaceData/monitor.py')
        Invoke-SpaceTomeStep python @('-B','tests/SpaceData/frozen.py')
        Invoke-SpaceTomeStep python @('-B','tests/SpaceData/upgrade.py')
        Invoke-SpaceTomeStep python @('-B','tests/SpaceData/sources.py')
        Invoke-SpaceTomeStep python @('-B','tests/SpaceData/word_process.py')
        Invoke-SpaceTomeStep python @('-B','tests/SpaceData/chrome.py')
        Invoke-SpaceTomeStep python @('-B','tests/pairs_station.py')
        Invoke-SpaceTomeStep python @('-B','tests/SpaceInput/compare.py')
        Invoke-SpaceTomeStep python @('-B','tests/grid_station.py')
        if ($WithObsidian) {
            if (!$env:OBSIDIAN_BINARY) { throw 'Set OBSIDIAN_BINARY for the optional isolated client test.' }
            Invoke-SpaceTomeStep python @('-B','tests/pairs_obsidian.py')
        }
        Invoke-SpaceTomeStep python @('-B','tests/space_notes_desktop.py','--release')
        Invoke-SpaceTomeStep python @('-B','tests/space_notes_appearance.py')
        if (!$Package) {
            Invoke-SpaceTomeStep python @('-B','tests/daily_station.py')
            Invoke-SpaceTomeStep python @('-B','tests/first_run_station.py')
            Invoke-SpaceTomeStep python @('-B','tests/shortcut_station.py')
            Invoke-SpaceTomeStep python @('-B','tests/clip_images_station.py')
            Invoke-SpaceTomeStep python @('-B','tests/clip_station.py')
            Invoke-SpaceTomeStep python @('-B','tests/launcher_station.py')
        }
    }
    if ($Performance) {
        Invoke-SpaceTomeStep cargo (@('test','--release','-p','space-keys','--lib') + $lock + @('profile_decisions','--','--ignored','--nocapture'))
        Invoke-SpaceTomeStep python @('-B','tests/SpaceData/performance.py','--repeat','31')
        Invoke-SpaceTomeStep python @('-B','tests/SpaceData/device_history.py')
        Invoke-SpaceTomeStep pnpm.cmd @('--dir','web','run','test:performance')
    }
    if ($Package) { Invoke-SpaceTomeStep python @('-B','scripts/pack.py',$sourceId) }
    if ($Symbols) { Invoke-SpaceTomeStep python @('-B','scripts/symbols.py','verify') }
}

# Use the checkout's filesystem, shared even across Windows logon sessions.
$gate = $null
$testRun = $null
$outcome = "interrupted"
Push-Location -LiteralPath $PSScriptRoot
try {
    $work = Join-Path $PSScriptRoot '.artifacts'
    $lockFile = Join-Path $work 'build.lock'
    if (!$PreviewCleanup) { [void][IO.Directory]::CreateDirectory($work) }
    foreach ($path in $work,$lockFile) {
        if ((Test-Path -LiteralPath $path) -and ([IO.File]::GetAttributes($path) -band [IO.FileAttributes]::ReparsePoint)) {
            throw 'Refusing a linked build lock or output directory.'
        }
    }
    try {
        if (!$PreviewCleanup) {
            $gate = [IO.File]::Open($lockFile, 'OpenOrCreate', 'ReadWrite', 'None')
        } elseif ([IO.File]::Exists($lockFile)) {
            $gate = [IO.File]::Open($lockFile, 'Open', 'Read', 'None')
        }
    } catch [IO.IOException] {
        if (($_.Exception.HResult -band 65535) -ne 32) { throw }
        throw 'A build or finalization is already running in this checkout.'
    }
    if ($Finalize -or $PreviewCleanup) {
        $action = if ($Finalize) { 'finish' } else { 'preview' }
        $cleanupArgs = @('-B','scripts/finish_release.py',$action)
        if ($ReleaseArchive) { $cleanupArgs += @('--archive', $ReleaseArchive) }
        Invoke-SpaceTomeStep python $cleanupArgs
        return
    }
    $track = $TestMonitor -or $TestPanel -or $TestPanelVisual -or $TestClip -or $TestClipBrowser -or $TestClipRetention -or $TestLayouts -or $Test -or $Package -or $WithObsidian -or $Performance -or $TestTransfer -or $TestBrowser -or $TestDevices -or $TestNotes -or $CompareNotes -or $TestHooks -or $CompareKeyStats
    if ($track) {
        $tags = ($PSBoundParameters.Keys | Where-Object { $_ -match '^(Compare|Test|Performance|Package|WithObsidian)' }) -join '+'
        $key = python -B scripts/test_runs.py begin $PID $tags
        if ($LASTEXITCODE -or $key -cnotmatch '^[a-f0-9]{12}$') { throw 'Cannot create a private test directory' }
        $testRun = $key
        $env:SPACE_TEST_RUN = $key
        $steps = Join-Path $work "runs/$key/.artifacts/steps.jsonl"
    }
    Invoke-SpaceTomeBuild
    $outcome = 'passed'
} catch {
    $outcome = 'failed'
    throw
} finally {
    try {
        if ($testRun) {
            python -B scripts/test_runs.py finish $testRun $outcome --cache
            if ($LASTEXITCODE) {
                if ($outcome -eq 'passed') { throw 'Test output cleanup failed' }
                Write-Warning 'Test output cleanup is pending. Retrying on the next test.'
            }
        }
    } finally {
        if ($gate) { $gate.Dispose() }
        Pop-Location
        foreach ($key in $variables) {
            # PowerShell converts $null to an empty string for a .NET string parameter.
            if ($null -eq $prior[$key]) {
                [Environment]::SetEnvironmentVariable($key,[NullString]::Value,'Process')
            } else {
                [Environment]::SetEnvironmentVariable($key,$prior[$key],'Process')
            }
        }
    }
}
