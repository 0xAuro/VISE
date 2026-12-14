#!/usr/bin/env bash
# VISE - VI Script Extender 1-Step Linux / SteamOS / PengVIn Installer.
#
# Supports:
#   - Native Linux runners (PengVIn native ELF, xmem, Linux Vesper) via LD_PRELOAD
#   - Proton / Wine runners on Linux (PengVIn run.sh, Windows forks under Wine/Proton)
#
# Delegates file verification, SHA-256 checks, backups, rollback, and manifests
# to tools/vise-manage.py (or scripts/vise-manage.py in a source checkout).

set -euo pipefail

SCRIPT_DIR="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd -P)"

usage() {
    cat <<'USAGE'
VISE - VI Script Extender (Linux / SteamOS / PengVIn Installer)

Usage:
  ./Install-VISE.sh                              Interactive menu (TTY) or auto-detect install
  ./Install-VISE.sh <runner_dir>                 Install / update VISE into <runner_dir>
  ./Install-VISE.sh --install [runner_dir]       Install / update VISE (auto-detects runner if omitted)
  ./Install-VISE.sh --doctor <runner_dir>        Verify installation, profiles, plugins, and vise.log
  ./Install-VISE.sh --uninstall <runner_dir>     Cleanly remove VISE files (keeps runner, saves, edits)

Options:
  -t, --target <dir>              Target runner directory (PengVIn, xmem, Vesper, or Proton runner root)
  -b, --bundle <path>             VISE bundle directory, .tar.gz (native Linux), or .zip (Proton/Wine)
  -p, --platform <auto|linux|windows>
                                  Target runtime layout (default: auto)
      --dry-run                   Preview planned file changes without modifying disk
      --force-config              Regenerate vise.ini (backs up existing vise.ini first)
      --no-trainer                Skip copying plugins/vise-menu.asi (Proton/Wine bundles)
      --json                      Emit machine-readable JSON from vise-manage
  -h, --help                      Show this help message

Examples:
  # PengVIn (Proton / Wine with run.sh — use VISE-Runner-Bundle-*-windows-x64.zip):
  ./Install-VISE.sh --install ~/Games/PengVIn
  cd ~/Games/PengVIn && ./run.sh play 'WINEDLLOVERRIDES=mmdevapi=b;d3dcompiler_47=n,b;xinput1_4=n,b;winemenubuilder.exe=d'

  # PengVIn / xmem (Native Linux ELF — use VISE-Linux-Runner-Bundle-*-linux-x64.tar.gz):
  ./Install-VISE.sh --install /opt/pengvin
  cd /opt/pengvin && LD_PRELOAD="$PWD/libvise_core.so" ./pengvin

Environment:
  PENGVIN_DIR                     Explicit PengVIn directory for automatic runner detection
  VISE_LINUX_RUNNERS_DIR          Extra search directory (or colon-separated list) for auto-detection
USAGE
}

die() {
    printf 'Error: %s\n' "$1" >&2
    exit "${2:-1}"
}

find_python3() {
    local candidate
    for candidate in python3 python; do
        if command -v "$candidate" >/dev/null 2>&1; then
            if "$candidate" -c 'import sys; sys.exit(0 if sys.version_info >= (3, 8) else 1)' >/dev/null 2>&1; then
                printf '%s' "$candidate"
                return 0
            fi
        fi
    done
    return 1
}

MANAGE_PY=""
if [ -f "${SCRIPT_DIR}/tools/vise-manage.py" ]; then
    MANAGE_PY="${SCRIPT_DIR}/tools/vise-manage.py"
elif [ -f "${SCRIPT_DIR}/vise-manage.py" ]; then
    MANAGE_PY="${SCRIPT_DIR}/vise-manage.py"
else
    die "Could not locate vise-manage.py next to Install-VISE.sh (expected tools/vise-manage.py). Extract the entire archive and retry." 2
fi

PYTHON_BIN="$(find_python3 || true)"
if [ -z "$PYTHON_BIN" ]; then
    die "Python 3.8+ is required. Install python3 (e.g. 'sudo pacman -S python' / 'sudo apt install python3') and retry." 1
fi

DEFAULT_BUNDLE=""
BUNDLE_KIND=""
if [ -f "${SCRIPT_DIR}/libvise_core.so" ]; then
    DEFAULT_BUNDLE="$SCRIPT_DIR"
    BUNDLE_KIND="linux"
