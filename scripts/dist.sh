#!/usr/bin/env bash
# Builds dist/rig-<version>-<os>-<arch>.tar.gz: the daemon, the web UI, the WASM core and a launcher.
# The only thing the user needs is Node (the version the daemon was built for).
set -euo pipefail
cd "$(dirname "$0")/.."

version="${RIG_VERSION:-$(git describe --tags --always 2>/dev/null || echo dev)}"
name="rig-${version}-$(uname -s | tr A-Z a-z)-$(uname -m)"
out="dist/$name"

cargo build -p rig-core --target wasm32-unknown-unknown --release
pnpm --filter @rig/web build
pnpm --filter @rig/daemon build

rm -rf "$out" "$out.tar.gz"
mkdir -p "$out"
cp packages/daemon/dist/rig.mjs packages/daemon/dist/sandbox.mjs "$out/"
cp target/wasm32-unknown-unknown/release/rig_core.wasm "$out/"
cp -r apps/web/dist "$out/web"
cp scripts/dist-launcher.sh "$out/rig"
chmod +x "$out/rig"
[ -f docs/install.md ] && cp docs/install.md "$out/INSTALL.md"

tar -C dist -czf "$out.tar.gz" "$name"
(cd dist && sha256sum "$name.tar.gz" > "$name.tar.gz.sha256")
echo "built $out.tar.gz"
