#!/usr/bin/env bash
# Stages the locally licensed Studio Feixen Standard cut into assets/fonts when it is
# available. The files are proprietary and stay untracked; builds without them fall back to
# the bundled Geist faces, as the Rust original does.
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
DEST="$ROOT_DIR/assets/fonts"
mkdir -p "$DEST"

if [[ -f "$DEST/FeixenStandard-Regular.ttf" && -f "$DEST/FeixenStandard-Bold.ttf" ]]; then
    exit 0
fi

CANDIDATES=(
    "$ROOT_DIR/../../config/personal/custom-fonts/release/standard/ttf"
    "$HOME/Home/config/personal/custom-fonts/release/standard/ttf"
    "/home/boxd/CloudHome/config/personal/custom-fonts/release/standard/ttf"
)

for dir in "${CANDIDATES[@]}"; do
    if [[ -f "$dir/FeixenStandard-Regular.ttf" && -f "$dir/FeixenStandard-Bold.ttf" ]]; then
        cp "$dir/FeixenStandard-Regular.ttf" "$DEST/FeixenStandard-Regular.ttf"
        cp "$dir/FeixenStandard-Bold.ttf" "$DEST/FeixenStandard-Bold.ttf"
        echo "==> Staged Studio Feixen Standard (local proprietary fonts)"
        exit 0
    fi
done

echo "==> Studio Feixen Standard is not available; using Geist for the interface"
