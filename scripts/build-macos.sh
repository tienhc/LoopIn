#!/usr/bin/env bash
set -euo pipefail

if [[ "$(uname -s)" != "Darwin" ]]; then
  echo "Error: scripts/build-macos.sh must run on macOS (Darwin)." >&2
  exit 1
fi

TARGET="${1:-aarch64-apple-darwin}"
case "$TARGET" in
  aarch64-apple-darwin|x86_64-apple-darwin|universal-apple-darwin) ;;
  *)
    echo "Error: unsupported macOS target '$TARGET'. Expected aarch64-apple-darwin, x86_64-apple-darwin, or universal-apple-darwin." >&2
    exit 1
    ;;
esac

for tool in node npm cargo rustup; do
  if ! command -v "$tool" >/dev/null 2>&1; then
    echo "Error: required tool '$tool' was not found in PATH." >&2
    exit 1
  fi
done

ensure_target() {
  local t="$1"
  if ! rustup target list --installed | grep -qx "$t"; then
    echo "Installing Rust target $t..."
    rustup target add "$t"
  fi
}

if [[ "$TARGET" == "universal-apple-darwin" ]]; then
  ensure_target "aarch64-apple-darwin"
  ensure_target "x86_64-apple-darwin"
else
  ensure_target "$TARGET"
fi

if [[ -z "${GOOGLE_CLIENT_ID:-}" || -z "${GOOGLE_CLIENT_SECRET:-}" ]]; then
  echo "Warning: GOOGLE_CLIENT_ID or GOOGLE_CLIENT_SECRET is unset; Google sign-in and Drive sync will be disabled in the built .dmg." >&2
fi

export MACOSX_DEPLOYMENT_TARGET="14.2"

REPO_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$REPO_ROOT"

npx --no-install tsc --noEmit
npm test
(cd src-tauri && cargo test --lib)
npx --no-install tauri build --target "$TARGET" --bundles app,dmg

DMG_DIR="src-tauri/target/${TARGET}/release/bundle/dmg"
if [[ -d "$DMG_DIR" ]]; then
  find "$DMG_DIR" -maxdepth 1 -name "*.dmg" -print0 | while IFS= read -r -d '' dmg; do
    size_bytes="$(stat -f%z "$dmg" 2>/dev/null || wc -c < "$dmg")"
    echo "DMG: $dmg ($size_bytes bytes)"
  done
fi
