#!/bin/sh
# Build OpenDM from this checkout and install it into /Applications.
set -eu
cd "$(dirname "$0")/.."

./scripts/bundle-macos.sh

dest=/Applications/OpenDM.app
# Quit any running copy (from here or from /Applications) before replacing it.
pkill -x OpenDM 2>/dev/null || true
rm -rf "$dest"
cp -R target/OpenDM.app "$dest"
open "$dest"
echo "Installed and started $dest"