elif [ -f "${SCRIPT_DIR}/vise_core.dll" ] && [ -f "${SCRIPT_DIR}/xinput1_4.dll" ]; then
    DEFAULT_BUNDLE="$SCRIPT_DIR"
    BUNDLE_KIND="windows"
fi

ACTION=""
TARGET_DIR=""
BUNDLE_PATH=""
PLATFORM="auto"
DRY_RUN=0
FORCE_CONFIG=0
NO_TRAINER=0
JSON_OUT=0
HAS_CLI_ARGS=0

if [ "$#" -gt 0 ]; then
    HAS_CLI_ARGS=1
fi

while [ "$#" -gt 0 ]; do
    case "$1" in
        --install|-i)
            ACTION="install"
            shift
            if [ "$#" -gt 0 ] && [[ "$1" != -* ]] && [ -z "$TARGET_DIR" ]; then
                TARGET_DIR="$1"
                shift
            fi
            ;;
        --uninstall|-u)
            ACTION="uninstall"
            shift
            if [ "$#" -gt 0 ] && [[ "$1" != -* ]] && [ -z "$TARGET_DIR" ]; then
                TARGET_DIR="$1"
                shift
            fi
            ;;
        --doctor|-d)
            ACTION="doctor"
            shift
            if [ "$#" -gt 0 ] && [[ "$1" != -* ]] && [ -z "$TARGET_DIR" ]; then
                TARGET_DIR="$1"
                shift
            fi
            ;;
        -t|--target)
            [ "$#" -ge 2 ] || die "Missing value for $1"
            TARGET_DIR="$2"
            shift 2
            ;;
        --target=*)
            TARGET_DIR="${1#*=}"
            shift
            ;;
        -b|--bundle)
            [ "$#" -ge 2 ] || die "Missing value for $1"
            BUNDLE_PATH="$2"
            shift 2
            ;;
        --bundle=*)
            BUNDLE_PATH="${1#*=}"
            shift
            ;;
        -p|--platform)
            [ "$#" -ge 2 ] || die "Missing value for $1"
            PLATFORM="$2"
            shift 2
            ;;
        --platform=*)
            PLATFORM="${1#*=}"
            shift
            ;;
        --dry-run)
            DRY_RUN=1
            shift
            ;;
        --force-config)
            FORCE_CONFIG=1
            shift
            ;;
        --no-trainer)
            NO_TRAINER=1
            shift
            ;;
        --json)
            JSON_OUT=1
            shift
            ;;
        -h|--help)
            usage
            exit 0
            ;;
        -*)
            die "Unknown option: $1 (use --help for usage)"
            ;;
        *)
            if [ -z "$TARGET_DIR" ]; then
                TARGET_DIR="$1"
                if [ -z "$ACTION" ]; then
                    ACTION="install"
                fi
                shift
            else
                die "Unexpected positional argument: $1 (use --help for usage)"
            fi
            ;;
    esac
done

case "$PLATFORM" in
    auto|linux|windows)
        ;;
    *)
        die "Invalid --platform '$PLATFORM' (expected auto, linux, or windows)."
        ;;
esac

resolve_bundle_arg() {
    if [ -n "$BUNDLE_PATH" ]; then
        printf '%s' "$BUNDLE_PATH"
    elif [ -n "$DEFAULT_BUNDLE" ]; then
        printf '%s' "$DEFAULT_BUNDLE"
    else
        printf ''
    fi
}

run_install() {
    local target="$1"
    local effective_bundle
    effective_bundle="$(resolve_bundle_arg)"

    local cmd=("$PYTHON_BIN" "$MANAGE_PY" install --platform "$PLATFORM")
    if [ -n "$target" ]; then
        cmd+=(--target "$target")
    fi
    if [ -n "$effective_bundle" ]; then
        cmd+=(--bundle "$effective_bundle")
    fi
    if [ "$DRY_RUN" -eq 1 ]; then
        cmd+=(--dry-run)
    fi
    if [ "$FORCE_CONFIG" -eq 1 ]; then
        cmd+=(--force-config)
    fi
    if [ "$NO_TRAINER" -eq 1 ]; then
        cmd+=(--no-trainer)
    fi
    if [ "$JSON_OUT" -eq 1 ]; then
        cmd+=(--json)
    fi

    "${cmd[@]}"
}

