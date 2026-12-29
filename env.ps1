$ErrorActionPreference='Stop'
$env:CARGO_HOME = Join-Path $PSScriptRoot '.tools/cargo'
$env:PATH = "$(Join-Path $PSScriptRoot '.tools/sdk/bin');$(Join-Path $PSScriptRoot '.tools/sdk/lib/rustlib/x86_64-pc-windows-gnu/bin');$env:PATH"
$env:PYTHONUTF8='1'
$env:CARGO_TERM_COLOR='never'
# Debug incremental graphs from successive tool builds can dwarf the source.
if (!$env:CARGO_INCREMENTAL) { $env:CARGO_INCREMENTAL = '0' }
if (!$env:CARGO_PROFILE_TEST_DEBUG) { $env:CARGO_PROFILE_TEST_DEBUG = '0' }
if (!(Test-Path -LiteralPath (Join-Path $PSScriptRoot '.tools/sdk/bin/cargo.exe'))) { throw 'Run python -B scripts/sdk.py first' }
$env:SQLITE3_LIB_DIR = Join-Path $PSScriptRoot '.tools/sqlite'
$env:PATH = "$(Join-Path $PSScriptRoot 'vendor/sqlite');$(Join-Path $PSScriptRoot '.tools/sdk/lib/rustlib/x86_64-pc-windows-gnu/bin/self-contained');$env:PATH"
python -B (Join-Path $PSScriptRoot 'scripts/runtime_inputs.py')
if ($LASTEXITCODE) {throw 'Missing or invalid runtime dependencies. Run ./build.ps1 -Setup.'}
python -B (Join-Path $PSScriptRoot 'scripts/sqlite_link.py')
if ($LASTEXITCODE) {throw 'Building SQLite import library failed'}
$adapter = Join-Path $PSScriptRoot 'scripts/dlltool.rs'
$adapterBin = Join-Path $PSScriptRoot '.tools/lld-dlltool.exe'
if (!(Test-Path -LiteralPath $adapterBin) -or ((Get-Item $adapter).LastWriteTime -gt (Get-Item $adapterBin).LastWriteTime)) {
    rustc --edition=2021 $adapter -o $adapterBin
    if ($LASTEXITCODE) {throw 'Building private LLD helper failed'}
}
$env:CARGO_ENCODED_RUSTFLAGS = @(
    '-C', "dlltool=$adapterBin", '-C', 'linker=rust-lld.exe',
    '-C', 'linker-flavor=ld.lld', '-C', 'link-self-contained=yes',
    "--remap-path-prefix=$PSScriptRoot=."
) -join [char]31
