#!/usr/bin/env bash
# Build "PdfCraft Forms" for this Mac and put it on a disk image: PdfCraft-Forms.dmg in this folder.
#
# PdfCraft Forms is PdfCraft with the field format bar (font, size, colour, alignment, move and
# resize of form fields while filling them in). It has its own name, bundle id and blue icon, so it
# installs next to PdfCraft and does not replace it.
#
# Usage, in Terminal, from this folder:   bash build-mac.sh
# Another processor: bash build-mac.sh x86_64   (Intel)   or   bash build-mac.sh aarch64   (Apple silicon)
#
# Needs: the Xcode Command Line Tools and Rust. The script offers to install both when missing.
# The first build takes 20 to 40 minutes; later builds are much faster.
set -euo pipefail
cd "$(dirname "$0")"
ROOT="$PWD"
NAME="PdfCraft Forms"
BUNDLE_ID="ai.storyteller.pdfcraft.forms"
case "${1:-}" in
  "") ARCH="$(uname -m)" ;;
  x86_64 | intel) ARCH=x86_64 ;;
  aarch64 | arm64 | apple) ARCH=arm64 ;;
  *) echo "unknown processor: $1 (use x86_64 or aarch64)" >&2; exit 2 ;;
esac
if [[ "$ARCH" == "arm64" ]]; then TARGET=aarch64-apple-darwin; LABEL=AppleSilicon; else TARGET=x86_64-apple-darwin; LABEL=Intel; fi
OUT="$ROOT/PdfCraft-Forms-$LABEL.dmg"

say() { printf '\n==> %s\n' "$*"; }

[[ "$(uname -s)" == "Darwin" ]] || { echo "This script builds the Mac app and must run on a Mac." >&2; exit 1; }

# 1. Apple's command line tools (compiler, linker, codesign, hdiutil).
if [[ -z "${CI:-}" ]] && ! xcode-select -p >/dev/null 2>&1; then
  say "Installing the Xcode Command Line Tools. Finish the installer window, then run this script again."
  xcode-select --install || true
  exit 1
fi

# 2. Rust (rustup), version 1.95 or newer.
if ! command -v cargo >/dev/null 2>&1 && [[ -x "$HOME/.cargo/bin/cargo" ]]; then
  export PATH="$HOME/.cargo/bin:$PATH"
fi
if ! command -v cargo >/dev/null 2>&1; then
  say "Rust is not installed. Installing it with rustup (https://rustup.rs) for your user only."
  curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh -s -- -y --profile minimal
  export PATH="$HOME/.cargo/bin:$PATH"
fi
if command -v rustup >/dev/null 2>&1; then
  rustup update stable --no-self-update >/dev/null 2>&1 || true
  rustup target add "$TARGET" >/dev/null
fi
echo "Using $(rustc --version)"

# 3. Build the app for this Mac's processor.
say "Building $NAME for $LABEL Macs (this takes a while the first time)"
export MACOSX_DEPLOYMENT_TARGET=11.0
export PDFCRAFT_BUILD_LABEL=forms
cargo build --release --locked -p pdfcraft --target "$TARGET"
BIN="$ROOT/target/$TARGET/release/pdfcraft"
[[ -x "$BIN" ]] || { echo "The build did not produce $BIN" >&2; exit 1; }

# 4. Assemble the .app.
VERSION="$(awk '/^\[/{p=($0=="[workspace.package]");next} p&&$1=="version"{gsub(/[" ]/,"",$3);print $3;exit}' Cargo.toml)"
WORK="$ROOT/target/forms-package"
APP="$WORK/$NAME.app"
say "Assembling $NAME.app ($VERSION)"
rm -rf "$WORK"
mkdir -p "$APP/Contents/MacOS" "$APP/Contents/Resources"
cp "$BIN" "$APP/Contents/MacOS/PdfCraft"
cp "$ROOT/assets/app-icon/pdfcraft-forms.icns" "$APP/Contents/Resources/PdfCraft.icns"
cp "$ROOT/NOTICE" "$APP/Contents/Resources/NOTICE"
cp "$ROOT/packaging/macos/Credits.rtf" "$APP/Contents/Resources/Credits.rtf"
PLIST="$APP/Contents/Info.plist"
sed -e "s/@VERSION@/$VERSION-forms/g" -e "s/@SHORT_VERSION@/${VERSION%%-*}/g" -e "s/@BUILD_SHA@/forms/g" \
  "$ROOT/packaging/macos/Info.plist.in" >"$PLIST"
plutil -replace CFBundleIdentifier -string "$BUNDLE_ID" "$PLIST"
plutil -replace CFBundleName -string "$NAME" "$PLIST"
plutil -replace CFBundleDisplayName -string "$NAME" "$PLIST"
plutil -lint "$PLIST"
printf 'APPL????' >"$APP/Contents/PkgInfo"

# Sign it for this Mac (ad-hoc): a locally built app needs no developer certificate.
codesign --force --deep --sign - --entitlements "$ROOT/packaging/macos/entitlements.plist" "$APP"
codesign --verify --deep --strict "$APP"

# 5. The disk image: the app and a shortcut to Applications to drag it onto.
say "Making $(basename "$OUT")"
STAGE="$WORK/dmg"
mkdir -p "$STAGE"
ditto "$APP" "$STAGE/$NAME.app"
ln -s /Applications "$STAGE/Applications"
rm -f "$OUT"
hdiutil create -volname "$NAME" -srcfolder "$STAGE" -fs HFS+ -format UDZO -ov "$OUT" >/dev/null

say "Done: $OUT"
echo "Open it, drag \"$NAME\" onto Applications, then start it from Applications or Launchpad."
[[ -n "${CI:-}" ]] || open -R "$OUT" || true
