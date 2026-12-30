#!/usr/bin/env bash
# Extracts the release tarball in a temp dir, starts the launcher and checks the UI and an authenticated API call.
set -euo pipefail
cd "$(dirname "$0")/.."
tarball="$(ls -t dist/rig-*.tar.gz | head -1)"
tmp="$(mktemp -d)"
trap 'kill "${pid:-0}" 2>/dev/null || true; rm -rf "$tmp"' EXIT
tar -C "$tmp" -xzf "$tarball"
launcher="$(ls -d "$tmp"/rig-*/)rig"
port=$((20000 + RANDOM % 20000))
RIG_DIR="$tmp/data" "$launcher" --port "$port" >"$tmp/log" 2>&1 &
pid=$!
for _ in $(seq 1 30); do [ -s "$tmp/data/.rig/token" ] && break; sleep 1; done
[ -s "$tmp/data/.rig/token" ] || { echo "FAIL: no token"; cat "$tmp/log"; exit 1; }
base="http://127.0.0.1:$port"; token="$(cat "$tmp/data/.rig/token")"
curl -sf "$base/" | grep -q 'name="rig-token"' || { echo "FAIL: UI not served"; exit 1; }
echo "ok: UI served"
curl -sf -H "Authorization: Bearer $token" "$base/api/health" >/dev/null || { echo "FAIL: health"; exit 1; }
echo "ok: authenticated API"
[ "$(curl -s -o /dev/null -w '%{http_code}' "$base/api/boards")" = 401 ] || { echo "FAIL: API open without token"; exit 1; }
echo "ok: API rejects a missing token"
dir="$(ls -d "$tmp"/rig-*/)"
[ -s "$dir/INSTALL.md" ] || { echo "FAIL: no INSTALL.md in the tarball"; exit 1; }
echo "ok: INSTALL.md shipped"
# the commands docs/install.md tells a user to run, exactly as written (no RIG_WASM: the core sits next to rig.mjs)
cd "$dir"
cat >"$tmp/board.json" <<'J'
{"schema":1,"id":"smoke","name":"Smoke","rev":0,"slots":[{"id":"s1","module":"diode-clipper@1","bypass":false,"params":{}}]}
J
node rig.mjs render --rig-dir "$tmp/data" --board "$tmp/board.json" --input test --seconds 1 --out "$tmp/out.wav" >"$tmp/render.log" 2>&1 \
  || { echo "FAIL: render"; cat "$tmp/render.log"; exit 1; }
[ -s "$tmp/out.wav" ] || { echo "FAIL: no wav"; exit 1; }
echo "ok: render through the WASM core, no environment set"
node rig.mjs --help 2>&1 | grep -q "rig render" || { echo "FAIL: --help"; exit 1; }
echo "ok: --help lists the commands"
