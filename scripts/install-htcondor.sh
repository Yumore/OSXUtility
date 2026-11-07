#!/usr/bin/env bash
# Install HTCondor on Windows (Git Bash), macOS, or Linux.
# Linux uses HTCondor's repository bootstrap; macOS uses its verified official tarball.

set -Eeuo pipefail

readonly DOWNLOAD_BASE="https://htcss-downloads.chtc.wisc.edu/tarball"
readonly HTCONDOR_GET_URL="https://get.htcondor.org"

CHANNEL="current"
DOWNLOAD_DIR=""
CREATED_TEMP_DIR=0
DRY_RUN=0
DOWNLOAD_ONLY=0
KEEP_DOWNLOAD=0
INTERNAL_MACOS_INSTALL=0
INTERNAL_MACOS_TARBALL=""

usage() {
    cat <<'USAGE'
Usage: install-htcondor.sh [options]

Detects the operating system and CPU architecture, then downloads and installs
an official HTCondor build when one is available.

Options:
  --channel current|stable    Select HTCondor release channel (default: current)
  --download-dir DIR          Directory used for downloaded files (kept after install)
  --download-only             Download the matching package without installing
  --dry-run                   Print the detected platform and planned actions
  --keep-download             Keep downloaded installer files
  --no-distro-fallback        Deprecated compatibility flag; default-source fallback is disabled
  -h, --help                  Show this help

Run this script with Git Bash on Windows, or Bash on macOS/Linux.
On supported Linux releases, HTCondor's official installer adds its signed
APT/DNF/Zypper repository and enables required vendor dependencies. Unsupported
Linux releases fail instead of installing a possibly unrelated package from
the OS default sources. macOS uses the official verified tarball because there
is no maintained Homebrew formula or active MacPorts port. Pool master/worker
configuration is a separate step.
USAGE
}

fail() {
    printf 'ERROR: %s\n' "$*" >&2
    exit 1
}

log() {
    printf '[HTCondor] %s\n' "$*"
}

need_command() {
    command -v "$1" >/dev/null 2>&1 || fail "Required command not found: $1"
}

run_privileged() {
    if [[ "${EUID:-$(id -u)}" -eq 0 ]]; then
        "$@"
    elif command -v sudo >/dev/null 2>&1; then
        sudo "$@"
    else
        fail "Administrator/root privileges are required; run from an elevated shell or install sudo."
    fi
}

download_file() {
    local url="$1"
    local target="$2"

    need_command curl
    mkdir -p "$DOWNLOAD_DIR"
    log "Downloading: $url"
    curl --fail --location --silent --show-error --retry 3 --output "$target" "$url"
    [[ -s "$target" ]] || fail "Downloaded file is empty: $target"
}

verify_sha256_from_directory() {
    local base_url="$1"
    local filename="$2"
    local package_path="$3"
    local checksum_file="$DOWNLOAD_DIR/sha256sum.txt"
    local expected actual

    download_file "$base_url/sha256sum.txt" "$checksum_file"
    expected="$(awk -v wanted="$filename" '{suffix=wanted; sub(/^condor-/, "", suffix); name=$2; sub(/^\*/, "", name); sub(/^\.\//, "", name); n=split(name, parts, "/"); if (parts[n] == wanted || parts[n] ~ ("-" suffix "$")) {print $1; exit}}' "$checksum_file")"
    [[ "$expected" =~ ^[[:xdigit:]]{64}$ ]] || fail "Official SHA-256 entry not found for $filename."

    if command -v sha256sum >/dev/null 2>&1; then
        actual="$(sha256sum "$package_path" | awk '{print $1}')"
    elif command -v shasum >/dev/null 2>&1; then
        actual="$(shasum -a 256 "$package_path" | awk '{print $1}')"
    else
        fail "sha256sum or shasum is required to verify the installer."
    fi

    actual="$(printf '%s' "$actual" | tr '[:upper:]' '[:lower:]')"
    expected="$(printf '%s' "$expected" | tr '[:upper:]' '[:lower:]')"
    [[ "$actual" == "$expected" ]] || fail "SHA-256 verification failed for $filename."
    log "SHA-256 verified: $filename"
}

normalize_arch() {
    case "$1" in
        x86_64|amd64|AMD64) printf 'x86_64' ;;
        aarch64|arm64|ARM64) printf 'aarch64' ;;
        armv7l|armv7|armhf) printf 'armhf' ;;
        ppc64le|ppc64el) printf 'ppc64le' ;;
        riscv64) printf 'riscv64' ;;
        *) printf '%s' "$1" ;;
    esac
}

