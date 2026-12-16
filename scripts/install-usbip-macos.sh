#!/bin/sh
# Install the signed, notarized usbip.app client for macOS.
set -eu

VERSION=0.1.0
SHA256=fec0e423f11ad567398aa45da4ded1d7c2e531c569e5db7f8affc2e91d19aaf1
TEAM_ID=DXEF6FH82Q
URL="https://github.com/karstx/usbip-macos/releases/download/v${VERSION}/usbip-${VERSION}.dmg"
DEST_DIR="${1:-$HOME/Applications}"
DEST="$DEST_DIR/usbip.app"

[ "$(uname -s)" = Darwin ] || { echo "This installer is for macOS." >&2; exit 1; }
if [ -e "$DEST" ]; then
    echo "$DEST already exists; remove it first to reinstall." >&2
    exit 1
fi

WORK="$(mktemp -d "${TMPDIR:-/tmp}/usbip-install.XXXXXX")"
MOUNT="$WORK/mount"
cleanup() {
    [ -d "$MOUNT/usbip.app" ] && /usr/bin/hdiutil detach -quiet "$MOUNT" || true
    rm -rf "$WORK"
}
trap cleanup EXIT INT TERM

echo "Downloading usbip $VERSION"
/usr/bin/curl --fail --location --silent --show-error --output "$WORK/usbip.dmg" "$URL"
echo "$SHA256  $WORK/usbip.dmg" | /usr/bin/shasum -a 256 -c -

mkdir "$MOUNT"
/usr/bin/hdiutil attach -readonly -nobrowse -noautoopen -mountpoint "$MOUNT" -quiet "$WORK/usbip.dmg"
APP="$MOUNT/usbip.app"
/usr/bin/codesign --verify --deep --strict \
    -R="anchor apple generic and certificate leaf[subject.OU] = \"$TEAM_ID\"" "$APP"
/usr/sbin/spctl --assess --type execute "$APP"
/usr/bin/codesign -d --entitlements - "$APP" 2>/dev/null \
    | /usr/bin/grep -q com.apple.developer.usb.host-controller-interface \
    || { echo "usbip.app lacks the USB host-controller entitlement." >&2; exit 1; }

mkdir -p "$DEST_DIR"
/usr/bin/ditto "$APP" "$DEST"
/usr/bin/codesign --verify --deep --strict "$DEST"
echo "Installed $DEST"
