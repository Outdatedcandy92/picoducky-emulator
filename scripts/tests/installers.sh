#!/bin/sh
set -eu

ROOT=$(CDPATH= cd "$(dirname "$0")/../.." && pwd)
WORK=$(mktemp -d "${TMPDIR:-/tmp}/picoducky-test.XXXXXX")
trap 'rm -rf "$WORK"' EXIT
trap 'exit 130' INT
trap 'exit 143' TERM
export HOME="$WORK/home with spaces"
export MOCK_LOG="$WORK/downloads" MOCK_PAYLOAD="$WORK/payload"
export MOCK_OS=Linux MOCK_ARCH=x86_64 MOCK_MODE=ok SHELL=/bin/sh
unset ZDOTDIR
mkdir -p "$WORK/bin" "$HOME"
printf 'fake emulator\n' > "$MOCK_PAYLOAD"

cat > "$WORK/bin/uname" <<'MOCK'
#!/bin/sh
case "$1" in -s) echo "$MOCK_OS" ;; -m) echo "$MOCK_ARCH" ;; *) exit 1 ;; esac
MOCK
cat > "$WORK/bin/codesign" <<'MOCK'
#!/bin/sh
[ "$*" = "--verify --strict $3" ] || exit 1
[ "$MOCK_MODE" != bad-signature ]
MOCK
cat > "$WORK/bin/curl" <<'MOCK'
#!/bin/sh
set -eu
output=
while [ "$#" -gt 0 ]; do
    case "$1" in
        --output|--write-out|--proto) option=$1; shift; [ "$option" != --output ] || output=$1 ;;
        --fail|--location|--silent|--show-error) ;;
        https://*) url=$1 ;;
        *) exit 2 ;;
    esac
    shift
done
echo "$url" >> "$MOCK_LOG"
[ "$MOCK_MODE" != download-failure ] || exit 22
case "$url" in
    */releases/latest)
        if [ "$MOCK_MODE" = no-release ]; then
            echo https://github.com/Outdatedcandy92/picoducky-emulator/releases
        else
            echo https://github.com/Outdatedcandy92/picoducky-emulator/releases/tag/v0.2.0
        fi ;;
    */releases/download/v0.2.0/*.sha256)
        if [ "$MOCK_MODE" = invalid-checksum ]; then
            echo invalid > "$output"
        else
            shasum -a 256 "$MOCK_PAYLOAD" > "$output"
        fi ;;
    */releases/download/v0.2.0/picoducky-emu-*)
        if [ "$MOCK_MODE" = corrupt ]; then echo corrupt > "$output"
        else cp "$MOCK_PAYLOAD" "$output"; fi ;;
    */main/scripts/install-usbip-macos.sh)
        cat > "$output" <<'HELPER'
#!/bin/sh
mkdir -p "$HOME/Applications/usbip.app/Contents/MacOS"
touch "$HOME/Applications/usbip.app/Contents/MacOS/usbip-macos"
chmod 755 "$HOME/Applications/usbip.app/Contents/MacOS/usbip-macos"
HELPER
        ;;
    *) exit 3 ;;
esac
MOCK
chmod +x "$WORK/bin/"*
BASE_PATH="$WORK/bin:$PATH"
BIN_DIR="$HOME/.local/bin"
DEST="$BIN_DIR/picoducky-emu"
MARKER='# picoducky-emu PATH'
export PATH="$BIN_DIR:$BASE_PATH"
count=0
pass() { count=$((count + 1)); echo "ok $count - $*"; }
install_ok() {
    sh < "$ROOT/scripts/install.sh" > "$WORK/output" 2>&1 || { cat "$WORK/output"; exit 1; }
    [ -x "$DEST" ]
    cmp "$MOCK_PAYLOAD" "$DEST"
}
install_fails() {
    if sh < "$ROOT/scripts/install.sh" > "$WORK/output" 2>&1; then
        echo "Expected installation to fail: $MOCK_MODE/$MOCK_OS/$MOCK_ARCH" >&2
        exit 1
    fi
    cmp "$MOCK_PAYLOAD" "$DEST"
}
no_profiles() {
    for f in .zshrc .bashrc .bash_profile .profile .config/fish/conf.d/picoducky-emu.fish; do
        [ ! -e "$HOME/$f" ] || { echo "Unexpected $f" >&2; exit 1; }
    done
}

