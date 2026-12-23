# Use a Windows Rust GNU toolchain and Python. Release binaries go to dist.
$ErrorActionPreference = 'Stop'
# Keep this PC's folders, and with them the account name, out of the published programs.
$cargoHome = if ($env:CARGO_HOME) { $env:CARGO_HOME } else { Join-Path $env:USERPROFILE '.cargo' }
$oldFlags = $env:CARGO_ENCODED_RUSTFLAGS
$env:CARGO_ENCODED_RUSTFLAGS = "--remap-path-prefix=$cargoHome=/cargo"
Push-Location (Split-Path -Parent $PSScriptRoot)
try {
    function Build-VictusBinary {
        param([string]$Binary, [switch]$Installer)
        $features = if ($Installer) { @('--features', 'setup') } else { @() }
        & cargo build --release --locked @features --bin $Binary
        if ($LASTEXITCODE -ne 0) { throw "Build failed for $Binary" }
    }
    function Add-VictusResources {
        param([string]$Kind, [string]$Binary, [string]$Destination, [string]$Version)
        & python tools/stamp_resources.py $Kind "target/release/$Binary.exe" $Destination --version $Version
        if ($LASTEXITCODE -ne 0) { throw "Resource update failed for $Binary" }
    }
    $package = Select-String -LiteralPath Cargo.toml -Pattern '^version = "(\d+\.\d+\.\d+)"' | Select-Object -First 1
    if (!$package) { throw 'Package version is missing' }
    $version = $package.Matches[0].Groups[1].Value
    $stem = 'VictusPointerGuardV' + $version.Replace('.', '_')
    # Git does not keep the generated files, so a fresh clone starts without them.
    New-Item -ItemType Directory -Force payload, dist | Out-Null
    & cargo run --locked --example preview -- ico assets/VictusPointerGuard.ico
    if ($LASTEXITCODE -ne 0) { throw 'Icon generation failed' }
    Build-VictusBinary victus-control-center
    Add-VictusResources program victus-control-center payload/VictusPointerGuardV11.exe $version
    Build-VictusBinary victus-uninstall -Installer
    Add-VictusResources uninstall victus-uninstall payload/Uninstall.exe $version
    Build-VictusBinary victus-setup -Installer
    Add-VictusResources setup victus-setup ("dist/" + $stem + "_Setup.exe") $version
    Copy-Item -LiteralPath payload/VictusPointerGuardV11.exe -Destination ("dist/" + $stem + ".exe")
} finally {
    $env:CARGO_ENCODED_RUSTFLAGS = $oldFlags
    Pop-Location
}
