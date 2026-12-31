#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
APP_BUNDLE="$ROOT_DIR/dist/SingSwitch.app"
BIN_DIR="$ROOT_DIR/target"

if [[ "$(uname -s)" != "Darwin" ]]; then
    echo "error: bundle-macos.sh must run on macOS" >&2
    exit 1
fi

for bin in singswitch-app singswitch; do
    if [[ ! -x "$BIN_DIR/$bin" ]]; then
        echo "error: missing $BIN_DIR/$bin; run 'make build' first" >&2
        exit 1
    fi
done

rm -rf "$APP_BUNDLE"
mkdir -p \
    "$APP_BUNDLE/Contents/MacOS" \
    "$APP_BUNDLE/Contents/Resources/fonts"

cp "$BIN_DIR/singswitch-app" "$APP_BUNDLE/Contents/MacOS/singswitch-app"
cp "$BIN_DIR/singswitch" "$APP_BUNDLE/Contents/MacOS/singswitch"
chmod 755 "$APP_BUNDLE/Contents/MacOS/singswitch-app" "$APP_BUNDLE/Contents/MacOS/singswitch"

cp "$ROOT_DIR/resources/macos/Info.plist" "$APP_BUNDLE/Contents/Info.plist"
cp "$ROOT_DIR/assets/icons/app.icns" "$APP_BUNDLE/Contents/Resources/AppIcon.icns"
cp "$ROOT_DIR/assets/icons/tray/LICENSE" "$APP_BUNDLE/Contents/Resources/tabler-license.txt"
cp "$ROOT_DIR/assets/icons/LICENSE-LUCIDE" "$APP_BUNDLE/Contents/Resources/lucide-license.txt"
cp "$ROOT_DIR"/assets/fonts/*.ttf "$APP_BUNDLE/Contents/Resources/fonts/"
cp "$ROOT_DIR/assets/fonts/README.md" "$APP_BUNDLE/Contents/Resources/fonts/README.md"

echo "==> Bundling the managed sing-box binary..."
"$ROOT_DIR/scripts/fetch-sing-box.sh" darwin-arm64 "$APP_BUNDLE/Contents/Resources"

echo "APPL????" > "$APP_BUNDLE/Contents/PkgInfo"

if command -v codesign >/dev/null 2>&1; then
    # A failed ad-hoc signature leaves an app that macOS refuses to launch, so
    # this must fail the build rather than print a success line over it.
    codesign --force --deep --sign - "$APP_BUNDLE"
    codesign --verify --deep --strict "$APP_BUNDLE"
fi

echo "Built bundle: $APP_BUNDLE"
