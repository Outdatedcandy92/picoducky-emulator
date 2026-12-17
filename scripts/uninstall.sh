#!/bin/sh
set -eu

DEST="$HOME/.local/bin/picoducky-emu"
MARKER='# picoducky-emu PATH'
[ ! -d "$DEST" ] || { echo "Refusing to remove directory: $DEST" >&2; exit 1; }
rm -f "$DEST"
echo "Removed $DEST (if installed)."

for profile in "${ZDOTDIR:-$HOME}/.zshrc" "$HOME/.bashrc" "$HOME/.bash_profile" "$HOME/.profile"; do
    [ -f "$profile" ] && grep -qF "$MARKER" "$profile" || continue
    if [ -L "$profile" ]; then
        echo "$profile is a symlink; remove the line ending in '$MARKER' yourself."
        continue
    fi
    tmp="$profile.picoducky-tmp"
    cp -p "$profile" "$tmp"
    grep -vF "$MARKER" "$profile" > "$tmp" || true
    mv -f "$tmp" "$profile"
    echo "Removed the PATH line from $profile"
done
FISH_CONF="$HOME/.config/fish/conf.d/picoducky-emu.fish"
if [ -f "$FISH_CONF" ]; then
    rm -f "$FISH_CONF"
    echo "Removed $FISH_CONF"
fi

echo "Saved firmware and files remain in $HOME/.picoducky-emu."
echo "USB/IP dependencies were left unchanged."
