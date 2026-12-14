#!/bin/sh
# Build ReelCtrl for the phone here, then install it into the phone user's ~/.local
# (no root needed): binary, app-grid entry and icon.
#   PHONE=user@172.16.42.1 scripts/install-phone.sh
set -eu
cd "$(dirname "$0")/.."
PHONE="${PHONE:-user@172.16.42.1}"
SSH_OPTS="${SSH_OPTS:-}"
PROFILE="${PROFILE:-release}"
sh scripts/build-phone.sh --profile "$PROFILE"
tar -cf - -C target/aarch64-unknown-linux-musl/"$PROFILE" reelctrl -C "$PWD/data" com.vknxworks.ReelCtrl.desktop -C "$PWD/data/icons" com.vknxworks.ReelCtrl.png |
ssh $SSH_OPTS "$PHONE" 'set -e
  d=$(mktemp -d); tar -xf - -C "$d"
  mkdir -p ~/.local/bin ~/.local/share/applications ~/.local/share/icons/hicolor/256x256/apps
  # Swapped in with a rename: a running ReelCtrl keeps its old binary and is not stopped; the
  # new one is used from the next start.
  install -m 755 "$d/reelctrl" ~/.local/bin/.reelctrl.new && mv -f ~/.local/bin/.reelctrl.new ~/.local/bin/reelctrl
  sed "s#^Exec=reelctrl#Exec=$HOME/.local/bin/reelctrl#" "$d/com.vknxworks.ReelCtrl.desktop" > ~/.local/share/applications/com.vknxworks.ReelCtrl.desktop
  install -m 644 "$d/com.vknxworks.ReelCtrl.png" ~/.local/share/icons/hicolor/256x256/apps/
  rm -rf "$d"
  gtk4-update-icon-cache -q -t -f ~/.local/share/icons/hicolor 2>/dev/null || true
  update-desktop-database -q ~/.local/share/applications 2>/dev/null || true
  echo "installed: ~/.local/bin/reelctrl"'
