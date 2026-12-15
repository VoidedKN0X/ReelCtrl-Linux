#!/bin/sh
# Builds the phone release tarball: ReelCtrl-Linux-<version>-aarch64-alpine.tar.gz
# (reelctrl, icon, desktop entry, install.sh).
set -eu
cd "$(dirname "$0")/.."
V=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
sh scripts/build-phone.sh --release
R=target/release-pkg/ReelCtrl-Linux-$V-aarch64-alpine
rm -rf "$R"; mkdir -p "$R"
cp target/aarch64-unknown-linux-musl/release/reelctrl "$R/"
cp data/com.vknxworks.ReelCtrl.desktop data/com.vknxworks.ReelCtrl.metainfo.xml data/icons/com.vknxworks.ReelCtrl.png LICENSE "$R/"
cat > "$R/install.sh" <<'INST'
#!/bin/sh
# Installs ReelCtrl for the current user (no root). Run on the phone:  sh install.sh
# Needs GTK, libadwaita, the keyring and GStreamer with its codecs:
#   sudo apk add gtk4.0 libadwaita gnome-keyring gst-plugins-base gst-plugins-good gst-plugins-bad gst-plugins-ugly gst-libav gst-plugins-rs-gtk4
# Optional: gvfs-smb, gvfs-dav, gvfs-nfs (network shares), fprintd (fingerprint unlock).
set -eu
cd "$(dirname "$0")"
mkdir -p ~/.local/bin ~/.local/share/applications ~/.local/share/icons/hicolor/256x256/apps
# Swapped in with a rename: a ReelCtrl that is running keeps playing; the new one is used from its next start.
install -m 755 reelctrl ~/.local/bin/.reelctrl.new && mv -f ~/.local/bin/.reelctrl.new ~/.local/bin/reelctrl
sed "s#^Exec=reelctrl#Exec=$HOME/.local/bin/reelctrl#" com.vknxworks.ReelCtrl.desktop > ~/.local/share/applications/com.vknxworks.ReelCtrl.desktop
install -m 644 com.vknxworks.ReelCtrl.png ~/.local/share/icons/hicolor/256x256/apps/
update-desktop-database -q ~/.local/share/applications 2>/dev/null || true
gtk4-update-icon-cache -q -t -f ~/.local/share/icons/hicolor 2>/dev/null || true
echo "ReelCtrl installed. Open it from the app grid; Settings > Default apps makes it open your videos and music."
INST
chmod +x "$R/install.sh"
tar -czf "$R.tar.gz" -C target/release-pkg "$(basename "$R")"
sha256sum "$R.tar.gz" | sed 's# .*/#  #' > "$R.tar.gz.sha256"
echo "$R.tar.gz"