detect_arch() {
    local raw
    raw="$(uname -m)"
    if [[ "${OS_KIND:-}" == "windows" ]]; then
        local windows_arch="${PROCESSOR_ARCHITEW6432:-${PROCESSOR_ARCHITECTURE:-}}"
        case "${windows_arch^^}" in
            ARM64) raw="aarch64" ;;
            AMD64|X86_64) raw="x86_64" ;;
            X86) raw="i686" ;;
        esac
    elif [[ "${OS_KIND:-}" == "macos" ]] && command -v sysctl >/dev/null 2>&1; then
        if [[ "$raw" == "arm64" || ("$(sysctl -n hw.optional.arm64 2>/dev/null || true)" == "1" && "$raw" != "x86_64") ]]; then
            raw="aarch64"
        fi
    fi
    normalize_arch "$raw"
}

detect_os() {
    local system
    system="$(uname -s)"
    case "$system" in
        MINGW*|MSYS*|CYGWIN*) OS_KIND="windows" ;;
        Darwin) OS_KIND="macos" ;;
        Linux) OS_KIND="linux" ;;
        *) fail "Unsupported operating system: $system" ;;
    esac
}

parse_args() {
    while (($#)); do
        case "$1" in
            --channel)
                (($# >= 2)) || fail "--channel needs a value."
                case "$2" in
                    current) CHANNEL="current" ;;
                    stable) CHANNEL="25.0" ;;
                    *) fail "Unsupported channel '$2'; use current or stable." ;;
                esac
                shift 2
                ;;
            --download-dir)
                (($# >= 2)) || fail "--download-dir needs a path."
                DOWNLOAD_DIR="$2"
                shift 2
                ;;
            --download-only) DOWNLOAD_ONLY=1; shift ;;
            --dry-run) DRY_RUN=1; shift ;;
            --keep-download) KEEP_DOWNLOAD=1; shift ;;
            --no-distro-fallback) shift ;;
            --internal-macos-install)
                (($# >= 2)) || fail "Internal macOS installer needs a tarball path."
                INTERNAL_MACOS_INSTALL=1
                INTERNAL_MACOS_TARBALL="$2"
                shift 2
                ;;
            -h|--help) usage; exit 0 ;;
            *) fail "Unknown option: $1" ;;
        esac
    done
}

install_windows() {
    local arch="$1"
    local channel_root="$DOWNLOAD_BASE/$CHANNEL/current"
    local filename="condor-Windows-x64.msi"
    local package="$DOWNLOAD_DIR/$filename"

    [[ "$arch" == "x86_64" ]] || fail "HTCondor's official Windows installer is x64; this Windows architecture is '$arch'."
    need_command msiexec.exe
    need_command cygpath

    if ((DRY_RUN)); then
        log "Would download and verify $channel_root/$filename, then launch the MSI installer."
        return
    fi

    download_file "$channel_root/$filename" "$package"
    verify_sha256_from_directory "$channel_root" "$filename" "$package"
    if ((DOWNLOAD_ONLY)); then
        log "Download complete: $package"
        return
    fi

    log "Starting the HTCondor MSI installer. Follow its prompts to configure this machine."
    local windows_path
    windows_path="$(cygpath -w "$package")"
    local result
    if msiexec.exe /i "$windows_path"; then
        result=0
    else
        result=$?
    fi
    [[ "$result" -eq 0 || "$result" -eq 3010 || "$result" -eq 1641 ]] || fail "MSI installer returned exit code $result."
}

linux_release_is_supported() {
    local id="$1" version="$2" arch="$3"
    local major="${version%%.*}"
    case "$arch" in
        x86_64)
            [[ "$id" == "ubuntu" && "$version" =~ ^(22\.04|24\.04|26\.04)$ ]] && return 0
            [[ "$id" == "debian" && "$major" =~ ^(12|13)$ ]] && return 0
            [[ "$id" == "amzn" && "$major" == "2023" ]] && return 0
            [[ "$id" == "opensuse-leap" && "$major" =~ ^(15|16)$ ]] && return 0
            [[ "$id" =~ ^(rhel|centos|rocky|almalinux)$ ]] && [[ "$major" =~ ^(8|9|10)$ ]] && return 0
            ;;
        aarch64)
            [[ "$id" == "ubuntu" && "$version" =~ ^(24\.04|26\.04)$ ]] && return 0
            [[ "$id" =~ ^(rhel|centos|rocky|almalinux)$ ]] && [[ "$major" =~ ^(8|9|10)$ ]] && return 0
            ;;
        ppc64le)
            [[ "$major" == "8" && "$id" =~ ^(rhel|centos|rocky|almalinux)$ ]] && return 0
            ;;
    esac
    return 1
}

