#!/bin/bash
# Builds the release from this source tree, reproducibly (see DEVELOPMENT.md, "Build").
# payload/ gets the program and its uninstaller; dist/ gets the setup that carries them,
# the program on its own, and SHA256SUMS.txt.
# Needs: cargo-zigbuild, python3 with ziglang, the x86_64-pc-windows-gnu standard library.
set -euo pipefail
cd "$(dirname "$0")/.."
T=x86_64-pc-windows-gnu
V=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
N=${V//./_}
R=target/res
mkdir -p dist payload "$R"
zero() { python3 tools/pe_zero_timestamp.py "$1" > /dev/null; }

# Icon file, then one resource per exe: icon, version information and the manifest
# The standard UI runs as the invoking user. Setup and guard operations request elevation.
cargo run -q --example preview -- ico assets/VictusPointerGuard.ico
rc() { # name, description, original file name
  cat > "$R/$1.rc" <<RC
1 ICON "../../assets/VictusPointerGuard.ico"
1 24 "../../assets/app.manifest"
1 VERSIONINFO
FILEVERSION ${V//./,},0
PRODUCTVERSION ${V//./,},0
FILEOS 0x40004
FILETYPE 0x1
BEGIN
  BLOCK "StringFileInfo"
  BEGIN
    BLOCK "040904B0"
    BEGIN
      VALUE "CompanyName", "Victus Pointer Guard"
      VALUE "FileDescription", "$2"
      VALUE "FileVersion", "$V"
      VALUE "OriginalFilename", "$3"
      VALUE "ProductName", "Victus Pointer Guard"
      VALUE "ProductVersion", "$V"
    END
  END
  BLOCK "VarFileInfo"
  BEGIN
    VALUE "Translation", 0x409, 1200
  END
END
RC
  (cd "$R" && python3 -m ziglang rc /nologo /fo "$1.res" "$1.rc")
}
rc program "Victus Pointer Guard - Control Center" "VictusPointerGuardV11.exe"
rc uninstall "Victus Pointer Guard Uninstaller" "Uninstall.exe"
rc setup "Victus Pointer Guard Setup" "VictusPointerGuardV${N}_Setup.exe"

build() { # bin, resource, extra cargo arguments...
  local bin=$1 res=$2; shift 2
  RUSTFLAGS="--remap-path-prefix=${CARGO_HOME:-$HOME/.cargo}=/cargo -C link-arg=$R/$res.res" cargo zigbuild -q --locked --release --target $T --bin "$bin" "$@"
}
# 1. The program. 2. The uninstaller. 3. The setup, which carries both.
build victus-control-center program
cp target/$T/release/victus-control-center.exe payload/VictusPointerGuardV11.exe && zero payload/VictusPointerGuardV11.exe
build victus-uninstall uninstall --features setup
cp target/$T/release/victus-uninstall.exe payload/Uninstall.exe && zero payload/Uninstall.exe
build victus-setup setup --features setup
cp target/$T/release/victus-setup.exe "dist/VictusPointerGuardV${N}_Setup.exe" && zero "dist/VictusPointerGuardV${N}_Setup.exe"
cp payload/VictusPointerGuardV11.exe "dist/VictusPointerGuardV${N}.exe"
(cd dist && sha256sum "VictusPointerGuardV${N}.exe" "VictusPointerGuardV${N}_Setup.exe" > SHA256SUMS.txt && cat SHA256SUMS.txt)
