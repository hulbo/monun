#!/usr/bin/env bash
# macOS: starts the release build with the control channel (no preferences of the user's), opens a
# workbook and a Markdown document with a diagram, and takes their screenshots into <dir>, with the
# app's log. The Mac build server's look at the app; on a Mac, after a release build:
#
#   cargo build --release -p monun -p monun-cli && bash scripts/mac-look.sh [dir]
set -uo pipefail

root="$(cd "$(dirname "$0")/.." && pwd)"
cd "$root"
out="${1:-target/look}"
mkdir -p "$out"
out="$(cd "$out" && pwd)"
port=7979
exe=target/release/monun
cli=target/release/monun-cli

MONUN_NO_PREFS=1 "$exe" --control "$port" 2> "$out/app.log" &
pid=$!
ready=0
for _ in $(seq 1 60); do
    sleep 0.5
    if "$cli" send "$port" ui.inspect > /dev/null 2>&1; then
        ready=1
        break
    fi
    kill -0 "$pid" 2> /dev/null || break
done
if [ "$ready" != 1 ]; then
    echo "mac-look: the app didn't answer on the control channel" >&2
    screencapture -x "$out/screen.png" || true
    kill "$pid" 2> /dev/null
    exit 1
fi

failed=0
send() {
    if ! "$cli" send "$port" "$@" > /dev/null; then
        echo "mac-look: $1 failed" >&2
        failed=1
    fi
}
shot() {
    sleep 1
    send ui.screenshot "$(jq -nc --arg p "$out/$1" '{path: $p}')"
}

send file.new '{}'
send cell.set '{"cell":"A1","input":"한글 ABC 123"}'
send cell.set '{"cell":"A2","input":"=SUM(1,2,3)"}'
send cell.set '{"cell":"B1","input":"2026-12-18"}'
shot sheet.png

doc='# 맥에서 본 모눈

한글, **굵게**, *기울임*, `code`.

| 빵 | 값 |
|---|---:|
| 식빵 | 3,000 |
| 단팥빵 | 1,500 |

```mermaid
sequenceDiagram
    participant 손님
    participant 빵집
    rect rgb(255, 244, 214)
    손님->>손님: 장바구니 정리<br/>쿠폰 확인
    손님->>빵집: 주문
    end
    빵집-->>손님: 영수증
```'
send file.new "$(jq -nc --arg t "$doc" '{document: true, text: $t}')"
sleep 2
shot document.png

# The whole screen too: the menu bar and the window's own frame aren't in the app's screenshots.
screencapture -x "$out/screen.png" || echo "mac-look: no screen capture" >&2

"$cli" send "$port" app.quit '{}' > /dev/null 2>&1 || true
for _ in $(seq 1 20); do
    kill -0 "$pid" 2> /dev/null || break
    sleep 0.5
done
kill "$pid" 2> /dev/null || true
if grep -qiE 'panic|error' "$out/app.log"; then
    echo "mac-look: errors in the app's log:" >&2
    grep -iE 'panic|error' "$out/app.log" | head -20 >&2
fi
exit "$failed"
