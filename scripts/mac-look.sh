#!/usr/bin/env bash
# macOS: starts the release build with the control channel (no preferences of the user's), opens a
# workbook, a Markdown document with a diagram, a web page and a presentation, and takes their
# screenshots into <dir>, with the app's log. The Mac build server's look at the app; on a Mac,
# after a release build:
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

# A web page (an HTML file with its style sheet beside it) and a presentation, each in its tab.
# WebKit draws them in a view of their own, so they are in the screen's capture, not in the app's
# screenshots. A dialog over the page shows beside the part of the page left clear. What the tab
# says of its page (`web` of ui.inspect) goes beside each capture.
page="$out/page"
mkdir -p "$page"
cat > "$page/style.css" << 'CSS'
body { font-family: -apple-system, sans-serif; background: #fff8e8; margin: 24px; }
h1 { color: #b5651d; }
.box { background: #4472c4; color: #fff; padding: 12px; border-radius: 6px; width: 260px; }
CSS
cat > "$page/빵집 소식.html" << 'HTML'
<!doctype html>
<html lang="ko"><head><meta charset="utf-8"><title>빵집 소식</title><link rel="stylesheet" href="style.css"></head>
<body><h1>빵집 소식</h1><p>이번 주 새 빵: 단팥빵, 소금빵.</p><div class="box">맥의 WebKit으로 본 페이지</div>
<p style="margin-top:400px">페이지 끝</p></body></html>
HTML
web() {
    sleep "$2"
    screencapture -x "$out/$1.png" || echo "mac-look: no screen capture" >&2
    "$cli" send "$port" ui.inspect > "$out/$1.json" 2>&1 || true
}
send file.open "$(jq -nc --arg p "$page/빵집 소식.html" '{path: $p}')"
web web 3
send ui.dialog '{"name":"siteLink"}'
web web-dialog 1
send ui.dialog.cancel '{}'

# A presentation of two slides, made here part by part (no layout or master: the converter takes
# a slide's own shapes).
python3 - "$page/빵집 발표.pptx" << 'PY'
import sys, zipfile
ns = ('xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" '
      'xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" '
      'xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main"')
rel = 'http://schemas.openxmlformats.org/officeDocument/2006/relationships'
def rels(items):
    body = ''.join(f'<Relationship Id="{i}" Type="{rel}/{k}" Target="{t}"/>' for i, k, t in items)
    return ('<?xml version="1.0" encoding="UTF-8"?><Relationships '
            f'xmlns="http://schemas.openxmlformats.org/package/2006/relationships">{body}</Relationships>')
def box(n, x, y, w, h, fill, text, size):
    return (f'<p:sp><p:nvSpPr><p:cNvPr id="{n}" name="Box {n}"/><p:cNvSpPr/><p:nvPr/></p:nvSpPr>'
            f'<p:spPr><a:xfrm><a:off x="{x}" y="{y}"/><a:ext cx="{w}" cy="{h}"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom>'
            f'<a:solidFill><a:srgbClr val="{fill}"/></a:solidFill></p:spPr><p:txBody><a:bodyPr anchor="ctr"/>'
            f'<a:p><a:pPr algn="ctr"/><a:r><a:rPr lang="ko-KR" sz="{size}"/><a:t>{text}</a:t></a:r></a:p></p:txBody></p:sp>')
def slide(shapes):
    return f'<p:sld {ns}><p:cSld><p:spTree><p:nvGrpSpPr/><p:grpSpPr/>{shapes}</p:spTree></p:cSld></p:sld>'
parts = {
    '[Content_Types].xml': '<?xml version="1.0" encoding="UTF-8"?><Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">'
        '<Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>'
        '<Default Extension="xml" ContentType="application/xml"/>'
        '<Override PartName="/ppt/presentation.xml" ContentType="application/vnd.openxmlformats-officedocument.presentationml.presentation.main+xml"/>'
        '<Override PartName="/ppt/slides/slide1.xml" ContentType="application/vnd.openxmlformats-officedocument.presentationml.slide+xml"/>'
        '<Override PartName="/ppt/slides/slide2.xml" ContentType="application/vnd.openxmlformats-officedocument.presentationml.slide+xml"/></Types>',
    '_rels/.rels': rels([('rId1', 'officeDocument', 'ppt/presentation.xml')]),
    'ppt/presentation.xml': f'<p:presentation {ns}><p:sldIdLst><p:sldId id="256" r:id="rId2"/><p:sldId id="257" r:id="rId3"/></p:sldIdLst>'
        '<p:sldSz cx="12192000" cy="6858000"/></p:presentation>',
    'ppt/_rels/presentation.xml.rels': rels([('rId2', 'slide', 'slides/slide1.xml'), ('rId3', 'slide', 'slides/slide2.xml')]),
    'ppt/slides/slide1.xml': slide(box(2, 1270000, 1270000, 9652000, 1524000, 'FFF4D6', '빵집 발표', 4400)
        + box(3, 1270000, 3556000, 4318000, 1778000, '4472C4', '새 빵 두 가지', 2400)),
    'ppt/slides/slide2.xml': slide(box(2, 2540000, 2286000, 7112000, 2286000, 'ED7D31', '감사합니다', 3600)),
}
with zipfile.ZipFile(sys.argv[1], 'w', zipfile.ZIP_DEFLATED) as z:
    for name, text in parts.items():
        z.writestr(name, text)
PY
send file.open "$(jq -nc --arg p "$page/빵집 발표.pptx" '{path: $p}')"
web slides 4

# The group panel's menu on the presentation (its fourth file, where the panel at the window's
# right edge lists it on the build server's screen), which offers Show in Finder.
wide="$("$cli" send "$port" ui.inspect | jq '.window[0]')"
send ui.click "$(jq -nc --argjson w "${wide:-1024}" '{x: ($w - 195), y: 205, button: "right"}')"
web menu 1
send ui.key '{"key":"Escape"}'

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