install_linux() {
    local arch="$1" id="unknown" version="unknown"
    local installer="$DOWNLOAD_DIR/get_htcondor.sh"

    if [[ -r /etc/os-release ]]; then
        # shellcheck disable=SC1091
        . /etc/os-release
        id="${ID:-unknown}"
        version="${VERSION_ID:-unknown}"
    fi
    log "Detected Linux distribution=$id version=$version architecture=$arch"

    if ! linux_release_is_supported "$id" "$version" "$arch"; then
        if ((DOWNLOAD_ONLY == 1)); then
            fail "Download-only is not supported for $id $version ($arch), because the official channel does not publish a matching package."
        fi
        fail "No official HTCondor repository is published for $id $version ($arch). The script will not install an unrelated condor package from the default OS sources. See https://htcondor.readthedocs.io/en/25.0/getting-htcondor/from-our-repositories.html"
    fi

    if ((DRY_RUN)); then
        case "$id" in
            ubuntu|debian) log "Would use the official HTCondor APT repository and signing key for $id $version ($arch)." ;;
            opensuse-leap) log "Would use the official HTCondor Zypper repository for $id $version ($arch)." ;;
            *) log "Would use the official HTCondor DNF repository for $id $version ($arch), enabling required EPEL/CRB/CodeReady sources through the vendor installer." ;;
        esac
        log "Would download the official HTCondor installer and install the $CHANNEL channel."
        return
    fi

    download_file "$HTCONDOR_GET_URL" "$installer"
    chmod 700 "$installer"
    if ((DOWNLOAD_ONLY)); then
        local staging="$DOWNLOAD_DIR/linux-payload"
        mkdir -p "$staging"
        (cd "$staging" && bash "$installer" --channel "$CHANNEL" --download)
        log "Official installer and platform download saved under: $staging"
        return
    fi

    log "Installing from the official HTCondor channel: $CHANNEL; the vendor installer adds the signed repository and required package-manager sources."
    run_privileged bash "$installer" --channel "$CHANNEL" --no-dry-run
    if ! command -v condor_status >/dev/null 2>&1; then
        fail "The official installer returned successfully, but condor_status is not available on PATH. Check the configured HTCondor repository and package-manager logs."
    fi
    log "HTCondor is available after installation: $(command -v condor_status)"
}

install_macos_root() {
    local tarball="$1"
    local install_root="/usr/local/condor"
    local launch_daemon="/Library/LaunchDaemons/condor.plist"
    local group_id user_id

    [[ "$(uname -s)" == "Darwin" ]] || fail "The internal macOS installer only supports macOS."
    [[ "${EUID:-$(id -u)}" -eq 0 ]] || fail "Run the internal macOS installer as root."
    [[ -f "$tarball" ]] || fail "HTCondor tarball not found: $tarball"
    [[ ! -e "$install_root" ]] || fail "$install_root already exists; refusing to overwrite an existing installation."
    [[ ! -e "$launch_daemon" ]] || fail "$launch_daemon already exists; refusing to overwrite its service definition."
    [[ ! -e "/etc/condor/condor_config" ]] || fail "/etc/condor/condor_config already exists; refusing to replace it."
    need_command dscl

    if command -v xattr >/dev/null 2>&1; then
        xattr -d com.apple.quarantine "$tarball" 2>/dev/null || true
    fi

    if ! dscl . -read /Groups/condor >/dev/null 2>&1; then
        group_id="$(find_free_id /Groups PrimaryGroupID 600 699)" || fail "Could not find a free group ID in 600-699."
        dscl . -create /Groups/condor
        dscl . -create /Groups/condor PrimaryGroupID "$group_id"
        dscl . -create /Groups/condor RealName 'HTCondor Service Group'
        dscl . -create /Groups/condor Password '*'
    fi

    if ! dscl . -read /Users/condor >/dev/null 2>&1; then
        user_id="$(find_free_id /Users UniqueID 600 699)" || fail "Could not find a free user ID in 600-699."
        group_id="$(dscl . -read /Groups/condor PrimaryGroupID | awk '{print $2}')"
        dscl . -create /Users/condor
        dscl . -create /Users/condor UniqueID "$user_id"
        dscl . -create /Users/condor PrimaryGroupID "$group_id"
        dscl . -create /Users/condor UserShell /usr/bin/false
        dscl . -create /Users/condor NFSHomeDirectory /var/empty
        dscl . -create /Users/condor RealName 'HTCondor Service Account'
        dscl . -create /Users/condor Password '*'
    fi
    group_id="$(dscl . -read /Groups/condor PrimaryGroupID | awk '{print $2}')"
    dscl . -create /Users/condor PrimaryGroupID "$group_id"

    mkdir -p "$install_root"
    tar -x -C "$install_root" --no-same-owner --strip-components 1 -f "$tarball"
    mkdir -p "$install_root/local/log" "$install_root/local/config.d"
    cp "$install_root/etc/examples/condor_config" "$install_root/etc/condor_config"
    cp "$install_root/etc/examples/00-security" "$install_root/local/config.d/"
    cp "$install_root/etc/examples/00-minicondor" "$install_root/local/config.d/"
    mkdir -p /etc/condor
    ln -s "$install_root/etc/condor_config" /etc/condor/condor_config

    chown -R condor:condor "$install_root/local"
    install -o root -g wheel -m 0644 "$install_root/etc/examples/condor.plist" "$launch_daemon"
    launchctl load -w "$launch_daemon"
    launchctl start condor
    log "HTCondor installed at $install_root and started with launchd."
}

