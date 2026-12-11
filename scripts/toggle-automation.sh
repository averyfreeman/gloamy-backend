#!/usr/bin/env bash
set -euo pipefail

mode="${1:-status}"
repo_root="$(cd "$(dirname "$0")/.." && pwd)"
cd "$repo_root"

toggle_files() {
  local action="$1"
  local files=(.github/workflows/*.yml .github/workflows/*.yml.disabled .github/dependabot.yml .github/dependabot.yml.disabled)
  for f in "${files[@]}"; do
    [[ -e "$f" ]] || continue
    if [[ "$action" == "disable" && "$f" != *.disabled ]]; then
      git mv "$f" "$f.disabled"
    elif [[ "$action" == "enable" && "$f" == *.disabled ]]; then
      git mv "$f" "${f%.disabled}"
    fi
  done
}

case "$mode" in
  disable|enable)
    toggle_files "$mode"
    ;;
  status)
    ls -1 .github/workflows/*.yml .github/workflows/*.yml.disabled .github/dependabot.yml .github/dependabot.yml.disabled 2>/dev/null || true
    ;;
  *)
    echo "Usage: $0 {disable|enable|status}" >&2
    exit 1
    ;;
esac
