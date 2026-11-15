#!/usr/bin/env bash
set -euo pipefail

if [[ "$(uname -s)" != "Darwin" ]]; then
    echo "This package script runs on macOS." >&2
    exit 1
fi

root_dir="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd -P)"
source_binary="${1:-$root_dir/target/release/osxutility-unified}"
output_bundle="${2:-$root_dir/dist/OSXUtility-Unified.app}"
finder_extension_binary="${3:-$root_dir/target/release/finder-uninstall-extension}"
workspace_version="$(awk '
    $0 == "[workspace.package]" { in_workspace_package = 1; next }
    in_workspace_package && /^\[/ { exit }
    in_workspace_package && $1 == "version" {
        gsub(/"/, "", $3)
        print $3
        exit
    }
' "$root_dir/Cargo.toml")"
short_version="${OSXUTILITY_SHORT_VERSION:-$workspace_version}"
build_version="${OSXUTILITY_BUILD_VERSION:-$workspace_version}"
sparkle_feed_url="https://github.com/Yumore/OSXUtility/releases/latest/download/appcast.xml"
sparkle_public_key="${OSXUTILITY_SPARKLE_PUBLIC_ED_KEY:-}"

if [[ ! "$short_version" =~ ^[A-Za-z0-9][A-Za-z0-9.+_-]{0,63}$ ]]; then
    echo "OSXUTILITY_SHORT_VERSION must be a bounded version string." >&2
    exit 1
fi
if [[ ! "$build_version" =~ ^[0-9]+([.][0-9]+){0,2}$ ]]; then
    echo "OSXUTILITY_BUILD_VERSION must contain one to three numeric components." >&2
    exit 1
fi
if [[ -n "$sparkle_public_key" ]]; then
    if [[ ! "$sparkle_public_key" =~ ^[A-Za-z0-9+/]{43}=$ ]]; then
        echo "OSXUTILITY_SPARKLE_PUBLIC_ED_KEY must be a base64-encoded EdDSA public key." >&2
        exit 1
    fi
    if ! decoded_key_bytes="$(printf '%s' "$sparkle_public_key" | /usr/bin/base64 -D 2>/dev/null | /usr/bin/wc -c | tr -d '[:space:]')"; then
        echo "OSXUTILITY_SPARKLE_PUBLIC_ED_KEY is not valid base64." >&2
        exit 1
    fi
    if [[ "$decoded_key_bytes" != "32" ]]; then
        echo "OSXUTILITY_SPARKLE_PUBLIC_ED_KEY must decode to 32 bytes." >&2
        exit 1
    fi
    unset decoded_key_bytes
fi

if [[ ! -f "$source_binary" || ! -x "$source_binary" ]]; then
    echo "Release binary is missing: $source_binary" >&2
    exit 1
fi
if [[ ! -f "$finder_extension_binary" || ! -x "$finder_extension_binary" ]]; then
    echo "Rust Finder Sync extension binary is missing: $finder_extension_binary" >&2
    exit 1
fi
finder_extension_file_type="$(file -b -- "$finder_extension_binary")"
if [[ "$finder_extension_file_type" != *"executable"* ]]; then
    echo "Finder Sync extension must be a Mach-O executable: $finder_extension_binary" >&2
    exit 1
fi
read -r -a app_architectures <<<"$(lipo -archs "$source_binary")"
read -r -a extension_architectures <<<"$(lipo -archs "$finder_extension_binary")"
for architecture in "${app_architectures[@]}"; do
    if [[ " ${extension_architectures[*]} " != *" $architecture "* ]]; then
        echo "Finder Sync extension is missing app architecture $architecture: $finder_extension_binary" >&2
        exit 1
    fi
done
if [[ -e "$output_bundle" || -L "$output_bundle" ]]; then
    echo "Output already exists: $output_bundle" >&2
    exit 1
fi

mkdir -p -- "$(dirname -- "$output_bundle")"
output_parent="$(cd -- "$(dirname -- "$output_bundle")" && pwd -P)"
output_name="$(basename -- "$output_bundle")"
if [[ "$output_name" != *.app ]]; then
    echo "Output must end in .app" >&2
    exit 1
fi
staging="$(mktemp -d "$output_parent/.osxutility-unified.XXXXXXXX")"
cleanup() { rm -rf -- "$staging"; }
trap cleanup EXIT
bundle="$staging/$output_name"
helper_bundle="$bundle/Contents/Library/LoginItems/OSXUtilityMenuBarAgent.app"
finder_extension_bundle="$bundle/Contents/PlugIns/OSXUtilityFinderExtension.appex"
mkdir -p -- "$bundle/Contents/MacOS" "$bundle/Contents/Resources" "$helper_bundle/Contents/MacOS" "$finder_extension_bundle/Contents/MacOS"
install -m 755 -- "$source_binary" "$bundle/Contents/MacOS/osxutility-unified"
install -m 644 -- "$root_dir/OSXUtility/Resources/machunt.sh" "$bundle/Contents/Resources/machunt.sh"
install -m 755 -- "$source_binary" "$helper_bundle/Contents/MacOS/OSXUtilityMenuBarAgent"
install -m 755 -- "$finder_extension_binary" "$finder_extension_bundle/Contents/MacOS/OSXUtilityFinderExtension"
install -m 644 -- "$root_dir/runtimes/finder-uninstall-extension/Info.plist" "$finder_extension_bundle/Contents/Info.plist"

cat > "$helper_bundle/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>CFBundleDevelopmentRegion</key><string>en</string>
    <key>CFBundleExecutable</key><string>OSXUtilityMenuBarAgent</string>
    <key>CFBundleIdentifier</key><string>com.yumore.OSXUtility.MenuBarAgent</string>
    <key>CFBundleInfoDictionaryVersion</key><string>6.0</string>
    <key>CFBundleName</key><string>OSXUtilityMenuBarAgent</string>
    <key>CFBundlePackageType</key><string>APPL</string>
    <key>CFBundleShortVersionString</key><string>${short_version}</string>
    <key>CFBundleVersion</key><string>${build_version}</string>
    <key>LSMinimumSystemVersion</key><string>12.0</string>
    <key>LSUIElement</key><true/>
</dict>
</plist>
PLIST

cat > "$bundle/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>CFBundleDevelopmentRegion</key><string>en</string>
    <key>CFBundleDisplayName</key><string>OSXUtility Unified Preview</string>
    <key>CFBundleExecutable</key><string>osxutility-unified</string>
    <key>CFBundleIconFile</key><string>AppIcon</string>
    <key>CFBundleIdentifier</key><string>com.yumore.osxutility.unified</string>
    <key>CFBundleInfoDictionaryVersion</key><string>6.0</string>
    <key>CFBundleName</key><string>OSXUtility Unified Preview</string>
    <key>CFBundlePackageType</key><string>APPL</string>
    <key>CFBundleShortVersionString</key><string>${short_version}</string>
    <key>CFBundleVersion</key><string>${build_version}</string>
    <key>SUFeedURL</key><string>${sparkle_feed_url}</string>
    <key>SUPublicEDKey</key><string>${sparkle_public_key}</string>
    <key>SUEnableAutomaticChecks</key><true/>
    <key>LSMinimumSystemVersion</key><string>12.0</string>
    <key>NSHighResolutionCapable</key><true/>
    <key>NSAppleEventsUsageDescription</key><string>OSXUtility requests administrator authorization for selected system changes.</string>
    <key>CFBundleURLTypes</key>
    <array>
        <dict>
            <key>CFBundleURLName</key><string>com.yumore.OSXUtility.uninstall</string>
            <key>CFBundleURLSchemes</key>
            <array><string>osxutility</string></array>
        </dict>
    </array>
    <key>CFBundleDocumentTypes</key>
    <array>
        <dict>
            <key>CFBundleTypeName</key><string>Archive</string>
            <key>CFBundleTypeRole</key><string>Viewer</string>
            <key>LSHandlerRank</key><string>Owner</string>
            <key>LSItemContentTypes</key>
            <array>
                <string>public.zip-archive</string>
                <string>com.yumore.osxutility.archive.zipx</string>
                <string>com.sun.java-archive</string>
                <string>org.7-zip.7-zip-archive</string>
                <string>com.rarlab.rar-archive</string>
                <string>com.yumore.osxutility.archive.wim</string>
                <string>com.apple.archive</string>
                <string>public.tar-archive</string>
                <string>org.gnu.gnu-zip-archive</string>
                <string>org.gnu.gnu-zip-tar-archive</string>
                <string>public.bzip2-archive</string>
                <string>public.tar-bzip2-archive</string>
                <string>org.tukaani.xz-archive</string>
                <string>org.tukaani.tar-xz-archive</string>
                <string>com.yumore.osxutility.archive.zstd</string>
                <string>com.yumore.osxutility.archive.tar-zstd</string>
                <string>com.yumore.osxutility.archive.lzip</string>
                <string>com.yumore.osxutility.archive.lz4</string>
                <string>com.yumore.osxutility.archive.brotli</string>
                <string>com.yumore.osxutility.archive.tar-brotli</string>
                <string>com.yumore.osxutility.archive.snappy</string>
                <string>com.yumore.osxutility.archive.tar-snappy</string>
            </array>
        </dict>
        <dict>
            <key>CFBundleTypeName</key><string>ISO Disk Image</string>
            <key>CFBundleTypeRole</key><string>Viewer</string>
            <key>LSHandlerRank</key><string>Alternate</string>
            <key>LSItemContentTypes</key><array><string>public.iso-image</string></array>
        </dict>
    </array>
    <key>UTImportedTypeDeclarations</key>
    <array>
        <dict>
            <key>UTTypeIdentifier</key><string>com.yumore.osxutility.archive.zipx</string>
            <key>UTTypeDescription</key><string>ZIPX Archive</string>
            <key>UTTypeConformsTo</key><array><string>public.zip-archive</string></array>
            <key>UTTypeTagSpecification</key>
            <dict><key>public.filename-extension</key><array><string>zipx</string></array></dict>
        </dict>
        <dict>
            <key>UTTypeIdentifier</key><string>com.yumore.osxutility.archive.wim</string>
            <key>UTTypeDescription</key><string>Windows Imaging Archive</string>
            <key>UTTypeConformsTo</key><array><string>public.data</string></array>
            <key>UTTypeTagSpecification</key>
            <dict><key>public.filename-extension</key><array><string>wim</string><string>esd</string></array></dict>
        </dict>
        <dict>
            <key>UTTypeIdentifier</key><string>org.tukaani.xz-archive</string>
            <key>UTTypeDescription</key><string>XZ Archive</string>
            <key>UTTypeConformsTo</key><array><string>public.archive</string></array>
            <key>UTTypeTagSpecification</key>
            <dict><key>public.filename-extension</key><array><string>xz</string></array></dict>
        </dict>
        <dict>
            <key>UTTypeIdentifier</key><string>public.tar-bzip2-archive</string>
            <key>UTTypeDescription</key><string>TAR Bzip2 Archive</string>
            <key>UTTypeConformsTo</key><array><string>public.archive</string></array>
            <key>UTTypeTagSpecification</key>
            <dict><key>public.filename-extension</key><array><string>tbz</string><string>tbz2</string><string>tar.bz2</string></array></dict>
        </dict>
        <dict>
            <key>UTTypeIdentifier</key><string>org.tukaani.tar-xz-archive</string>
            <key>UTTypeDescription</key><string>TAR XZ Archive</string>
            <key>UTTypeConformsTo</key><array><string>public.archive</string></array>
            <key>UTTypeTagSpecification</key>
            <dict><key>public.filename-extension</key><array><string>txz</string><string>tar.xz</string></array></dict>
        </dict>
        <dict>
            <key>UTTypeIdentifier</key><string>com.yumore.osxutility.archive.zstd</string>
            <key>UTTypeDescription</key><string>Zstandard Archive</string>
            <key>UTTypeConformsTo</key><array><string>public.archive</string></array>
            <key>UTTypeTagSpecification</key>
            <dict><key>public.filename-extension</key><array><string>zst</string><string>zstd</string></array></dict>
        </dict>
        <dict>
            <key>UTTypeIdentifier</key><string>com.yumore.osxutility.archive.tar-zstd</string>
            <key>UTTypeDescription</key><string>TAR Zstandard Archive</string>
            <key>UTTypeConformsTo</key><array><string>public.archive</string></array>
            <key>UTTypeTagSpecification</key>
            <dict><key>public.filename-extension</key><array><string>tzst</string><string>tar.zst</string><string>tar.zstd</string></array></dict>
        </dict>
        <dict>
            <key>UTTypeIdentifier</key><string>com.yumore.osxutility.archive.lzip</string>
            <key>UTTypeDescription</key><string>Lzip Archive</string>
            <key>UTTypeConformsTo</key><array><string>public.archive</string></array>
            <key>UTTypeTagSpecification</key>
            <dict><key>public.filename-extension</key><array><string>lz</string><string>lzip</string></array></dict>
        </dict>
        <dict>
            <key>UTTypeIdentifier</key><string>com.yumore.osxutility.archive.lz4</string>
            <key>UTTypeDescription</key><string>LZ4 Archive</string>
            <key>UTTypeConformsTo</key><array><string>public.archive</string></array>
            <key>UTTypeTagSpecification</key>
            <dict><key>public.filename-extension</key><array><string>lz4</string></array></dict>
        </dict>
        <dict>
            <key>UTTypeIdentifier</key><string>com.yumore.osxutility.archive.brotli</string>
            <key>UTTypeDescription</key><string>Brotli Archive</string>
            <key>UTTypeConformsTo</key><array><string>public.archive</string></array>
            <key>UTTypeTagSpecification</key>
            <dict><key>public.filename-extension</key><array><string>br</string><string>brotli</string></array></dict>
        </dict>
        <dict>
            <key>UTTypeIdentifier</key><string>com.yumore.osxutility.archive.tar-brotli</string>
            <key>UTTypeDescription</key><string>TAR Brotli Archive</string>
            <key>UTTypeConformsTo</key><array><string>public.archive</string></array>
            <key>UTTypeTagSpecification</key>
            <dict><key>public.filename-extension</key><array><string>tar.br</string><string>tar.brotli</string></array></dict>
        </dict>
        <dict>
            <key>UTTypeIdentifier</key><string>com.yumore.osxutility.archive.snappy</string>
            <key>UTTypeDescription</key><string>Snappy Archive</string>
            <key>UTTypeConformsTo</key><array><string>public.archive</string></array>
            <key>UTTypeTagSpecification</key>
            <dict><key>public.filename-extension</key><array><string>sz</string><string>snappy</string></array></dict>
        </dict>
        <dict>
            <key>UTTypeIdentifier</key><string>com.yumore.osxutility.archive.tar-snappy</string>
            <key>UTTypeDescription</key><string>TAR Snappy Archive</string>
            <key>UTTypeConformsTo</key><array><string>public.archive</string></array>
            <key>UTTypeTagSpecification</key>
            <dict><key>public.filename-extension</key><array><string>tar.sz</string><string>tar.snappy</string></array></dict>
        </dict>
    </array>
</dict>
</plist>
PLIST

icon_source="$root_dir/OSXUtility/Assets.xcassets/AppIcon.appiconset"
icon_staging="$staging/AppIcon.iconset"
mkdir -p -- "$icon_staging"
cp -- "$icon_source"/*.png "$icon_staging/"
iconutil -c icns "$icon_staging" -o "$bundle/Contents/Resources/AppIcon.icns"
cp -R -- "$root_dir/LICENSES" "$bundle/Contents/Resources/Licenses"
install -m 644 -- "$root_dir/OSXUtility/Resources/Machunt-LICENSE.txt" "$bundle/Contents/Resources/Licenses/Machunt-LICENSE.txt"
cargo run --locked --offline --manifest-path "$root_dir/Cargo.toml" \
    -p app-license-collector --bin collect-unified-cargo-licenses -- \
    "$root_dir" "$bundle/Contents/Resources/Licenses/crates"
if [[ -f "$bundle/Contents/Resources/Licenses/crates/missing-license-files.txt" ]]; then
    echo "LOCAL PREVIEW ONLY: dependency license files are incomplete; do not redistribute this bundle." >&2
fi
plutil -lint "$bundle/Contents/Info.plist"
plutil -lint "$helper_bundle/Contents/Info.plist"
plutil -lint "$finder_extension_bundle/Contents/Info.plist"
codesign --force --sign - --timestamp=none "$helper_bundle"
codesign --force --sign - --timestamp=none --entitlements "$root_dir/runtimes/finder-uninstall-extension/OSXUtilityFinderExtension.entitlements" "$finder_extension_bundle"
codesign --force --sign - --timestamp=none "$bundle"
codesign --verify --strict --verbose=2 "$bundle"
mv -- "$bundle" "$output_bundle"
echo "$output_bundle"
