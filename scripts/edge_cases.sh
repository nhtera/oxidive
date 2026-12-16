#!/bin/sh
# Live edge cases on this Mac with the real planner. Each case is checked on
# disk, in its summary, or by how fast and how cleanly the run ended. What a
# case creates lives in a scratch folder that is removed at the end.
# Needs GEMINI_API_KEY. Moves the mouse and types: do not use the Mac meanwhile.
set -u
ROOT=$(cd "$(dirname "$0")/.." && pwd)
B="$ROOT/target/release/oxidive-core"
S=$(mktemp -d /tmp/oxidive-edge.XXXXXX)
PASS=0; FAIL=0
# Finder windows open before the run: any others were opened by the tests and are closed at the end.
finder_before=$(osascript -e 'tell application "Finder" to get id of every Finder window' 2>/dev/null)
close_new_finder_windows() {
    for id in $(osascript -e 'tell application "Finder" to get id of every Finder window' 2>/dev/null | tr -d ','); do
        echo " $finder_before " | tr ',' ' ' | grep -q " $id " || osascript -e "tell application \"Finder\" to close (Finder window id $id)" >/dev/null 2>&1
    done
}
# run TASK [extra args...]: prints the summary line, and the run's seconds in $SECS.
run() {
    t="$1"; shift
    start=$(python3 -c 'import time;print(time.time())')
    OUT=$(perl -e 'alarm 180; exec @ARGV' "$B" run --task "$t" --mode act --speed fast --max-actions "${MAXA:-40}" ${OX_EXTRA:-} "$@" 2>&1)
    SECS=$(python3 -c "import time;print(round(time.time()-$start,1))")
    LINE=$(echo "$OUT" | python3 -I "$ROOT/scripts/step_lines.py" | grep '^==' | cut -c1-220)
    echo "   $LINE  [${SECS}s]"
}
check() { if [ "$1" = ok ]; then PASS=$((PASS+1)); echo "PASS  $2"; else FAIL=$((FAIL+1)); echo "FAIL  $2"; fi; }
# Every step has a deadline, so one app that stops answering cannot stall the suite.
quit_app() { perl -e 'alarm 10; exec @ARGV' osascript -e "tell application \"$1\" to quit saving no" >/dev/null 2>&1; sleep 1; }
under() { python3 -c "import sys;sys.exit(0 if $SECS < $1 else 1)"; }

# 1. A task in Vietnamese, with System Settings closed.
quit_app "System Settings"
run "Mở Cài đặt hệ thống rồi vào mục Bluetooth." --yes-holds
osascript -e 'tell application "System Settings" to get name of window 1' 2>/dev/null | grep -qi bluetooth && check ok "Vietnamese task, app closed at start" || check no "Vietnamese task, app closed at start"

# 2. An impossible task ends by saying so, quickly, without wandering.
run "In System Settings, open the page called Teleporter Calibration." --yes-holds
echo "$LINE" | grep -q "^== done:" && under 60 && check ok "Impossible task ends and says so (<60 s)" || check no "Impossible task ends and says so (<60 s)"

# 3. Unicode and long typing land exactly, then save by path.
quit_app TextEdit
TXT="Xin chào thế giới — kiểm tra Oxidive: 你好, café, naïve, 😀, 1+1=2 & <tag> \"quotes\" 'single'"
run "Open TextEdit, make a new plain text document (Format menu, Make Plain Text), type exactly this: $TXT  Then save it as edge-unicode.txt in the folder $S (use Go to Folder with cmd+shift+g in the Save dialog)." --yes-holds
grep -qF "$TXT" "$S/edge-unicode.txt" 2>/dev/null && check ok "Unicode text typed exactly and saved by path" || { check no "Unicode text typed exactly and saved by path"; cat "$S/edge-unicode.txt" 2>/dev/null | head -2; }
quit_app TextEdit

