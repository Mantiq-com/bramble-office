#!/bin/sh
# Puts a signed flat apt repository (a folder from apt_repo.sh) on the release tagged "apt":
# apt_release.sh <folder> <product name>. The new .deb goes up first, then the index that names it,
# then the last version's .deb comes off, so apt never sees an index naming a file that isn't there.
set -eu
dir=$1; name=$2
if ! gh release view apt >/dev/null 2>&1; then
  gh release create apt --prerelease --title "$name apt repository" --notes "The apt repository for $name on Debian and Ubuntu: installing the .deb from a release sets it up, and new versions then come with system updates. Nothing to download here by hand."
fi
old=$(gh release view apt --json assets --jq '.assets[].name')
gh release upload apt "$dir"/*.deb --clobber
gh release upload apt "$dir/Packages" "$dir/Packages.gz" "$dir/Release" "$dir/InRelease" "$dir/Release.gpg" --clobber
for f in $old; do
  [ -e "$dir/$f" ] || gh release delete-asset apt "$f" --yes
done
