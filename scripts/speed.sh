#!/bin/sh
# Time a fixed four-step System Settings task under different frame settings.
# Needs GEMINI_API_KEY. Moves the mouse.  Usage: scripts/speed.sh [runs]
set -u
B="$(cd "$(dirname "$0")/.." && pwd)/target/release/oxidive-core"
TASK="Open Wi-Fi, then Network, then Battery, then General, in System Settings, one at a time, checking the screen after each."
for variant in "768 response" "512 response" "768 stream" "512 stream"; do
  set -- $variant
  for i in $(seq 1 "${RUNS:-1}"); do
    open -a "System Settings"; sleep 1.5
    out=$("$B" run --task "$TASK" --mode act --speed fast --width "$1" --frame-in "$2" 2>&1)
    echo "$out" | python3 -I "$(dirname "$0")/summarize_run.py" "$1" "$2"
  done
done
