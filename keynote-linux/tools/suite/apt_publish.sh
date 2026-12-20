#!/bin/sh
# The apt repository for a release: apt_publish.sh <tag>   (run from the repository's root, in CI)
#
# Takes the four programs from the release's AppImages (built on Ubuntu 22.04, so they run on it and
# newer), makes the .deb (deb.sh), signs its index (apt_repo.sh) and puts both on the release tagged
# "apt", replacing the last version's: the address in /etc/apt/sources.list.d/bramble-office.sources
# never changes, whatever the version. Needs GH_TOKEN and APT_SIGNING_KEY.
set -eu
tag=$1
here=$(cd "$(dirname "$0")" && pwd)
# (Debian's order: 0.7.0~beta comes before 0.7.0)
ver=$(echo "${tag#v}" | sed 's/-/~/')
work=$(mktemp -d)
mkdir -p "$work/bin" "$work/repo"
for a in Keydeck:keydeck Values:values Letters:letters Bramble-Notes:bramble-notes; do
  file=${a%%:*}-x86_64.AppImage; id=${a#*:}
  gh release download "$tag" -p "$file" -D "$work"
  chmod +x "$work/$file"
  (cd "$work" && "./$file" --appimage-extract "usr/bin/$id" >/dev/null && mv "squashfs-root/usr/bin/$id" bin/ && rm -rf squashfs-root "$file")
done
# (GitHub renames a file with "~" in it: the file's name keeps to letters, digits, dots and dashes)
"$here/deb.sh" "$ver" "$work/bin" "$work/repo/bramble-office_$(echo "$ver" | tr '~' '.')_amd64.deb"
"$here/apt_repo.sh" "$work/repo"
"$here/apt_release.sh" "$work/repo" "Bramble Office"
rm -rf "$work"
