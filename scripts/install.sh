#!/bin/sh
set -eu

REPO=https://github.com/Outdatedcandy92/picoducky-emulator
RAW=https://raw.githubusercontent.com/Outdatedcandy92/picoducky-emulator/main/scripts
BIN_DIR="$HOME/.local/bin"
DEST="$BIN_DIR/picoducky-emu"
MARKER='# picoducky-emu PATH'

fail() { echo "$*" >&2; exit 1; }

OS=$(uname -s)
ARCH=$(uname -m)
case "$OS/$ARCH" in
    Darwin/arm64) TARGET=aarch64-apple-darwin ;;
    Darwin/x86_64) TARGET=x86_64-apple-darwin ;;
    Linux/x86_64) TARGET=x86_64-unknown-linux-gnu ;;
    Linux/aarch64|Linux/arm64) TARGET=aarch64-unknown-linux-gnu ;;
    *) fail "Unsupported platform: $OS/$ARCH. Native Windows users: use scripts/install.ps1." ;;
esac
command -v curl >/dev/null 2>&1 || fail "Install curl first."
if command -v sha256sum >/dev/null 2>&1; then
    hash() { sha256sum "$1"; }
elif command -v shasum >/dev/null 2>&1; then
    hash() { shasum -a 256 "$1"; }
else
    fail "Install sha256sum or shasum first."
fi
[ ! -L "$DEST" ] || fail "Refusing to replace symlink: $DEST"
[ ! -d "$DEST" ] || fail "A directory exists at $DEST"

WORK=$(mktemp -d "${TMPDIR:-/tmp}/picoducky-install.XXXXXX")
STAGED=
cleanup() {
    [ -z "$STAGED" ] || rm -f "$STAGED"
    rm -rf "$WORK"
}
trap cleanup EXIT
trap 'exit 130' INT
trap 'exit 143' TERM
download() { curl --fail --location --silent --show-error --proto '=https' --output "$2" "$1"; }

# Resolve "latest" once so a concurrent release cannot mix binaries and checksums.
LATEST=$(curl --fail --location --silent --show-error --proto '=https' \
    --output /dev/null --write-out '%{url_effective}' "$REPO/releases/latest")
case "$LATEST" in
    "$REPO"/releases/tag/v*) TAG=${LATEST##*/} ;;
    *) fail "No published release found at $REPO/releases/latest" ;;
esac
ASSET="picoducky-emu-$TARGET"
URL="$REPO/releases/download/$TAG/$ASSET"
echo "Downloading $TAG for $TARGET"
download "$URL.sha256" "$WORK/checksum"
download "$URL" "$WORK/$ASSET"
EXPECTED=$(awk 'NR == 1 {print $1}' "$WORK/checksum")
printf '%s\n' "$EXPECTED" | grep -Eq '^[0-9a-fA-F]{64}$' || fail "Invalid SHA-256 checksum."
ACTUAL=$(hash "$WORK/$ASSET")
ACTUAL=${ACTUAL%% *}
[ "$EXPECTED" = "$ACTUAL" ] || fail "SHA-256 mismatch; nothing installed."

if [ "$OS" = Darwin ]; then
    codesign --verify --strict "$WORK/$ASSET"
    if [ ! -x /Applications/usbip.app/Contents/MacOS/usbip-macos ] \
        && [ ! -x "$HOME/Applications/usbip.app/Contents/MacOS/usbip-macos" ]; then
        echo "Installing the upstream-signed USB/IP client into ~/Applications (no sudo)."
        download "$RAW/install-usbip-macos.sh" "$WORK/install-usbip-macos.sh"
        sh "$WORK/install-usbip-macos.sh"
    fi
fi

mkdir -p "$BIN_DIR"
STAGED=$(mktemp "$BIN_DIR/.picoducky-emu.XXXXXX")
cp "$WORK/$ASSET" "$STAGED"
chmod 755 "$STAGED"
mv -f "$STAGED" "$DEST"
STAGED=
echo "Installed $DEST"

case ":$PATH:" in
    *":$BIN_DIR:"*) echo "Start it with: picoducky-emu" ;;
    *)
        SHELL_NAME=${SHELL##*/}
        case "$SHELL_NAME" in
            zsh) PROFILE="${ZDOTDIR:-$HOME}/.zshrc" ;;
            bash) if [ "$OS" = Darwin ]; then PROFILE="$HOME/.bash_profile"; else PROFILE="$HOME/.bashrc"; fi ;;
            fish) PROFILE="$HOME/.config/fish/conf.d/picoducky-emu.fish" ;;
            *) PROFILE="$HOME/.profile" ;;
        esac
        if [ ! -f "$PROFILE" ] || ! grep -qF "$MARKER" "$PROFILE"; then
            mkdir -p "$(dirname "$PROFILE")"
            if [ "$SHELL_NAME" = fish ]; then
                printf 'fish_add_path -g "$HOME/.local/bin" %s\n' "$MARKER" >> "$PROFILE"
            else
                printf 'case ":$PATH:" in *":$HOME/.local/bin:"*) ;; *) export PATH="$HOME/.local/bin:$PATH" ;; esac %s\n' \
                    "$MARKER" >> "$PROFILE"
            fi
            echo "Added ~/.local/bin to PATH in $PROFILE"
        fi
        echo "Open a new terminal and run: picoducky-emu"
        echo "Or, in this terminal: export PATH=\"\$HOME/.local/bin:\$PATH\" && picoducky-emu"
        ;;
esac
if [ "$OS" = Linux ]; then
    echo "Runtime: glibc 2.35+, OpenGL, Wayland/X11 and libudev; USB needs vhci-hcd and sudo."
fi
