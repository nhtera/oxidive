#!/bin/sh
# Live regression on this Mac with the real planner: each scenario runs, its
# result is checked on disk or in its summary, and what it created is removed.
# Needs GEMINI_API_KEY (and OXIDIVE_POINTER for the pointing fallback).
# Moves the mouse and types: do not use the Mac while it runs.
set -u
ROOT=$(cd "$(dirname "$0")/.." && pwd)
B="$ROOT/target/release/oxidive-core"
PASS=0; FAIL=0
# Finder windows open before the run: any others were opened by the tests and are closed at the end.
finder_before=$(osascript -e 'tell application "Finder" to get id of every Finder window' 2>/dev/null)
close_new_finder_windows() {
    for id in $(osascript -e 'tell application "Finder" to get id of every Finder window' 2>/dev/null | tr -d ','); do
        echo " $finder_before " | tr ',' ' ' | grep -q " $id " || osascript -e "tell application \"Finder\" to close (Finder window id $id)" >/dev/null 2>&1
    done
}
run() { "$B" run --task "$1" --mode act --speed fast --yes-holds --max-actions 60 ${OX_EXTRA:-} 2>&1 | python3 -I "$ROOT/scripts/step_lines.py" | grep '^=='; }
check() { if [ "$1" = ok ]; then PASS=$((PASS+1)); echo "PASS  $2"; else FAIL=$((FAIL+1)); echo "FAIL  $2"; fi; }
fresh_settings() { osascript -e 'tell application "System Settings" to quit' >/dev/null 2>&1; sleep 1.5; open -a "System Settings"; sleep 2; }

fresh_settings
out=$(run "Open Wi-Fi, then Network, then Battery, then General in System Settings, one at a time, checking the screen after each."); echo "$out"
echo "$out" | grep -q "done:" && check ok "System Settings four-page tour" || check no "System Settings four-page tour"

fresh_settings
out=$(run "In System Settings, open Trackpad (scroll the sidebar to reach it), then go back up and open Wi-Fi. Do not change any setting."); echo "$out"
echo "$out" | grep -q "done:" && check ok "Scroll down and up the sidebar" || check no "Scroll down and up the sidebar"

out=$(run "In System Settings, open Keyboard and tell me what the Key repeat rate slider is set to. Do not change anything."); echo "$out"
echo "$out" | grep -qiE "done:.*[0-9]" && check ok "Read a setting without changing it" || check no "Read a setting without changing it"

out=$(run "Open Calculator and compute 1234 times 56. Tell me the result in your summary."); echo "$out"
echo "$out" | grep -q "69104\|69,104" && check ok "Calculator 1234 x 56" || check no "Calculator 1234 x 56"

out=$(run "Open https://example.com in the browser and tell me the main heading on the page."); echo "$out"
echo "$out" | grep -qi "Example Domain" && check ok "Read a web page" || check no "Read a web page"

rm -rf "$HOME/Desktop/oxidive-demo"
out=$(run "Create a folder named oxidive-demo on the Desktop using Finder. Then in TextEdit make a new document, type the two lines: Oxidive complex test, and on the next line: saved into a new folder. Save it with the name notes inside the oxidive-demo folder on the Desktop. Finally tell me the full path of the saved file."); echo "$out"
f=$(ls "$HOME/Desktop/oxidive-demo/"notes* 2>/dev/null | head -1)
if [ -n "$f" ] && textutil -convert txt -stdout "$f" | grep -qi "complex test"; then check ok "Finder + TextEdit + Save dialog into a new folder"; else check no "Finder + TextEdit + Save dialog into a new folder"; fi
osascript -e 'tell application "TextEdit" to close (every document whose name starts with "notes") saving no' >/dev/null 2>&1
rm -rf "$HOME/Desktop/oxidive-demo"

close_new_finder_windows
echo "passed $PASS, failed $FAIL"
