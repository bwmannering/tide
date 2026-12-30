#!/bin/sh
# Builds Tide.exe from inside Ubuntu (WSL): sh build-windows.sh
# Needs, once, as root: apt install gcc-mingw-w64-x86-64 g++-mingw-w64-x86-64; rustup target add x86_64-pc-windows-gnu
# An open Tide keeps running the old version until it is closed.
# With Smart App Control on, Windows may refuse to run a new build, because it is not signed.
set -e
cd "$(dirname "$0")"
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$HOME/build/journal-win}"
cargo build --release --target x86_64-pc-windows-gnu --bin tide
out="$CARGO_TARGET_DIR/x86_64-pc-windows-gnu/release"
# Into the folder given, or else where Windows keeps programs of one user.
to="${1:-$(wslpath "$(cd /mnt/c && /mnt/c/Windows/System32/cmd.exe /c "echo %LOCALAPPDATA%" | tr -d "\r")")/Programs/Tide}"
mkdir -p "$to"
# Windows lets a running program be renamed but not replaced.
rm -f "$to"/Tide.old*.exe 2>/dev/null || true
[ -f "$to/Tide.exe" ] && mv "$to/Tide.exe" "$to/Tide.old$(date +%s).exe"
cp "$out/tide.exe" "$to/Tide.exe"
[ -f "$to/WebView2Loader.dll" ] || cp "$(ls "$out"/build/webview2-com-sys*/out/x64/WebView2Loader.dll "$out"/build/webview2-com-sys/*/out/x64/WebView2Loader.dll 2>/dev/null | head -1)" "$to/"
cp tide.ico "$to/"
echo "built $to/Tide.exe"
