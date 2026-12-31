#!/usr/bin/env bash
set -euo pipefail

here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
repo="$(cd "$here/.." && pwd)"
wheel_dir=""
version=""
output=""
while [ "$#" -gt 0 ]; do
  case "$1" in
    --wheel-dir) wheel_dir="$2"; shift 2 ;;
    --version) version="$2"; shift 2 ;;
    --output) output="$2"; shift 2 ;;
    -h|--help)
      echo "Usage: desktop-rune/build-app.sh [--wheel-dir DIR] [--version VERSION] [--output PATH]"
      exit 0
      ;;
    *) echo "Error: Unknown option '$1'." >&2; exit 2 ;;
  esac
done

if [ -z "$version" ]; then
  version="$(sed -nE 's/^version = "([^"]+)"/\1/p' "$repo/pyproject.toml" | head -n 1)"
fi
if [ -z "$version" ]; then
  echo "Error: Could not read the project version from $repo/pyproject.toml." >&2
  exit 1
fi

tmp="$(mktemp -d "${TMPDIR:-/tmp}/bud-app.XXXXXX")"
cleanup() {
  rm -rf "$tmp"
}
trap cleanup EXIT

if [ -z "$wheel_dir" ]; then
  wheel_dir="$tmp/wheel"
  mkdir -p "$wheel_dir"
  (cd "$repo" && uv build --wheel --out-dir "$wheel_dir" && uv export --locked --no-dev --no-emit-project -q -o "$wheel_dir/constraints.txt")
fi
wheel="$(find "$wheel_dir" -maxdepth 1 -name 'bud-*.whl' | sort | head -n 1)"
if [ -z "$wheel" ]; then
  echo "Error: Missing bud wheel in $wheel_dir." >&2
  exit 1
fi

if [ -z "$output" ]; then
  output="$here/build/Bud.app"
fi
rm -rf "$output"
mkdir -p "$output/Contents/MacOS" "$output/Contents/Resources"

export PATH="$HOME/.cargo/bin:$PATH"
if [ -d "$here/.cargo" ]; then
  export PATH="$here/.cargo:$PATH"
fi
echo "Building bud-rune..."
(cd "$here" && cargo build --release --locked)
cp "$here/target/release/bud-rune" "$output/Contents/MacOS/bud"
chmod 755 "$output/Contents/MacOS/bud"

python_dir="$tmp/python"
uv python install --no-bin --install-dir "$python_dir" 3.14
python_bin="$(find "$python_dir" -maxdepth 4 -type f -name 'python3.14' | sort | head -n 1)"
if [ -z "$python_bin" ]; then
  python_bin="$(find "$python_dir" -maxdepth 4 -type f -name 'python3' | sort | head -n 1)"
fi
if [ -z "$python_bin" ]; then
  echo "Error: Could not locate a standalone Python 3.14 install." >&2
  exit 1
fi
python_bin="$(python3 -c 'import os, sys; print(os.path.realpath(sys.argv[1]))' "$python_bin")"
python_root="$(dirname "$(dirname "$python_bin")")"

runtime="$output/Contents/Resources/runtime"
mkdir -p "$runtime/src" "$runtime/python"
python3 - "$python_root" "$runtime/python" <<'PY'
import shutil
import sys

shutil.copytree(sys.argv[1], sys.argv[2], symlinks=False, dirs_exist_ok=True)
PY

runtime_python=""
for candidate in "$runtime/python/bin/python3.14" "$runtime/python/bin/python3" "$runtime/python/bin/python"; do
  if [ -x "$candidate" ]; then
    runtime_python="$candidate"
    break
  fi
done
if [ -z "$runtime_python" ]; then
  echo "Error: Bundled Python executable not found." >&2
  exit 1
fi
if otool -L "$runtime_python" | grep -Eq '(/opt/homebrew|/usr/local)'; then
  echo "Error: Bundled Python links outside the app bundle." >&2
  exit 1
fi

pip_args=(--no-config --python "$runtime_python" --break-system-packages --link-mode=copy)
if [ -f "$wheel_dir/constraints.txt" ]; then
  pip_args+=(--constraint "$wheel_dir/constraints.txt")
fi
pip_args+=("$wheel")
uv pip install "${pip_args[@]}"

python3 - "$wheel" "$runtime/src" <<'PY'
import sys
import zipfile
from pathlib import Path

wheel = Path(sys.argv[1])
dest = Path(sys.argv[2])
with zipfile.ZipFile(wheel) as archive:
    for info in archive.infolist():
        name = Path(info.filename)
        if name.parts and name.parts[0] == "bud" and ".." not in name.parts:
            archive.extract(info, dest)
PY

PYTHONPATH="$runtime/src" "$runtime_python" -c 'import bud, fastapi, uvicorn; print(f"runtime: bud {bud.__version__}")'

links="$(find "$output" -type l -print -quit)"
if [ -n "$links" ]; then
  echo "Error: App bundle contains a symbolic link: $links" >&2
  exit 1
fi

cp "$here/Info.plist" "$output/Contents/Info.plist"
/usr/libexec/PlistBuddy -c "Set :CFBundleShortVersionString $version" "$output/Contents/Info.plist"
cp "$here/assets/AppIcon.icns" "$output/Contents/Resources/AppIcon.icns"

chmod -R u+w "$output"
xattr -cr "$output"
identity="${BUD_SIGN_ID:-bud companion (local)}"
if security find-identity -p codesigning 2>/dev/null | grep -qF "\"$identity\""; then
  sign="$identity"
else
  sign="-"
fi
codesign --force --deep --sign "$sign" "$output"
codesign --verify --deep --strict "$output"
echo "built $output"
