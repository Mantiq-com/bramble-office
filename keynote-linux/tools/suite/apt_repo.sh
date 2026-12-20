#!/bin/sh
# The apt repository for one release: apt_repo.sh <folder with the .deb>
# Writes Packages, Packages.gz, Release and the signed InRelease and Release.gpg beside the .deb, to
# be published on the "apt" release (apt_publish.sh). apt reads them from
# https://github.com/bramble-apps/bramble-office/releases/download/apt/ (a flat repository:
# "Suites: ./"). Signs with the key in $APT_SIGNING_KEY (an armoured private key; a repository secret).
set -eu
cd "$1"
rm -f Release InRelease Release.gpg
# (Filename without "./": apt adds it to the URI as it is)
apt-ftparchive packages . | sed "s#^Filename: \./#Filename: #" > Packages
gzip -9kf Packages
apt-ftparchive -o APT::FTPArchive::Release::Origin="Bramble Apps" -o APT::FTPArchive::Release::Label="Bramble Office" \
  -o APT::FTPArchive::Release::Suite=stable -o APT::FTPArchive::Release::Architectures=amd64 release . > ../Release.$$
# (written beside the folder first: in it, the half-made file would list itself)
mv ../Release.$$ Release
export GNUPGHOME="$(mktemp -d)"
printf '%s\n' "$APT_SIGNING_KEY" | gpg --batch --import
gpg --batch --yes --clearsign -o InRelease Release
gpg --batch --yes --armor --detach-sign -o Release.gpg Release
rm -rf "$GNUPGHOME"
