#!/usr/bin/env bash

set -Eeuo pipefail
IFS=$'\n\t'

ROOT_DIR="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd -P)"
APP_BUNDLE_INPUT="$ROOT_DIR/build/Release/OSXUtility.app"
OUTPUT_DIR_INPUT="$ROOT_DIR/dist"

usage() {
    cat <<'USAGE'
Usage:
  scripts/package_ubuntu.sh --app /path/to/OSXUtility.app [--output-dir /path/to/output]

Packages an already-built macOS .app bundle into a hybrid ISO image on Ubuntu 26.04.
Ubuntu cannot compile this repository's native SwiftUI/macOS application; build the
.app on macOS first, then pass the bundle path to this script.

Options:
  --app PATH          Path to the prebuilt .app bundle
  --output-dir PATH   Output directory (default: ./dist)
  -h, --help          Show this help
USAGE
}

while (($# > 0)); do
    case "$1" in
        --app)
            (($# >= 2)) || { echo "Missing path after --app" >&2; exit 2; }
            APP_BUNDLE_INPUT="$2"
            shift 2
            ;;
        --output-dir)
            (($# >= 2)) || { echo "Missing path after --output-dir" >&2; exit 2; }
            OUTPUT_DIR_INPUT="$2"
            shift 2
            ;;
        -h|--help)
            usage
            exit 0
            ;;
        *)
            echo "Unknown argument: $1" >&2
            usage >&2
            exit 2
            ;;
    esac
done

if [[ ! -r /etc/os-release ]]; then
    echo "Cannot determine the operating system; this script requires Ubuntu 26.04." >&2
    exit 1
fi
# shellcheck disable=SC1091
source /etc/os-release
if [[ "${ID:-}" != "ubuntu" || "${VERSION_ID:-}" != "26.04" ]]; then
    echo "This script targets Ubuntu 26.04 (detected: ${PRETTY_NAME:-unknown})." >&2
    exit 1
fi

if ! command -v xorriso >/dev/null 2>&1; then
    echo "Missing dependency: xorriso. Install it with: sudo apt install xorriso" >&2
    exit 1
fi

if [[ ! -d "$APP_BUNDLE_INPUT" || "$APP_BUNDLE_INPUT" != *.app ]]; then
    echo "A prebuilt .app bundle is required: $APP_BUNDLE_INPUT" >&2
    echo "Build the macOS app on macOS first, then pass its .app path with --app." >&2
    exit 1
fi

APP_BUNDLE_PATH="$(realpath -e -- "$APP_BUNDLE_INPUT")"
APP_CONTENTS_DIR="$APP_BUNDLE_PATH/Contents"
if [[ ! -f "$APP_CONTENTS_DIR/Info.plist" || ! -d "$APP_CONTENTS_DIR/MacOS" ]]; then
    echo "Invalid .app bundle: expected Contents/Info.plist and Contents/MacOS." >&2
    exit 1
fi
if [[ -z "$(find "$APP_CONTENTS_DIR/MacOS" -maxdepth 1 -type f -perm /111 -print -quit)" ]]; then
    echo "Invalid .app bundle: no executable was found in Contents/MacOS." >&2
    exit 1
fi

OUTPUT_DIR_PATH="$(realpath -m -- "$OUTPUT_DIR_INPUT")"
if [[ "$OUTPUT_DIR_PATH/" == "$APP_BUNDLE_PATH/"* ]]; then
    echo "The output directory must be outside the source .app bundle." >&2
    exit 1
fi
mkdir -p -- "$OUTPUT_DIR_PATH"
OUTPUT_DIR_PATH="$(realpath -e -- "$OUTPUT_DIR_PATH")"
BUNDLE_NAME="$(basename -- "$APP_BUNDLE_PATH")"
BUNDLE_NAME="${BUNDLE_NAME%.app}"
ARTIFACT_PATH="$OUTPUT_DIR_PATH/${BUNDLE_NAME}-macOS.iso"
if [[ -e "$ARTIFACT_PATH" || -L "$ARTIFACT_PATH" ]]; then
    echo "Output already exists; move or remove it first: $ARTIFACT_PATH" >&2
    exit 1
fi

VOLUME_NAME="$(printf '%s' "$BUNDLE_NAME" | LC_ALL=C tr '[:lower:]' '[:upper:]' | tr -cd 'A-Z0-9_')"
VOLUME_NAME="${VOLUME_NAME:0:32}"
if [[ -z "$VOLUME_NAME" ]]; then
    VOLUME_NAME="OSXUTILITY"
fi

WORK_DIR="$(mktemp -d -- "$OUTPUT_DIR_PATH/.package.XXXXXX")"
cleanup() {
    if [[ -n "${WORK_DIR:-}" && -d "$WORK_DIR" ]]; then
        rm -rf -- "$WORK_DIR"
    fi
}
trap cleanup EXIT

STAGING_DIR="$WORK_DIR/staging"
mkdir -- "$STAGING_DIR"
cp -a -- "$APP_BUNDLE_PATH" "$STAGING_DIR/"
ln -s /Applications "$STAGING_DIR/Applications"

TEMP_IMAGE_PATH="$WORK_DIR/${BUNDLE_NAME}.iso"
echo "Creating hybrid ISO for $BUNDLE_NAME..."
xorriso -as mkisofs \
    -iso-level 3 \
    -R -J \
    -hfsplus \
    -V "$VOLUME_NAME" \
    -o "$TEMP_IMAGE_PATH" \
    "$STAGING_DIR"

mv -n -- "$TEMP_IMAGE_PATH" "$ARTIFACT_PATH"
if [[ -e "$TEMP_IMAGE_PATH" ]]; then
    echo "Output appeared while packaging; refusing to overwrite: $ARTIFACT_PATH" >&2
    exit 1
fi
echo "Package created: $ARTIFACT_PATH"
echo "The ISO can be mounted in macOS; copy $BUNDLE_NAME.app to Applications."
