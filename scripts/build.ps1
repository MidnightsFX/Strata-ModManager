<#
.SYNOPSIS
    Builds the Windows installer the way the Release workflow does, tests included.

.DESCRIPTION
    Checks that package.json, src-tauri\Cargo.toml and src-tauri\tauri.conf.json agree on the
    version, installs the npm packages from package-lock.json, type-checks and builds the UI, runs
    the Rust tests, then builds the app and its installer in src-tauri\target\release\bundle\nsis.
    Stops at the first step that fails and exits with 1.

.PARAMETER SkipInstall
    Keep the current node_modules instead of reinstalling it from package-lock.json. The script
    won't reinstall it while another build or `npm run dev` holds its files open.

.PARAMETER SkipTests
    Build the installer without running the Rust tests.

.EXAMPLE
    .\scripts\build.ps1
#>
[CmdletBinding()]
param(
    [switch]$SkipInstall,
    [switch]$SkipTests
)

function Invoke-BuildStep {
    param(
        [Parameter(Mandatory)][string]$Name,
        [Parameter(Mandatory)][string]$Command,
        [string[]]$Arguments = @()
    )
    Write-Host ''
    Write-Host "==> $Name" -ForegroundColor Cyan
    $watch = [Diagnostics.Stopwatch]::StartNew()
    $global:LASTEXITCODE = 0
    & $Command @Arguments
    if ($LASTEXITCODE -ne 0) { throw "$Name failed (exit code $LASTEXITCODE)." }
    Write-Host ('    done in {0:m\:ss}' -f $watch.Elapsed) -ForegroundColor DarkGray
}

# npm ci deletes node_modules first, and stops halfway, leaving it unusable, when another build or
# `npm run dev` holds one of its native modules open.
function Test-NodeModulesInUse {
    if (-not (Test-Path node_modules)) { return $false }
    foreach ($file in Get-ChildItem node_modules -Recurse -File -Include *.node, *.exe -ErrorAction SilentlyContinue) {
        try { [IO.File]::Open($file.FullName, 'Open', 'ReadWrite', 'None').Dispose() }
        catch { return $true }
    }
    return $false
}

Push-Location (Split-Path -Parent $PSScriptRoot)
try {
    # rustup puts cargo on the user PATH, which shells and editors started before the install don't see.
    if (-not (Get-Command cargo -ErrorAction SilentlyContinue)) {
        $env:Path = (Join-Path $env:USERPROFILE '.cargo\bin') + ';' + $env:Path
    }
    foreach ($tool in 'node', 'npm.cmd', 'cargo') {
        if (-not (Get-Command $tool -ErrorAction SilentlyContinue)) {
            throw "$tool was not found. Install Node.js and Rust (see Development in README.md)."
        }
    }
    Write-Host ('node {0}, npm {1}, {2}' -f (node --version), (npm.cmd --version), (cargo --version))

    $version = node scripts/release.mjs version
    if ($LASTEXITCODE -ne 0) { throw 'The version check failed.' }
    Write-Host "Building Strata $version"
    $started = Get-Date

    if (-not $SkipInstall) {
        if (Test-NodeModulesInUse) {
            throw 'node_modules is in use by another build or npm run dev. Stop it first, or run with -SkipInstall.'
        }
        Invoke-BuildStep -Name 'Installing npm packages' -Command npm.cmd -Arguments 'ci'
    }
    if (-not $SkipTests) {
        # The Rust tests embed the built UI, so it is built before them; `tauri build` builds it again.
        Invoke-BuildStep -Name 'Type-checking and building the UI' -Command npm.cmd -Arguments 'run', 'web:build'
        Invoke-BuildStep -Name 'Running the Rust tests' -Command npm.cmd -Arguments 'test'
    }
    Invoke-BuildStep -Name 'Building the app and installer' -Command npm.cmd -Arguments 'run', 'build'

    $product = (Get-Content src-tauri\tauri.conf.json -Raw -Encoding UTF8 | ConvertFrom-Json).productName
    $installer = Get-Item "src-tauri\target\release\bundle\nsis\${product}_${version}_x64-setup.exe" -ErrorAction SilentlyContinue
    if (-not $installer -or $installer.LastWriteTime -lt $started) {
        throw "The build finished but did not write ${product}_${version}_x64-setup.exe."
    }

    Write-Host ''
    Write-Host ('Built {0} {1} in {2:m\:ss}' -f $product, $version, ((Get-Date) - $started)) -ForegroundColor Green
    Write-Host "Installer: $($installer.FullName)"
}
catch {
    Write-Host ''
    Write-Host "Build failed: $($_.Exception.Message)" -ForegroundColor Red
    exit 1
}
finally {
    Pop-Location
}
