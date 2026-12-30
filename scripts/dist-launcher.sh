#!/bin/sh
# Starts the rig from an extracted release. Files live in $RIG_DIR (default ~/.local/share/guitar-rig).
here="$(cd "$(dirname "$0")" && pwd)"
command -v node >/dev/null 2>&1 || { echo "Node 24 or newer is required: https://nodejs.org" >&2; exit 1; }
major="$(node -p 'process.versions.node.split(".")[0]')"
[ "$major" -ge 24 ] || { echo "Node 24 or newer is required (found $(node -v))" >&2; exit 1; }
export RIG_WASM="$here/rig_core.wasm"
dir="${RIG_DIR:-${XDG_DATA_HOME:-$HOME/.local/share}/guitar-rig}"
mkdir -p "$dir"
exec node "$here/rig.mjs" serve --web-dir "$here/web" --rig-dir "$dir" "$@"