find_free_id() {
    local directory="$1" property="$2" start="$3" end="$4" id
    for ((id=start; id<=end; id++)); do
        if ! dscl . -list "$directory" "$property" 2>/dev/null | awk -v candidate="$id" '$2 == candidate {found=1} END {exit found ? 0 : 1}'; then
            printf '%s' "$id"
            return 0
        fi
    done
    return 1
}

install_macos() {
    local arch="$1"
    local channel_root="$DOWNLOAD_BASE/$CHANNEL/current"
    local filename="condor-x86_64_macOS13-stripped.tar.gz"
    local package="$DOWNLOAD_DIR/$filename"
    [[ "$arch" == "x86_64" ]] || fail "The current official macOS build is x86_64 only. On Apple Silicon, run this script under Rosetta with: arch -x86_64 bash $0"

    if ((DRY_RUN)); then
        log "Would use the official HTCondor macOS tarball rather than Homebrew/MacPorts, verify its SHA-256, and install the x86_64 build with launchd."
        return
    fi

    download_file "$channel_root/$filename" "$package"
    verify_sha256_from_directory "$channel_root" "$filename" "$package"
    if ((DOWNLOAD_ONLY)); then
        log "Download complete: $package"
        return
    fi

    local script_path
    script_path="$(cd -- "$(dirname "${BASH_SOURCE[0]}")" && pwd)/$(basename "${BASH_SOURCE[0]}")"
    log "Homebrew/MacPorts installation is not used; installing from the verified official HTCondor tarball."
    run_privileged bash "$script_path" --internal-macos-install "$package"
}

main() {
    parse_args "$@"
    if ((INTERNAL_MACOS_INSTALL)); then
        install_macos_root "$INTERNAL_MACOS_TARBALL"
        return
    fi
    if ((DRY_RUN)); then
        [[ -n "$DOWNLOAD_DIR" ]] || DOWNLOAD_DIR="/tmp/htcondor-install-dry-run"
    elif [[ -z "$DOWNLOAD_DIR" ]]; then
        DOWNLOAD_DIR="$(mktemp -d "${TMPDIR:-/tmp}/htcondor-install.XXXXXX")"
        CREATED_TEMP_DIR=1
    else
        mkdir -p "$DOWNLOAD_DIR"
    fi
    detect_os
    local arch
    arch="$(detect_arch)"
    log "Detected OS=$OS_KIND architecture=$arch channel=$CHANNEL"

    case "$OS_KIND" in
        windows) install_windows "$arch" ;;
        linux) install_linux "$arch" ;;
        macos) install_macos "$arch" ;;
        *) fail "Unsupported operating system: $OS_KIND" ;;
    esac

    if ((CREATED_TEMP_DIR == 1 && KEEP_DOWNLOAD == 0 && DOWNLOAD_ONLY == 0)); then
        rm -rf "$DOWNLOAD_DIR"
    fi
    log "Done."
}

main "$@"
