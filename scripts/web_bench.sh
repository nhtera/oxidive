#!/bin/sh
# Chrome link bench with no model and no Mac: the whole engine loop with a
# stand-in planner and a pretend screen, against a real headless Chromium
# with WebMCP on, over the pages in assets/webbench. 25 task/path pairs,
# 3 runs each, then the cost of each look with the link on.
# Usage: scripts/web_bench.sh [path to chrome]   (Linux or macOS)
set -eu
ROOT=$(cd "$(dirname "$0")/.." && pwd)
CHROME=${1:-${CHROME:-$(command -v chromium || command -v google-chrome || echo "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome")}}
PORT=${PORT:-8765}; CDP=${CDP:-9333}
PROFILE=$(mktemp -d)
(cd "$ROOT/assets/webbench" && python3 -m http.server "$PORT" --bind 127.0.0.1 >/dev/null 2>&1) & SERVER=$!
"$CHROME" --headless=new --no-sandbox --no-first-run --remote-debugging-port="$CDP" --enable-features=WebMCP \
    --user-data-dir="$PROFILE" "http://127.0.0.1:$PORT/shop.html" >/dev/null 2>&1 & BROWSER=$!
trap 'kill $SERVER $BROWSER 2>/dev/null; rm -rf "$PROFILE"' EXIT
sleep 3
cd "$ROOT"
OXIDIVE_LINK_SOCK="$PROFILE/link.sock" OXIDIVE_CDP="http://127.0.0.1:$CDP" OXIDIVE_WEBBENCH="http://127.0.0.1:$PORT" \
    cargo test -p oxidive-core --release web_bench -- --ignored --nocapture 2>&1 | grep -E '^\||^Look overhead|^  |panicked'
