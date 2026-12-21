#!/usr/bin/env bash
# Opens the plugin editor in a bare Xvfb (standalone wrapper, dummy audio), drives it with mouse events and
# saves docs/img/plugin-editor.png. Needs the X11/GL/ALSA/JACK dev packages (see docs/install.md "Build").
set -euo pipefail
cd "$(dirname "$0")/.."
cargo build --release --features editor,standalone --bin rig-standalone --manifest-path plugins/rig-plugin/Cargo.toml
out="$(mktemp -d)"
display=:$((90 + RANDOM % 9))
Xvfb "$display" -screen 0 1000x600x24 >/dev/null 2>&1 &
xvfb=$!
trap 'kill "${app:-0}" "$xvfb" 2>/dev/null || true; rm -rf "$out"' EXIT
sleep 1
export DISPLAY="$display"
plugins/rig-plugin/target/release/rig-standalone --backend dummy >"$out/app.log" 2>&1 &
app=$!
rc=0
python3 -I scripts/plugin-shot.py "$out/shot" || rc=$?
python3 -I -c "
from PIL import Image
Image.open('$out/shot-after.png').crop((0, 0, 720, 360)).save('docs/img/plugin-editor.png')"
echo "wrote docs/img/plugin-editor.png"
exit "$rc"