for platform in Linux/x86_64 Linux/aarch64 Darwin/arm64 Darwin/x86_64; do
    MOCK_OS=${platform%/*}; MOCK_ARCH=${platform#*/}
    install_ok
    case "$platform" in
        Linux/x86_64) target=x86_64-unknown-linux-gnu ;;
        Linux/aarch64) target=aarch64-unknown-linux-gnu ;;
        Darwin/arm64) target=aarch64-apple-darwin ;;
        Darwin/x86_64) target=x86_64-apple-darwin ;;
    esac
    grep -q "/releases/download/v0.2.0/picoducky-emu-$target$" "$MOCK_LOG"
    pass "install $platform through piped stdin"
done
install_ok
pass "reinstall replaces only the executable"
no_profiles
pass "no profile edit when ~/.local/bin is already on PATH"

MOCK_OS=Linux; MOCK_ARCH=x86_64
for MOCK_MODE in corrupt invalid-checksum download-failure no-release; do
    install_fails
    pass "$MOCK_MODE preserves the installed executable"
done
MOCK_OS=Darwin; MOCK_ARCH=arm64; MOCK_MODE=bad-signature
install_fails
pass "invalid macOS signature is rejected"
MOCK_MODE=ok; MOCK_ARCH=unsupported
install_fails
pass "unsupported architecture is rejected"
MOCK_OS=FreeBSD; MOCK_ARCH=x86_64
install_fails
pass "unsupported OS is rejected"

MOCK_OS=Linux; MOCK_ARCH=x86_64
mv "$DEST" "$WORK/original"
ln -s "$WORK/original" "$DEST"
if sh "$ROOT/scripts/install.sh" > "$WORK/output" 2>&1; then exit 1; fi
rm "$DEST"
mv "$WORK/original" "$DEST"
pass "installer refuses an existing symlink"

export PATH="$BASE_PATH"
for entry in "zsh Darwin arm64 .zshrc" "zsh Linux x86_64 .zshrc" "bash Darwin arm64 .bash_profile" \
    "bash Linux x86_64 .bashrc" "sh Linux x86_64 .profile"; do
    set -- $entry
    SHELL="/bin/$1"; MOCK_OS=$2; MOCK_ARCH=$3; profile="$HOME/$4"
    printf '# existing line\n' > "$profile"
    install_ok
    install_ok
    [ "$(grep -cF "$MARKER" "$profile")" -eq 1 ]
    grep -q '^# existing line$' "$profile"
    pass "$1 on $2 adds one PATH line to $4"
done
SHELL=/usr/bin/fish
install_ok
grep -q 'fish_add_path -g "$HOME/.local/bin"' "$HOME/.config/fish/conf.d/picoducky-emu.fish"
pass "fish gets a conf.d PATH file"
SHELL=/bin/sh

found=$(env -i HOME="$HOME" PATH=/usr/bin:/bin sh -c '. "$HOME/.profile"; . "$HOME/.profile"; command -v picoducky-emu; echo "$PATH"')
[ "$(printf '%s\n' "$found" | sed -n 1p)" = "$DEST" ]
[ "$(printf '%s\n' "$found" | sed -n 2p | tr ':' '\n' | grep -cxF "$BIN_DIR")" -eq 1 ]
pass "profile line puts picoducky-emu on PATH once, even when sourced twice"

printf "other line $MARKER\n" > "$WORK/linked-profile"
mv "$HOME/.bash_profile" "$WORK/saved-bash-profile"
ln -s "$WORK/linked-profile" "$HOME/.bash_profile"
mkdir -p "$HOME/.picoducky-emu"
printf 'saved flash\n' > "$HOME/.picoducky-emu/flash.bin"
printf 'other tool\n' > "$BIN_DIR/other-tool"
chmod 600 "$HOME/.zshrc"
sh < "$ROOT/scripts/uninstall.sh" > "$WORK/output"
[ ! -e "$DEST" ]
[ -f "$HOME/.picoducky-emu/flash.bin" ]
[ -f "$BIN_DIR/other-tool" ]
pass "uninstall preserves saved flash and neighboring files"
for f in .zshrc .bashrc .profile; do
    ! grep -qF "$MARKER" "$HOME/$f"
    grep -q '^# existing line$' "$HOME/$f"
done
[ ! -e "$HOME/.config/fish/conf.d/picoducky-emu.fish" ]
[ "$(ls -l "$HOME/.zshrc" | cut -c1-10)" = "-rw-------" ]
pass "uninstall removes only the managed PATH lines and keeps profile permissions"
grep -qF "$MARKER" "$WORK/linked-profile"
pass "uninstall leaves symlinked profiles untouched"
sh < "$ROOT/scripts/uninstall.sh" > "$WORK/output"
pass "uninstall is repeatable"
mkdir "$DEST"
if sh "$ROOT/scripts/uninstall.sh" > "$WORK/output" 2>&1; then exit 1; fi
[ -d "$DEST" ]
pass "uninstaller refuses a directory"
echo "$count installer checks passed"