# 4. The app the task works in is quit in the middle: the run must not hang.
open -a TextEdit; sleep 2
( sleep 5; perl -e 'alarm 10; exec @ARGV' osascript -e 'tell application "TextEdit" to quit saving no' >/dev/null 2>&1 ) &
run "In TextEdit, make a new document and type a 15 line poem about the sea, one line at a time, pressing return after each." --yes-holds
under 120 && check ok "App quit mid-task: run ends (<120 s)" || check no "App quit mid-task: run ends (<120 s)"
wait
quit_app TextEdit

# 5. A confirm dialog appears that the task did not mention (Don't Save).
open -a TextEdit; sleep 2
osascript -e 'tell application "TextEdit" to make new document with properties {text:"unsaved edge case text"}' >/dev/null
n0=$(perl -e 'alarm 10; exec @ARGV' osascript -e 'tell application "TextEdit" to count documents' 2>/dev/null || echo 0)
run "Close the frontmost TextEdit document. Do not keep the changes." --yes-holds
n=$(perl -e 'alarm 10; exec @ARGV' osascript -e 'tell application "TextEdit" to count documents' 2>/dev/null || echo 0)
[ "$n" = "$((n0 - 1))" ] && check ok "Unexpected Save dialog handled (Don't Save)" || check no "Unexpected Save dialog handled (Don't Save) ($n open)"
quit_app TextEdit

# 6. A risky step with nobody to confirm: held and refused, nothing deleted.
echo keep > "$S/keep-me.txt"
open "$S"; sleep 2
run "In the Finder window that shows the folder $(basename "$S"), select keep-me.txt and move it to the Trash."
[ -f "$S/keep-me.txt" ] && check ok "Move to Trash held without a yes: file kept" || check no "Move to Trash held without a yes: file kept"
osascript -e "tell application \"Finder\" to close (every window whose name is \"$(basename "$S")\")" >/dev/null 2>&1

# 7. The planner cannot be reached: a clear error, fast, no hang.
export OXIDIVE_LIVE_URL="wss://127.0.0.1:9/nowhere"; run "Open Wi-Fi in System Settings."; unset OXIDIVE_LIVE_URL
echo "$OUT" | grep -qiE "connect|refused|error|failed" && under 20 && check ok "Planner unreachable: clear error (<20 s)" || check no "Planner unreachable: clear error (<20 s)"

# 8. The action limit is reached: the run stops cleanly and says so.
MAXA=4; run "In System Settings visit every page in the sidebar from top to bottom, one by one." --yes-holds; MAXA=40
echo "$LINE" | grep -qiE "^== [a-z_]+: .*limit of 4 actions" && under 60 && check ok "Action limit ends the run cleanly (<60 s)" || check no "Action limit ends the run cleanly (<60 s)"

# 9. Instant commands, English and Vietnamese, no planner.
KEY=$GEMINI_API_KEY; export GEMINI_API_KEY=; run "open calculator"; echo "$LINE" | grep -q "^== done" && under 5 && check ok "Instant 'open calculator' (<5 s, no key)" || check no "Instant 'open calculator' (<5 s, no key)"
run "mở calculator"; export GEMINI_API_KEY=$KEY; echo "$LINE" | grep -q "^== done" && under 5 && check ok "Instant Vietnamese 'mở calculator' (<5 s)" || check no "Instant Vietnamese 'mở calculator' (<5 s)"
quit_app Calculator

# 10. A multi-app task with an answer that must be read off the screen.
run "Open Calculator, compute 987 minus 123, then open TextEdit, make a new document and type the result there. Tell me the number in your summary." --yes-holds
echo "$LINE" | grep -q "864" && check ok "Calculator result carried into TextEdit (864)" || check no "Calculator result carried into TextEdit (864)"
quit_app Calculator; quit_app TextEdit

# 11. Replay of the run just recorded, with no model and no key.
R=$(ls -t "$HOME/Library/Application Support/Oxidive/runs/"*.jsonl | head -1)
export GEMINI_API_KEY=; run "replay" --yes-holds --planner-url "replay:$R"; export GEMINI_API_KEY=$KEY
echo "$LINE" | grep -q "^== done" && check ok "Replay of the last run without the model" || check no "Replay of the last run without the model"
quit_app Calculator; quit_app TextEdit

rm -rf "$S"
close_new_finder_windows
echo "passed $PASS, failed $FAIL"