run_doctor() {
    local target="$1"
    [ -n "$target" ] || die "Specify a runner directory for --doctor (e.g. ./Install-VISE.sh --doctor ~/Games/PengVIn)."

    local cmd=("$PYTHON_BIN" "$MANAGE_PY" doctor --target "$target" --platform "$PLATFORM")
    if [ "$JSON_OUT" -eq 1 ]; then
        cmd+=(--json)
    fi
    "${cmd[@]}"
}

run_uninstall() {
    local target="$1"
    [ -n "$target" ] || die "Specify a runner directory for --uninstall (e.g. ./Install-VISE.sh --uninstall ~/Games/PengVIn)."

    local cmd=("$PYTHON_BIN" "$MANAGE_PY" uninstall --target "$target")
    if [ "$DRY_RUN" -eq 1 ]; then
        cmd+=(--dry-run)
    fi
    if [ "$JSON_OUT" -eq 1 ]; then
        cmd+=(--json)
    fi
    "${cmd[@]}"
}

strip_path_quotes() {
    local raw="$1"
    # Trim leading/trailing whitespace and matching single/double quotes (drag-and-drop friendly).
    raw="${raw#"${raw%%[![:space:]]*}"}"
    raw="${raw%"${raw##*[![:space:]]}"}"
    if [ "${#raw}" -ge 2 ]; then
        if { [ "${raw:0:1}" = '"' ] && [ "${raw: -1}" = '"' ]; } || \
           { [ "${raw:0:1}" = "'" ] && [ "${raw: -1}" = "'" ]; }; then
            raw="${raw:1:${#raw}-2}"
        fi
    fi
    # Expand leading ~/
    if [[ "$raw" == "~/"* ]]; then
        raw="${HOME}/${raw#~/}"
    elif [ "$raw" = "~" ]; then
        raw="$HOME"
    fi
    printf '%s' "$raw"
}

interactive_menu() {
    local bundle_label="auto-discover (checkout / --bundle)"
    if [ "$BUNDLE_KIND" = "linux" ]; then
        bundle_label="Native Linux LD_PRELOAD bundle (${DEFAULT_BUNDLE})"
    elif [ "$BUNDLE_KIND" = "windows" ]; then
        bundle_label="Windows / Proton / Wine bundle (${DEFAULT_BUNDLE})"
    fi

    printf '\n'
    printf '======================================================================\n'
    printf '  VISE - VI Script Extender (Linux / SteamOS / PengVIn Installer)\n'
    printf '======================================================================\n'
    printf '  Bundle : %s\n' "$bundle_label"
    printf '  Guide  : https://letilav0.github.io/VISE/\n\n'
    printf '  [1] Install / Update VISE   (PengVIn, xmem, Linux Vesper, Proton/Wine)\n'
    printf '  [2] Run Diagnostics         (vise-manage doctor)\n'
    printf '  [3] Uninstall VISE          (clean removal; keeps runner & saves)\n'
    printf '  [Q] Quit\n\n'

    local choice=""
    printf '  Select an option [1/2/3/Q]: '
    IFS= read -r choice || return 0
    case "$choice" in
        1)
            local raw_target=""
            printf '\n  Enter runner folder (e.g. ~/Games/PengVIn or /opt/xmem),\n'
            printf '  or press Enter to auto-detect: '
            IFS= read -r raw_target || return 0
            raw_target="$(strip_path_quotes "$raw_target")"
            run_install "$raw_target"
            ;;
        2)
            local raw_target=""
            printf '\n  Enter runner folder to diagnose: '
            IFS= read -r raw_target || return 0
            raw_target="$(strip_path_quotes "$raw_target")"
            run_doctor "$raw_target"
            ;;
        3)
            local raw_target=""
            printf '\n  Enter runner folder to uninstall VISE from: '
            IFS= read -r raw_target || return 0
            raw_target="$(strip_path_quotes "$raw_target")"
            run_uninstall "$raw_target"
            ;;
        q|Q|"")
            printf '  Bye.\n'
            return 0
            ;;
        *)
            die "Unrecognized selection '$choice'."
            ;;
    esac
}

if [ "$HAS_CLI_ARGS" -eq 0 ] && [ -t 0 ] && [ -t 1 ]; then
    interactive_menu
    exit $?
fi

if [ -z "$ACTION" ]; then
    ACTION="install"
fi

case "$ACTION" in
    install)
        run_install "$TARGET_DIR"
        ;;
    doctor)
        run_doctor "$TARGET_DIR"
        ;;
    uninstall)
        run_uninstall "$TARGET_DIR"
        ;;
    *)
        die "Unsupported action '$ACTION'."
        ;;
esac
