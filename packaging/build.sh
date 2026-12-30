#!/bin/sh
# Makes all the downloads, from Ubuntu: sh packaging/build.sh [FOLDER]
# Tide-Setup.exe and Tide-windows.zip for Windows, and tide_amd64.deb for Ubuntu and Debian.
# Needs what build-windows.sh needs, and once, as root: apt install nsis zip imagemagick
set -e
cd "$(dirname "$0")/.."
here="$(pwd)"
version="$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)"
mkdir -p "${1:-dist}"
out="$(cd "${1:-dist}" && pwd)"
work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT

win="${WIN_TARGET:-$HOME/build/journal-win}"
lin="${LINUX_TARGET:-$HOME/build/journal}"
CARGO_TARGET_DIR="$win" cargo build -q --release --target x86_64-pc-windows-gnu --bin tide &
one=$!
CARGO_TARGET_DIR="$lin" cargo build -q --release --bin tide
wait $one

third() {
  cargo tree --target "$1" -e normal --prefix none -f '{p}' | sed 's/ (.*//' | sort -u > "$work/tree"
  cargo metadata --format-version 1 --filter-platform "$1" > "$work/meta"
  python3 packaging/licenses.py "$work/tree" "$work/meta" editor/LICENSES.txt "$2"
}

# Windows
w="$work/Tide"
mkdir -p "$w/licenses"
built="$win/x86_64-pc-windows-gnu/release"
cp "$built/tide.exe" "$w/Tide.exe"
cp "$(ls "$built"/build/webview2-com-sys*/out/x64/WebView2Loader.dll "$built"/build/webview2-com-sys/*/out/x64/WebView2Loader.dll 2>/dev/null | head -1)" "$w/"
cp LICENSE "$w/"
cp fonts/*OFL.txt "$w/licenses/"
third x86_64-pc-windows-gnu "$w/licenses/THIRD-PARTY.txt"
rm -f "$out/Tide-windows.zip"
(cd "$work" && zip -qr "$out/Tide-windows.zip" Tide)
(cd packaging && makensis -V2 -DVERSION="$version" -DFROM="$w" -DOUT="$out/Tide-Setup.exe" $NSIS_EXTRA windows.nsi)

# Ubuntu and Debian
d="$work/deb"
mkdir -p "$d/DEBIAN" "$d/usr/bin" "$d/usr/share/applications" "$d/usr/share/icons/hicolor/256x256/apps" "$d/usr/share/doc/tide-notes"
install -m 755 "$lin/release/tide" "$d/usr/bin/tide"
install -m 644 packaging/tide.desktop "$d/usr/share/applications/tide.desktop"
convert 'tide.ico[0]' -resize 256x256 "$d/usr/share/icons/hicolor/256x256/apps/tide.png"
cp LICENSE "$d/usr/share/doc/tide-notes/copyright"
cat fonts/*OFL.txt > "$d/usr/share/doc/tide-notes/fonts.txt"
third x86_64-unknown-linux-gnu "$d/usr/share/doc/tide-notes/THIRD-PARTY.txt"
find "$d" -type d -exec chmod 755 {} +
find "$d/usr/share" -type f -exec chmod 644 {} +
libc="$(objdump -T "$d/usr/bin/tide" | grep -o 'GLIBC_[0-9.]*' | sort -V | tail -1 | cut -d_ -f2)"
cat > "$d/DEBIAN/control" <<END
Package: tide-notes
Version: $version
Architecture: amd64
Maintainer: bwmannering <61435017+bwmannering@users.noreply.github.com>
Installed-Size: $(du -sk "$d/usr" | cut -f1)
Depends: libc6 (>= $libc), libwebkit2gtk-4.1-0, libgtk-3-0t64 | libgtk-3-0, libsoup-3.0-0, libxdo3, libssl3t64 | libssl3
Section: editors
Priority: optional
Homepage: https://github.com/bwmannering/tide
Description: A daily note-taking app
 Good for work, school and journaling. Every day gets a page, notes link to
 each other, and a map shows how it all connects. Plain Markdown files.
END
dpkg-deb --root-owner-group --build "$d" "$out/tide_amd64.deb"
ls -l "$out"
