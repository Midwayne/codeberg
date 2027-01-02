#!/usr/bin/env bash
# Build machines only: add optional runtime binaries/libraries to a `make dist`
# tree and produce a release tarball (pure-Rust, zero bundled Node.js).
set -euo pipefail

repo="$(cd "$(dirname "$0")/.." && pwd)"
dist="${1:-$repo/dist}"
output="${2:-$repo/build/release}"
version=$(tr -d '\n' < "$repo/VERSION")
os=$(uname -s | tr '[:upper:]' '[:lower:]')
case "$(uname -m)" in
    arm64|aarch64) arch=arm64 ;;
    x86_64) arch=x64 ;;
    *) echo 'Unsupported release architecture' >&2; exit 1 ;;
esac
case "$os-$arch" in
    darwin-arm64|darwin-x64|linux-x64) ;;
    *) echo 'Unsupported release platform' >&2; exit 1 ;;
esac

mkdir -p "$dist/libexec/bin" "$dist/libexec/lib" "$dist/licenses" "$output"
cp "$repo/LICENSE" "$dist/licenses/codeberg.txt"

if rg_bin="$(command -v rg 2>/dev/null)"; then
    cp -L "$rg_bin" "$dist/libexec/bin/rg"
    if [[ -z "${RIPGREP_LICENSE:-}" && "$os" == darwin ]]; then
        RIPGREP_LICENSE="$(brew --prefix ripgrep)/COPYING"
    fi
    rg_license="${RIPGREP_LICENSE:-/usr/share/doc/ripgrep/copyright}"
    if [[ -f "$rg_license" ]]; then
        cp "$rg_license" "$dist/licenses/ripgrep.txt"
    fi
else
    echo 'Missing required ripgrep (rg) on PATH' >&2
    exit 1
fi

# Older updaters check for an executable at this path before switching releases.
compat="$dist/libexec/core/build/bin/cberg-index"
cat > "$compat" <<'SH'
#!/bin/sh
if [ "$1" = --capabilities ]; then
    exec "$(dirname "$0")/codeberg-d" --capabilities
fi
echo 'Indexing is part of codeberg-d. Start codeberg instead.' >&2
exit 1
SH
chmod +x "$compat"

if [[ -n "${CODEBERG_ORT_DIR:-}" ]]; then
    if [[ "$os" == darwin ]]; then
        cp -L "$CODEBERG_ORT_DIR"/capi/libonnxruntime.*.dylib "$dist/libexec/lib/libonnxruntime.dylib"
    else
        cp -L "$CODEBERG_ORT_DIR"/capi/libonnxruntime.so.* "$dist/libexec/lib/libonnxruntime.so"
    fi
    cp "$CODEBERG_ORT_DIR/LICENSE" "$dist/licenses/onnxruntime.txt"
    cp "$CODEBERG_ORT_DIR/ThirdPartyNotices.txt" "$dist/licenses/onnxruntime-third-party.txt"
fi

python3 - "$repo" "$dist/licenses" <<'PYLICENSE'
from pathlib import Path
import json
import shutil
import subprocess
import sys

host = subprocess.check_output(["rustc", "-vV"], text=True).split("host: ")[1].splitlines()[0]
metadata = json.loads(subprocess.check_output(
    ["cargo", "metadata", "--format-version", "1", "--all-features", "--locked", "--filter-platform", host],
    cwd=sys.argv[1]))
for package in metadata["packages"]:
    source = Path(package["manifest_path"]).parent
    if not package["source"]:
        continue
    destination = Path(sys.argv[2]) / "rust" / (package["name"] + "-" + package["version"])
    destination.mkdir(parents=True, exist_ok=True)
    (destination / "metadata.json").write_text(json.dumps({k: package[k] for k in ("name", "version", "license", "repository")}))
    for path in source.rglob("*"):
        if path.is_file() and path.name.upper().startswith(("LICENSE", "COPYING", "NOTICE")):
            target = destination / path.relative_to(source)
            target.parent.mkdir(parents=True, exist_ok=True)
            shutil.copy2(path, target)
PYLICENSE

python3 "$repo/scripts/bundle-libraries.py" "$dist"
asset="codeberg-$version-$os-$arch.tar.gz"
tar -czf "$output/$asset" -C "$dist" .
(cd "$output" && shasum -a 256 "$asset" > "$asset.sha256")
printf '✓ release asset: %s/%s\n' "$output" "$asset"
