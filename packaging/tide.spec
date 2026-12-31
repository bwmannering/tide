# Makes the package for Fedora from files that are built already. Run by packaging/build.sh, which passes `tide_version` and `from`.
# What it needs from the system is found by looking at the program.
Name: tide-notes
Version: %{tide_version}
Release: 1
Summary: A daily note-taking app
License: MIT
URL: https://github.com/bwmannering/tide

%global debug_package %{nil}
%global __strip /bin/true
%global _build_id_links none

%description
Good for work, school, journaling and code. Every day gets a page, notes link
to each other, and a map shows how it all connects. Plain Markdown files.

%install
cp -a %{from}/usr %{buildroot}/

%files
/usr/bin/tide
/usr/share/applications/tide.desktop
/usr/share/icons/hicolor/256x256/apps/tide.png
/usr/share/doc/tide-notes
