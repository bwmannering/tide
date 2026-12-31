#!/bin/sh
# Makes all the downloads, from Ubuntu: sh packaging/build.sh [FOLDER]
# Tide-Setup.exe and Tide-windows.zip for Windows, tide_amd64.deb for Ubuntu and Debian,
# tide-x86_64.rpm for Fedora and tide-x86_64.pkg.tar.zst for Arch.
# Needs what build-windows.sh needs, and once, as root: apt install nsis zip imagemagick rpm zstd libarchive-tools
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

# The files all the Linux packages hold
d="$work/linux"
mkdir -p "$d/usr/bin" "$d/usr/share/applications" "$d/usr/share/icons/hicolor/256x256/apps" "$d/usr/share/doc/tide-notes"
install -m 755 "$lin/release/tide" "$d/usr/bin/tide"
install -m 644 packaging/tide.desktop "$d/usr/share/applications/tide.desktop"
convert 'tide.ico[0]' -resize 256x256 "$d/usr/share/icons/hicolor/256x256/apps/tide.png"
cp LICENSE "$d/usr/share/doc/tide-notes/copyright"
cat fonts/*OFL.txt > "$d/usr/share/doc/tide-notes/fonts.txt"
third x86_64-unknown-linux-gnu "$d/usr/share/doc/tide-notes/THIRD-PARTY.txt"
find "$d" -type d -exec chmod 755 {} +
find "$d/usr/share" -type f -exec chmod 644 {} +
about='A daily note-taking app'
site=https://github.com/bwmannering/tide

# Fedora
rpmbuild -bb --quiet --target x86_64 --define "tide_version $version" --define "from $d" --define "_topdir $work/rpm" --define "_rpmdir $work" packaging/tide.spec
cp "$work/x86_64/tide-notes-$version-1.x86_64.rpm" "$out/tide-x86_64.rpm"

# Arch
a="$work/arch"
mkdir "$a"
cp -a "$d/usr" "$a/"
cat > "$a/.PKGINFO" <<END
pkgname = tide-notes
pkgbase = tide-notes
pkgver = $version-1
pkgdesc = $about
url = $site
builddate = $(date +%s)
packager = bwmannering <61435017+bwmannering@users.noreply.github.com>
size = $(du -sb "$d/usr" | cut -f1)
arch = x86_64
license = MIT
depend = glibc
depend = gcc-libs
depend = gtk3
depend = webkit2gtk-4.1
depend = libsoup3
END
rm -f "$out/tide-x86_64.pkg.tar.zst"
(
  cd "$a"
  root='--uid 0 --gid 0 --uname root --gname root'
  bsdtar -czf .MTREE $root --format=mtree --options='!all,use-set,type,uid,gid,mode,time,size,sha256,link' .PKGINFO usr
  bsdtar -cf - $root .MTREE .PKGINFO usr | zstd -q -19 -o "$out/tide-x86_64.pkg.tar.zst"
)

# Ubuntu and Debian
mkdir "$d/DEBIAN"
libc="$(objdump -T "$d/usr/bin/tide" | grep -o 'GLIBC_[0-9.]*' | sort -V | tail -1 | cut -d_ -f2)"
cat > "$d/DEBIAN/control" <<END
Package: tide-notes
Version: $version
Architecture: amd64
Maintainer: bwmannering <61435017+bwmannering@users.noreply.github.com>
Installed-Size: $(du -sk "$d/usr" | cut -f1)
Depends: libc6 (>= $libc), libwebkit2gtk-4.1-0, libgtk-3-0t64 | libgtk-3-0, libsoup-3.0-0
Section: editors
Priority: optional
Homepage: $site
Description: $about
 Good for work, school and journaling. Every day gets a page, notes link to
 each other, and a map shows how it all connects. Plain Markdown files.
END
dpkg-deb --root-owner-group --build "$d" "$out/tide_amd64.deb"
ls -l "$out"
