#!/usr/bin/env bash
# Packs the release binary, the helper extension, icons and the desktop file into capio_<version>_amd64.deb.
# Runs inside the build image (see ../build.sh deb). Usage: make-deb.sh <path to capio binary>
set -euo pipefail
bin="$1"
cd "$(dirname "$0")/.."
version="$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)"
# dpkg sorts "0.9.1-beta.1" after "0.9.1"; with "~" a beta comes before its release, so the release is an update.
deb_version="${version/-/\~}"
root="$(mktemp -d)"; trap 'rm -rf "$root"' EXIT; chmod 755 "$root"
umask 022
install -Dm755 "$bin" "$root/usr/bin/capio"
install -Dm644 packaging/net.solutionmax.capio.desktop "$root/usr/share/applications/net.solutionmax.capio.desktop"
# The Mac app's own icon, drawn by capio-makeicon (Sources/CapioCore/Icon.swift), so both look exactly the same.
for n in 16 32 64 128 256 512; do
  install -Dm644 "packaging/icons/png/capio-$n.png" "$root/usr/share/icons/hicolor/${n}x${n}/apps/net.solutionmax.capio.png"
done
install -Dm755 packaging/install-update "$root/usr/lib/capio/install-update"
install -Dm644 packaging/update-key.pem "$root/usr/share/capio/update-key.pem"
install -Dm644 packaging/net.solutionmax.capio.install-update.policy "$root/usr/share/polkit-1/actions/net.solutionmax.capio.install-update.policy"
install -Dm644 packaging/icons/net.solutionmax.capio-symbolic.svg "$root/usr/share/icons/hicolor/symbolic/apps/net.solutionmax.capio-symbolic.svg"
ext="$root/usr/share/gnome-shell/extensions/capio@solutionmax.net"
install -Dm644 helper/capio@solutionmax.net/metadata.json "$ext/metadata.json"
install -Dm644 helper/capio@solutionmax.net/extension.js "$ext/extension.js"
install -Dm644 helper/capio@solutionmax.net/icons/capio-symbolic.svg "$ext/icons/capio-symbolic.svg"
sed -i "s/\"version-name\": \"[^\"]*\"/\"version-name\": \"$version\"/" "$ext/metadata.json"
size="$(du -sk --apparent-size "$root/usr" | cut -f1)"
mkdir -p "$root/DEBIAN"
cat > "$root/DEBIAN/control" <<CTL
Package: capio
Version: $deb_version
Architecture: amd64
Maintainer: SolutionMAX
Homepage: https://github.com/Solutionmax/capio
Section: graphics
Priority: optional
Installed-Size: $size
Depends: libgtk-4-1 (>= 4.14), libgstreamer1.0-0 (>= 1.24), libgstreamer-plugins-base1.0-0, gstreamer1.0-pipewire, gstreamer1.0-plugins-base, gstreamer1.0-plugins-good, gstreamer1.0-plugins-bad, gstreamer1.0-plugins-ugly, gstreamer1.0-libav, pipewire, xdg-desktop-portal, xdg-desktop-portal-gnome | xdg-desktop-portal-backend, libsecret-tools, tesseract-ocr, tesseract-ocr-eng, pulseaudio-utils, ffmpeg, sound-theme-freedesktop, libgtk-4-media-gstreamer | libgtk-4-1 (>= 4.18), pkexec, openssl, libc6 (>= 2.39)
Recommends: tesseract-ocr-nld, gnome-shell (>= 46), gnome-shell-extension-appindicator
Description: Screenshots, screencasts and GIFs, with links through your own Amfora
 Capio takes screenshots, screencasts and GIFs, lets you draw on them, keeps them
 on this computer and makes a link through your own Amfora when you want to share.
 Includes the Capio helper for the GNOME top bar.
CTL
cat > "$root/DEBIAN/postinst" <<'POST'
#!/bin/sh
set -e
if [ "$1" = "configure" ]; then
  command -v gtk-update-icon-cache >/dev/null && gtk-update-icon-cache -q -t /usr/share/icons/hicolor || true
  command -v update-desktop-database >/dev/null && update-desktop-database -q /usr/share/applications || true
fi
POST
chmod 755 "$root/DEBIAN/postinst"
out="capio_${version}_amd64.deb"
dpkg-deb --root-owner-group -Zxz --build "$root" "$out" >/dev/null
echo "built $out ($(stat -c %s "$out") bytes)"
