#!/usr/bin/env bash
set -euo pipefail

usage() {
    cat <<'EOF'
Build the Rust desktop application for a platform.

Usage:
  scripts/build-release.sh [macos|linux|windows]
  scripts/build-release.sh --platform <macos|linux|windows>

If no platform is supplied, the current operating system is detected.
EOF
}

fail() {
    printf 'build-release: %s\n' "$1" >&2
    exit 2
}

script_dir="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd -P)"
repo_root="$(cd "${script_dir}/.." && pwd -P)"

requested_platform=""
case "$#" in
    0)
        ;;
    1)
        case "$1" in
            -h|--help)
                usage
                exit 0
                ;;
            *)
                requested_platform="$1"
                ;;
        esac
        ;;
    2)
        [[ "$1" == "--platform" ]] || { usage >&2; exit 2; }
        requested_platform="$2"
        ;;
    *)
        usage >&2
        exit 2
        ;;
esac

host_system="$(uname -s)"
case "$host_system" in
    Darwin)
        host_platform="macos"
        ;;
    Linux)
        host_platform="linux"
        ;;
    MINGW*|MSYS*|CYGWIN*|Windows_NT*)
        host_platform="windows"
        ;;
    *)
        fail "cannot detect a supported host platform from uname -s: ${host_system}"
        ;;
esac

# Keep the local Linux mirror. Hosted CI uses the same registry as the nested Cargo build.
run_cargo() {
    if [[ "$host_platform" == "linux" && "${GITHUB_ACTIONS:-}" != "true" ]]; then
        command cargo \
            --config 'source.crates-io.replace-with="cernet-mirror"' \
            --config 'source.cernet-mirror.registry="sparse+https://mirrors.cernet.edu.cn/crates.io-index/"' \
            --config 'net.git-fetch-with-cli=true' \
            "$@"
    else
        command cargo "$@"
    fi
}

if [[ -z "$requested_platform" ]]; then
    platform="$host_platform"
else
    normalized_platform="$(printf '%s' "$requested_platform" | tr '[:upper:]' '[:lower:]')"
    case "$normalized_platform" in
        mac|macos|darwin)
            platform="macos"
            ;;
        linux)
            platform="linux"
            ;;
        win|win32|windows)
            platform="windows"
            ;;
        *)
            fail "unsupported platform '${requested_platform}'; choose macos, linux, or windows"
            ;;
    esac
fi

jobs="${CARGO_BUILD_JOBS:-6}"
[[ "$jobs" =~ ^[1-9][0-9]*$ ]] || fail "CARGO_BUILD_JOBS must be a positive integer"
export CARGO_BUILD_JOBS="$jobs"

architecture="$(uname -m)"
build_stamp="$(date -u '+%Y%m%dT%H%M%SZ')"
dist_dir="${repo_root}/dist"

cd "$repo_root"
printf 'Building platform: %s (host: %s, architecture: %s)\n' \
    "$platform" "$host_platform" "$architecture"

case "$platform" in
    macos)
        [[ "$host_platform" == "macos" ]] \
            || fail "macOS app packaging requires a macOS host; current host is ${host_platform}"
        case "$architecture" in
            x86_64|amd64)
                mac_arch="x86_64"
                ;;
            arm64|aarch64)
                mac_arch="arm64"
                ;;
            *)
                fail "unsupported macOS architecture: ${architecture}"
                ;;
        esac

        mkdir -p "$dist_dir"
        app_bundle="${dist_dir}/OSXUtility-Unified-Local-${mac_arch}-${build_stamp}-$$.app"
        run_cargo build --locked --release --jobs "$jobs" \
            -p app-unified -p finder-uninstall-extension
        OSXUTILITY_LOCAL_PREVIEW="${OSXUTILITY_LOCAL_PREVIEW:-1}" run_cargo run --locked --release --jobs "$jobs" \
            -p app-macos-packager --bin package-unified-macos -- \
            "${repo_root}/target/release/osxutility-unified" \
            "$app_bundle" \
            "${repo_root}/target/release/finder-uninstall-extension"
        printf 'Built macOS app: %s\n' "$app_bundle"
        ;;

    linux)
        case "$architecture" in
            x86_64|amd64)
                linux_target="x86_64-unknown-linux-gnu"
                package_arch="x86_64"
                ;;
            arm64|aarch64)
                linux_target="aarch64-unknown-linux-gnu"
                package_arch="aarch64"
                ;;
            *)
                fail "unsupported Linux build architecture: ${architecture}"
                ;;
        esac

        mkdir -p "$dist_dir"
        archive="${dist_dir}/OSXUtility-Unified-Local-${package_arch}-${build_stamp}-$$.tar.gz"
        run_cargo run --locked --release --jobs "$jobs" \
            -p app-linux-packager --bin package-unified-linux -- \
            --build "$archive" --target "$linux_target"
        printf 'Built Linux archive: %s\n' "$archive"
        ;;

    windows)
        if [[ "$host_platform" == "windows" ]]; then
            powershell=""
            for candidate in pwsh powershell.exe powershell; do
                if command -v "$candidate" >/dev/null 2>&1; then
                    powershell="$candidate"
                    break
                fi
            done
            [[ -n "$powershell" ]] \
                || fail "Windows release builds require PowerShell; install pwsh or use scripts/BuildRust.ps1"

            powershell_script="${repo_root}/scripts/BuildRust.ps1"
            if command -v cygpath >/dev/null 2>&1; then
                powershell_script="$(cygpath -w "$powershell_script")"
            fi
            "$powershell" -NoProfile -ExecutionPolicy Bypass \
                -File "$powershell_script" -Action Release
        else
            windows_target="x86_64-pc-windows-gnu"
            linker="${CARGO_TARGET_X86_64_PC_WINDOWS_GNU_LINKER:-}"
            windres="${WINDRES:-}"

            if [[ -z "$linker" ]] && command -v x86_64-w64-mingw32-gcc >/dev/null 2>&1; then
                linker="$(command -v x86_64-w64-mingw32-gcc)"
            fi
            if [[ -z "$windres" ]] && command -v x86_64-w64-mingw32-windres >/dev/null 2>&1; then
                windres="$(command -v x86_64-w64-mingw32-windres)"
            fi
            [[ -n "$linker" ]] \
                || fail "Windows cross-build requires x86_64-w64-mingw32-gcc or CARGO_TARGET_X86_64_PC_WINDOWS_GNU_LINKER"
            [[ -n "$windres" ]] \
                || fail "Windows cross-build requires x86_64-w64-mingw32-windres or WINDRES"

            export CARGO_TARGET_X86_64_PC_WINDOWS_GNU_LINKER="$linker"
            export WINDRES="$windres"
            run_cargo build --locked --release --jobs "$jobs" \
                --target "$windows_target" -p app-unified -p app-cli --bins
            target_dir="${CARGO_TARGET_DIR:-${repo_root}/target}"
            printf 'Built Windows Cargo binaries under: %s/%s/release\n' \
                "$target_dir" "$windows_target"
            printf 'This cross-build does not run the Windows release staging workflow.\n'
        fi
        ;;
esac
