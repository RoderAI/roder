#!/usr/bin/env bash
# Roder installer. Read at https://dl.roder.sh/install
set -euo pipefail

main() {
  local product=DEFAULT_PRODUCT dry=0 os cpu driver=auto distro=""
  for option in "$@"; do
    case "$option" in
      cli|flash|both) product=$option ;;
      --arch) driver=pacman ;;
      --apt) driver=apt ;;
      --mac) driver=mac ;;
      --portable) driver=portable ;;
      --dry-run) dry=1 ;;
      -h|--help) echo 'Usage: bash install [cli|flash|both] [--arch|--apt|--mac|--portable] [--dry-run]'; return ;;
      *) echo "Unknown option: $option" >&2; return 2 ;;
    esac
  done
  os=$(uname -s)
  cpu=$(uname -m)
  case "$os-$cpu" in
    Darwin-arm64)
      [[ $driver == auto || $driver == mac ]] || { echo "Select macOS or auto-detect." >&2; return 2; }
      driver=mac ;;
    Linux-x86_64|Linux-aarch64|Linux-arm64)
      [[ $driver != mac ]] || { echo "Select Linux or auto-detect." >&2; return 2; }
      if [[ -r /etc/os-release ]]; then
        distro=$(
          # shellcheck source=/dev/null
          . /etc/os-release
          echo "${ID:-} ${ID_LIKE:-}"
        )
      fi
      if [[ $driver == auto ]]; then
        case " $distro " in
          *" arch "*|*" archarm "*|*" manjaro "*) driver=pacman ;;
          *" debian "*|*" ubuntu "*) driver=apt ;;
          *) driver=portable ;;
        esac
      fi ;;
    *) echo "Unsupported platform: $os $cpu. See https://roder.sh/docs/" >&2; return 1 ;;
  esac
  local -a packages=()
  [[ $product == flash ]] || packages+=(roder)
  [[ $product == cli ]] || packages+=(roder-flash)
  local accent="" reset=""
  if [[ -t 2 && -z ${NO_COLOR:-} ]]; then accent=$'\033[38;5;202m'; reset=$'\033[0m'; fi
  printf '\n%s◆ Roder%s  ·  %s %s\n' "$accent" "$reset" "$os" "$cpu" >&2
  if [[ $driver == pacman ]]; then
    echo "  ${packages[*]} → pacman (sudo)" >&2
  else
    if [[ $product != flash ]]; then echo "  roder → ${RODER_INSTALL_DIR:-$HOME/.local/bin}" >&2; fi
    if [[ $product != cli ]]; then
      case "$driver" in
        mac) echo "  Roder Flash → ~/Applications" >&2 ;;
        apt) echo "  Roder Flash → Roder APT repository (sudo)" >&2 ;;
        portable) echo "  Roder Flash → ~/.local/bin/roder-flash" >&2 ;;
      esac
    fi
  fi
  if ((dry)); then return 0; fi
  command -v curl >/dev/null || { echo 'Install curl first.' >&2; return 1; }
  if [[ $driver == apt && $product != cli ]] && ! command -v dpkg >/dev/null; then
    echo 'No dpkg found. Try --portable.' >&2
    return 1
  fi
  tmp=$(mktemp -d)
  trap 'rm -rf "$tmp"' EXIT
  if [[ $driver == pacman ]]; then
    command -v pacman >/dev/null || { echo 'No pacman found. Try --portable.' >&2; return 1; }
    if ! ( : </dev/tty ) 2>/dev/null; then
      echo 'Run in an interactive terminal to confirm the pacman installation.' >&2
      return 1
    fi
    python3 -c 'import sys; sys.exit(sys.version_info < (3, 11))' 2>/dev/null || { echo 'Install Python 3.11+ or use --portable.' >&2; return 1; }
    cat >"$tmp/arch.py" <<'ARCH'
# ARCH_INSTALLER
ARCH
    python3 "$tmp/arch.py" "${packages[@]}" </dev/tty
  else
    if [[ $product != flash ]]; then
      bash -s <<'CLI'
# CLI_INSTALLER
CLI
    fi
    if [[ $product != cli ]]; then
      case "$driver" in
        mac)
          mkdir -p "$HOME/Applications"
          if [[ -e "/Applications/Roder Flash.app" || -e "$HOME/Applications/Roder Flash.app" ]]; then
            echo "Roder Flash already installed. Choose Check for Updates in Flash." >&2
          else
            curl --proto '=https' -fsSL --retry 2 https://dl.roder.sh/install/mac.zip -o "$tmp/app.zip"
            ditto -x -k "$tmp/app.zip" "$tmp"
            codesign --verify --deep --strict -R='identifier "sh.roder.workspace" and anchor apple generic and certificate leaf[subject.OU] = "7UNZ734ZYN" and notarized' "$tmp/Roder Flash.app"
            mv "$tmp/Roder Flash.app" "$HOME/Applications/"
          fi ;;
        apt|portable)
          local path=flash
          if [[ $driver == apt ]]; then path=apt; fi
          curl --proto '=https' -fsSL --retry 2 "https://roder.sh/$path/install.sh" -o "$tmp/flash.sh"
          sh "$tmp/flash.sh" ;;
      esac
    fi
  fi
  printf '%s✓ Ready%s  ·  %s\n' "$accent" "$reset" "${packages[*]}" >&2
}
main "$@"
