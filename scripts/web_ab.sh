#!/bin/sh
# Chrome link A/B with the real planner on this Mac: each task runs 3 times
# with the link off (today's screen path) and 3 times with it on, on the
# pages in assets/webbench opened in your Chrome. Prints pass count and
# median seconds per task and path.
# Before: in Chrome open chrome://inspect/#remote-debugging and turn it on;
# for the WebMCP pages Chrome must have WebMCP (149+ with the origin trial,
# or chrome://flags/#enable-webmcp-testing). Needs GEMINI_API_KEY.
# Moves the mouse and types: do not use the Mac while it runs.
set -u
ROOT=$(cd "$(dirname "$0")/.." && pwd)
B="$ROOT/target/release/oxidive-core"
PORT=${PORT:-8765}; RUNS=${RUNS:-3}
(cd "$ROOT/assets/webbench" && python3 -m http.server "$PORT" --bind 127.0.0.1 >/dev/null 2>&1) & SERVER=$!
trap 'kill $SERVER 2>/dev/null' EXIT
sleep 1
U="http://127.0.0.1:$PORT"
# Every run and check below shares one connection to Chrome, kept by the
# link holder. Chrome asks to allow it once, here.
open -a "Google Chrome" "$U/shop.html"; sleep 2
echo "Answer Allow in Chrome if it asks (once)..."
"$B" web --timeout 75 status >/dev/null || { echo "Chrome link is off: open chrome://inspect/#remote-debugging and allow it"; exit 1; }
# page|task|check (JavaScript that is true when the task was done)
cat > /tmp/oxidive-web-ab.txt <<'TASKS'
shop.html|In the Shoe Shop page in Chrome, search for running shoes and add 2 Road Racer 2 to the cart.|document.getElementById('total').textContent === '238'
shop.html|In the Shoe Shop page in Chrome, add one City Walker to the cart.|document.getElementById('total').textContent === '59'
flights.html|On the Fly Cheap page in Chrome, find flights from Hanoi to Ho Chi Minh City on 24 December 2026.|document.querySelectorAll('#list .f').length === 3
flights.html|On the Fly Cheap page in Chrome, book the cheapest flight from Hanoi to Ho Chi Minh City on 24 December 2026.|window.bookedId === 'VJ133'
todo.html|In the Todos page in Chrome, add three todos: milk, eggs, bread.|window.todos.length === 3
todo.html|In the Todos page in Chrome, add the todo milk and mark it done.|window.todos.length === 1 && window.todos[0].done === true
contact.html|On the Contact us page in Chrome, send a message as Tien, tien@example.com, topic Returns, saying Wrong size.|document.body.innerText.includes('Thanks Tien')
recipes.html|On the Recipes page in Chrome, show Vietnamese recipes that take at most 60 minutes.|document.querySelectorAll('#l .r').length === 2
recipes.html|On the Recipes page in Chrome, open the Pho recipe.|window.openRecipe === 'Pho'
recipes.html|On the Recipes page in Chrome, set the servings to 4.|document.getElementById('s').value === '4'
signup.html|On the Sign up page in Chrome, create an account for Tien, tien@example.com, on the Team plan, agreeing to the terms.|!!window.made && window.made.plan === 'Team'
pricing.html|On the Product page in Chrome, open the Pricing tab.|window.tab === 'Pricing'
search.html|On the Docs page in Chrome, search the docs for deploy.|window.searched === 'deploy'
settings.html|On the Settings page in Chrome, turn on dark mode, set the language to Tiếng Việt, set the display name to Tien and save.|!!window.saved && window.saved.dark && window.saved.lang === 'vi'
controlled.html|On the Delivery address page in Chrome, enter street 12 Hang Bac and city Hanoi, then continue to payment.|!!window.addr && window.addr.city === 'Hanoi'
TASKS
printf '%-60s %-5s %s %s\n' task link passed median_s
while IFS='|' read -r page task check; do
    for link in off on; do
        pass=0; times=""
        for i in $(seq "$RUNS"); do
            # Same tab every run (no pile of tabs), through the shared link.
            open -a "Google Chrome"; "$B" web --url "$U/" --timeout 10 eval "location.href = '$U/$page'" >/dev/null; sleep 2
            flag=""; [ "$link" = on ] && flag="--web-link"
            t0=$(python3 -c 'import time; print(time.time())')
            "$B" run --task "$task" --mode act --speed fast --yes-holds --max-actions 40 $flag >/dev/null 2>&1
            t1=$(python3 -c 'import time; print(time.time())')
            times="$times $(python3 -c "print(round($t1-$t0,1))")"
            ok=$("$B" web --url "$U/" --timeout 10 eval "$check" 2>/dev/null | python3 -c 'import json,sys; print(json.load(sys.stdin)["out"])' 2>/dev/null)
            [ "$ok" = True ] && pass=$((pass+1))
        done
        med=$(echo $times | tr ' ' '\n' | sort -n | awk '{a[NR]=$1} END {print a[int((NR+1)/2)]}')
        printf '%-60.60s %-5s %s/%s    %s\n' "$task" "$link" "$pass" "$RUNS" "$med"
    done
done < /tmp/oxidive-web-ab.txt
