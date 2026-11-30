#!/bin/sh
# Build a .deb with the tray app and the opendm command into target/.
# Needs: libwebkit2gtk-4.1-dev libgtk-3-dev libayatana-appindicator3-dev
#        librsvg2-dev libxdo-dev dpkg-dev
set -eu
cd "$(dirname "$0")/.."

cargo build --release --locked -p opendm-app --features custom-protocol
cargo build --release --locked -p opendm-cli
version=$(cargo metadata --no-deps --format-version 1 | sed -n 's/.*"name":"opendm-app","version":"\([^"]*\)".*/\1/p')
arch=$(dpkg --print-architecture)
target=${CARGO_TARGET_DIR:-target}

root=$(mktemp -d)/opendm_${version}_${arch}
install -Dm755 "$target/release/opendm-app" "$root/usr/bin/opendm-app"
install -Dm755 "$target/release/opendm" "$root/usr/bin/opendm"
install -Dm644 packaging/linux/org.opendm.app.desktop "$root/usr/share/applications/org.opendm.app.desktop"
install -Dm644 app/icons/icon.png "$root/usr/share/icons/hicolor/512x512/apps/opendm.png"
install -Dm644 packaging/linux/60-opendm-i2c.rules "$root/usr/lib/udev/rules.d/60-opendm-i2c.rules"
mkdir -p "$root/usr/lib/modules-load.d" "$root/DEBIAN"
echo i2c-dev > "$root/usr/lib/modules-load.d/opendm.conf"

cat > "$root/DEBIAN/control" <<CONTROL
Package: opendm
Version: ${version}
Architecture: ${arch}
Maintainer: OpenDM contributors <noreply@opendm.invalid>
Section: utils
Priority: optional
Homepage: https://github.com/wesrog/opendm
Depends: libwebkit2gtk-4.1-0, libgtk-3-0, libayatana-appindicator3-1, libxdo3
Description: Open-source monitor manager over DDC/CI
 Tray app and command-line tool to control external monitors: brightness,
 contrast, volume, input switching, built-in KVM and PiP/PbP.
CONTROL

cat > "$root/DEBIAN/postinst" <<'POSTINST'
#!/bin/sh
set -e
# Make monitors reachable right away, without a reboot.
modprobe i2c-dev 2>/dev/null || true
udevadm control --reload 2>/dev/null || true
udevadm trigger --subsystem-match=i2c-dev 2>/dev/null || true
POSTINST
chmod 755 "$root/DEBIAN/postinst"

out="$target/opendm_${version}_${arch}.deb"
dpkg-deb --build --root-owner-group "$root" "$out" >/dev/null
echo "Built $out"
