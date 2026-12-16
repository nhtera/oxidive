#!/bin/sh
# Run one task with the real planner and print every step on one line.
# Usage: scripts/run_detail.sh "task" [extra run args]. Needs GEMINI_API_KEY.
B="$(cd "$(dirname "$0")/.." && pwd)/target/release/oxidive-core"
T="$1"; shift
"$B" run --task "$T" --mode act --speed fast "$@" 2>&1 | python3 -I "$(dirname "$0")/step_lines.py"
