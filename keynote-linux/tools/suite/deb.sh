#!/bin/sh
# The suite as one Debian/Ubuntu package: deb.sh <version> <folder with the four programs> <out.deb>
#
# Double-click it (App Center / Software Install) and Keydeck, Values, Letters and Bramble Notes
# are in the app menu. The package also brings the suite's apt repository and its public key
# (/etc/apt/sources.list.d/bramble-office.sources, /usr/share/keyrings/bramble-office.gpg), so
# every later release comes through Software Updater / apt upgrade with nothing to type. The
# repository is the GitHub release tagged "apt" (a flat repository, refreshed with each release by
# apt_publish.sh), the key is keynote-linux/tools/suite/deb/bramble-office.gpg (Bramble Apps' apt key,
# the same as Echoes Pro Studio's; its private half only in the APT_SIGNING_KEY secret). Run from the
# repository's root. (BRAMBLE_APT_URI points the repository elsewhere, for tests.)
set -eu
ver=$1; bins=$2; out=$3
here=$(cd "$(dirname "$0")" && pwd)
root=$(mktemp -d)/pkg
mkdir -p "$root/DEBIAN" "$root/usr/bin" "$root/usr/share/applications" "$root/usr/share/doc/bramble-office" \
  "$root/etc/apt/sources.list.d" "$root/usr/share/keyrings"

# id | Name | comment | categories | MIME types | icon pattern ({s} = size)
apps='keydeck|Keydeck|Presentations that open and save Apple Keynote files|Office;Presentation;|application/x-iwork-keynote-sffkey;application/vnd.apple.keynote;application/vnd.openxmlformats-officedocument.presentationml.presentation;|keynote-linux/crates/kn-app/data/icons/keydeck-{s}.png
values|Values|Spreadsheets that open and save Apple Numbers files|Office;Spreadsheet;|application/x-iwork-numbers-sffnumbers;application/vnd.apple.numbers;text/csv;application/vnd.openxmlformats-officedocument.spreadsheetml.sheet;|numbers-linux/crates/nm-app/data/icons/numdeck-{s}.png
letters|Letters|Word processing and page layout that open and save Apple Pages files|Office;WordProcessor;|application/x-iwork-pages-sffpages;application/vnd.apple.pages;application/vnd.openxmlformats-officedocument.wordprocessingml.document;application/rtf;text/markdown;text/plain;|pages-linux/crates/pg-app/data/icons/letters-{s}.png
bramble-notes|Bramble Notes|Notes, checklists and tables, with Apple Notes import and WebDAV sync|Office;||notes-linux/crates/nt-app/data/icons/notes-{s}.png'

echo "$apps" | while IFS='|' read -r id name comment cats mimes icon; do
  install -m755 "$bins/$id" "$root/usr/bin/$id"
  for s in 16 24 32 48 64 128 256 512; do
    f=$(echo "$icon" | sed "s/{s}/$s/")
    [ -f "$f" ] && install -D -m644 "$f" "$root/usr/share/icons/hicolor/${s}x$s/apps/$id.png"
  done
  cat > "$root/usr/share/applications/$id.desktop" <<DESK
[Desktop Entry]
Type=Application
Name=$name
Comment=$comment
Exec=$id %F
Icon=$id
Terminal=false
Categories=$cats
MimeType=$mimes
StartupWMClass=$id
DESK
done

# the repository and its key: updates through apt from then on
install -m644 "$here/deb/bramble-office.gpg" "$root/usr/share/keyrings/bramble-office.gpg"
cat > "$root/etc/apt/sources.list.d/bramble-office.sources" <<SRC
# Bramble Office (Keydeck, Values, Letters, Bramble Notes): updates from its GitHub releases.
# Added by the bramble-office package; purging the package (apt purge) removes it.
Types: deb
URIs: ${BRAMBLE_APT_URI:-https://github.com/bramble-apps/bramble-office/releases/download/apt/}
Suites: ./
Signed-By: /usr/share/keyrings/bramble-office.gpg
SRC
cp LICENSE "$root/usr/share/doc/bramble-office/copyright"

size=$(du -sk "$root" | cut -f1)
# the newest C library the programs ask for (2.35 when built on Ubuntu 22.04, as the release is):
# a build made on a newer system then can't install where it wouldn't start
glibc=$(objdump -T "$root"/usr/bin/* | grep -o 'GLIBC_[0-9.]*' | sed 's/GLIBC_//' | sort -uV | tail -1)
cat > "$root/DEBIAN/control" <<CTL
Package: bramble-office
Version: $ver
Architecture: amd64
Maintainer: Bramble Apps <180196315+StephanRD@users.noreply.github.com>
Installed-Size: $size
Section: editors
Priority: optional
Homepage: https://bramble-apps.github.io/
Depends: libc6 (>= $glibc), libgcc-s1, libxkbcommon0, libxkbcommon-x11-0, libwayland-client0, libwayland-cursor0, libwayland-egl1, libx11-6, libxcursor1, libxrandr2, libxi6, libvulkan1 | libegl1, libasound2t64 | libasound2
Recommends: mesa-vulkan-drivers | libegl-mesa0
Description: Office apps that open and save Apple iWork files
 Keydeck (presentations, Keynote files), Values (spreadsheets, Numbers files),
 Letters (word processing, Pages files) and Bramble Notes (notes with Apple
 Notes import and WebDAV sync). Installing this package also sets up the
 Bramble Office apt repository, so new versions arrive with system updates.
CTL
# (the repository entry is a conffile: an edit the person made to it survives upgrades)
echo /etc/apt/sources.list.d/bramble-office.sources > "$root/DEBIAN/conffiles"
dpkg-deb --root-owner-group --build -Zxz "$root" "$out"
