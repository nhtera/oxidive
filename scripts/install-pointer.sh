#!/bin/bash
# One-click install of the local pointing model (Holo 3.1 0.8B on MLX).
# Everything goes into ~/Library/Application Support/Oxidive/pointer: a copy
# of uv (checked against its published SHA-256), a Python it manages, the
# mlx-vlm package and the model. Prints "STEP <text>" lines for the app and
# "CMD <command>" at the end. Remove the folder to uninstall.
set -euo pipefail
POINTER_PY="$1"
DIR="$HOME/Library/Application Support/Oxidive/pointer"
MODEL="mlx-community/Holo-3.1-0.8B-8bit"
mkdir -p "$DIR"
cd "$DIR"
[ "$(uname -m)" = "arm64" ] || { echo "ERROR The pointing model needs an Apple silicon Mac."; exit 1; }

if [ ! -x "$DIR/uv" ]; then
  echo "STEP Downloading the Python installer (uv)…"
  base="https://github.com/astral-sh/uv/releases/latest/download/uv-aarch64-apple-darwin.tar.gz"
  curl -fsSL -o uv.tar.gz "$base"
  curl -fsSL -o uv.tar.gz.sha256 "$base.sha256"
  want=$(awk '{print $1}' uv.tar.gz.sha256)
  got=$(shasum -a 256 uv.tar.gz | awk '{print $1}')
  [ "$want" = "$got" ] || { echo "ERROR The download did not match its checksum."; exit 1; }
  tar -xzf uv.tar.gz --strip-components 1 uv-aarch64-apple-darwin/uv
  rm -f uv.tar.gz uv.tar.gz.sha256
fi
# The model goes to the usual Hugging Face cache, so a copy that is already
# there is reused. No package cache is kept.
export UV_PYTHON_INSTALL_DIR="$DIR/python" UV_NO_CACHE=1
need=2600
ls "$HOME/.cache/huggingface/hub" 2>/dev/null | grep -q "Holo-3.1-0.8B-8bit" && need=1000
[ -x "$DIR/venv/bin/python" ] && need=$((need - 800))
free=$(df -m "$HOME" | awk 'NR==2 {print $4}')
[ "$free" -ge "$need" ] || { echo "ERROR Not enough free disk space: about $((need / 1000 + 1)) GB is needed, $((free / 1000)) GB is free."; exit 1; }

echo "STEP Setting up Python…"
[ -x "$DIR/venv/bin/python" ] || ./uv venv -q --python 3.12 "$DIR/venv"
echo "STEP Installing MLX (about 700 MB)…"
./uv pip install -q --python "$DIR/venv/bin/python" mlx-vlm pillow
echo "STEP Downloading the model (about 1 GB, skipped if already downloaded)…"
"$DIR/venv/bin/python" -c "from huggingface_hub import snapshot_download; snapshot_download('$MODEL')" >/dev/null 2>&1 || { echo "ERROR The model download failed. Check the internet connection and free disk space."; exit 1; }
cp "$POINTER_PY" "$DIR/pointer.py"

echo "STEP Loading the model once to check it…"
out=$("$DIR/venv/bin/python" "$DIR/pointer.py" </dev/null 2>/dev/null | head -1) || true
echo "$out" | grep -q '"ready"' || { echo "ERROR The model was installed but did not start."; exit 1; }
echo "CMD \"$DIR/venv/bin/python\" \"$DIR/pointer.py\""
