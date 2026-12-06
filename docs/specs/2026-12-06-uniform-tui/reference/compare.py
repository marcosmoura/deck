"""Builds compare.html: each mock screen next to deck today and the real screens it follows.

usage: python3 -I compare.py   (from this directory; writes compare.html)
The .ansi files are `deck capture --ansi` output (deck, OpenCode 2.4.4, yazi 26.9.1 with its
stock config); the proposed screens are drawn by mock.py. Icons in the proposed screens are
the SVGs deck ships (crates/deck-tui/assets/icons) and the new ones in icons/, drawn as
tinted masks two cells wide, as deck draws them in Ghostty and kitty.
"""
import base64, html, os, re

HERE = os.path.dirname(os.path.abspath(__file__))
ICON_DIRS = [os.path.join(HERE, "icons"), os.path.join(HERE, "..", "..", "..", "..", "crates", "deck-tui", "assets", "icons")]
src = open(os.path.join(HERE, "mock.py"), encoding="utf-8").read()
mock = {}
exec(src.replace('if __name__ == "__main__":\n    main()', ""), mock)

TBG, TFG = mock["TBG"], mock["TFG"]
# The terminal's 16 colours (Ghostty, Catppuccin), for captures that use indexed colours.
PAL16 = ["45475a", "f38ba8", "a6e3a1", "f9e2af", "89b4fa", "f5c2e7", "94e2d5", "a6adc8",
         "585b70", "f38ba8", "a6e3a1", "f9e2af", "89b4fa", "f5c2e7", "94e2d5", "bac2de"]
PAL16 = [tuple(int(h[i:i + 2], 16) for i in (0, 2, 4)) for h in PAL16]


def c256(n):
    if n < 16:
        return PAL16[n]
    if n < 232:
        n -= 16
        v = [0, 95, 135, 175, 215, 255]
        return (v[n // 36], v[(n // 6) % 6], v[n % 6])
    g = 8 + (n - 232) * 10
    return (g, g, g)


def css(fg, bg, bold=False):
    out = "color:#%02x%02x%02x;background:#%02x%02x%02x" % (tuple(fg) + tuple(bg))
    return out + (";font-weight:bold" if bold else "")


def ansi_html(text):
    """A `deck capture --ansi` dump as spans."""
    rows = []
    for line in text.split("\n"):
        line = re.sub(r"\x1b\[\d+;\d+H", "", line)
        st = dict(fg=None, bg=None, b=False, d=False, r=False)
        spans = []
        for tok in re.split(r"(\x1b\[[0-9;:]*m)", line):
            if tok.startswith("\x1b["):
                ps = [int(p) if p else 0 for p in re.split("[;:]", tok[2:-1])] or [0]
                k = 0
                while k < len(ps):
                    p = ps[k]
                    if p == 0: st = dict(fg=None, bg=None, b=False, d=False, r=False)
                    elif p == 1: st["b"] = True
                    elif p == 2: st["d"] = True
                    elif p == 7: st["r"] = True
                    elif p == 22: st["b"] = st["d"] = False
                    elif p == 27: st["r"] = False
                    elif 30 <= p <= 37: st["fg"] = PAL16[p - 30]
                    elif 90 <= p <= 97: st["fg"] = PAL16[p - 82]
                    elif 40 <= p <= 47: st["bg"] = PAL16[p - 40]
                    elif 100 <= p <= 107: st["bg"] = PAL16[p - 92]
                    elif p == 39: st["fg"] = None
                    elif p == 49: st["bg"] = None
                    elif p in (38, 48, 58) and k + 1 < len(ps):
                        if ps[k + 1] == 2:
                            col = tuple(ps[k + 2:k + 5]); k += 4
                        else:
                            col = c256(ps[k + 2]); k += 2
                        if p == 38: st["fg"] = col
                        elif p == 48: st["bg"] = col
                    k += 1
                continue
            if not tok:
                continue
            fg, bg = st["fg"] or TFG, st["bg"] or TBG
            if st["r"]:
                fg, bg = bg, fg
            if st["d"]:
                fg = tuple((a + b) // 2 for a, b in zip(fg, bg))
            spans.append(f'<span style="{css(fg, bg, st["b"])}">{html.escape(tok)}</span>')
        rows.append("".join(spans))
    while rows and not rows[-1]:
        rows.pop()
    return "\n".join(rows)


USED = set()


def cells_html(screen):
    """A mock.Screen as spans; an icon is one span two cells wide holding its SVG as a mask."""
    rows = []
    for row in screen.c:
        out, run, style = [], [], None

        def flush():
            if run:
                out.append(f'<span style="{style}">{html.escape("".join(run))}</span>')
                run.clear()

        for ch, fg, bg, bold in row:
            if ch == "":
                continue
            st = css(fg or TFG, bg or TBG, bold)
            if isinstance(ch, tuple):
                flush()
                USED.add(ch[1])
                out.append(f'<span class="ic i-{ch[1]}" style="{st}"><i></i></span>')
                continue
            if st != style:
                flush()
                style = st
            run.append(ch)
        flush()
        rows.append("".join(out))
    return "\n".join(rows)


# A mock icon that is another icon's drawing at a smaller size: name -> (file, size).
SMALL = {"git_mark": ("git", "70%")}


def icon_css():
    out = []
    for name in sorted(USED):
        file, size = SMALL.get(name, (name, None))
        path = next(p for p in (os.path.join(d, file + ".svg") for d in ICON_DIRS) if os.path.exists(p))
        data = base64.b64encode(open(path, "rb").read()).decode()
        out.append(f'.i-{name}{{--m:url("data:image/svg+xml;base64,{data}")}}')
        if size:
            out.append(f".i-{name} i{{-webkit-mask-size:{size};mask-size:{size}}}")
    return "\n".join(out)


def load(name):
    p = os.path.join(HERE, name)
    return ansi_html(open(p, encoding="utf-8").read()) if os.path.exists(p) else None


# screen, then the real screens to compare it with: (tab label, capture file)
PAIRS = [
    ("scr_main", [("deck today · prefix", "deck-before-prefix.ansi"), ("deck today · grid", "deck-before-grid.ansi"), ("OpenCode · home", "opencode-01-home.ansi")]),
    ("scr_confirm", [("deck today · confirm", "deck-before-confirm.ansi"), ("OpenCode · rename", "opencode-10-rename.ansi")]),
    ("scr_palette", [("deck today · help", "deck-before-help.ansi"), ("OpenCode · commands", "opencode-03-commands-moved.ansi"), ("OpenCode · filtered", "opencode-04-commands-filter.ansi")]),
    ("scr_restore", [("deck today · restore", "deck-before-restore.ansi"), ("deck today · sessions", "deck-before-sessions.ansi"), ("OpenCode · sessions", "opencode-09-sessions-all.ansi")]),
    ("scr_navigator", [("deck today · new space", "deck-before-newspace.ansi"), ("yazi", "yazi-moved.ansi"), ("yazi · type a path", "yazi-cd-input.ansi"), ("yazi · go to", "yazi-goto.ansi"), ("OpenCode · models", "opencode-05-models.ansi")]),
    ("scr_newdialog", [("deck today · New menu", "deck-before-newmenu.ansi"), ("OpenCode · models", "opencode-05-models.ansi")]),
    ("scr_rename", [("deck today · rename", "deck-before-rename.ansi"), ("OpenCode · rename", "opencode-10-rename.ansi")]),
    ("scr_sessions", [("deck today · sessions", "deck-before-sessions.ansi"), ("OpenCode · sessions", "opencode-09-sessions-all.ansi"), ("OpenCode · empty", "opencode-06-sessions.ansi")]),
    ("scr_scroll", [("deck today · sidebar focus", "deck-before-sidebarfocus.ansi"), ("deck today · prefix", "deck-before-prefix.ansi"), ("OpenCode · status", "opencode-08-status.ansi")]),
    ("scr_collapsed", [("deck today · main", "deck-before-main.ansi")]),
]

sections = []
for i, (fn, others) in enumerate(PAIRS):
    s = mock["Screen"](176, 40)
    caption = mock[fn](s)
    views = [("Proposed", cells_html(s))] + [(label, load(f)) for label, f in others]
    views = [v for v in views if v[1]]
    tabs = "".join(f'<button data-v="{k}">{html.escape(n)}</button>' for k, (n, _) in enumerate(views))
    panes = "".join(f'<pre class="term" data-v="{k}">{h}</pre>' for k, (_, h) in enumerate(views))
    sections.append(f'<section data-s="{i}"><h2>{i + 1}. {html.escape(caption)}</h2><nav>{tabs}</nav><div class="panes">{panes}</div></section>')

hexc = lambda c: "#%02x%02x%02x" % tuple(c)
names = "".join(f'<li data-s="{i}">{i + 1}. {html.escape(p[0][4:])}</li>' for i, p in enumerate(PAIRS))
page = f"""<!doctype html><meta charset="utf-8"><title>deck redesign · compare</title>
<style>
body{{margin:0;background:#11111b;color:#cdd6f4;font:14px -apple-system,sans-serif;display:flex}}
aside{{width:180px;padding:16px;position:sticky;top:0;height:100vh;box-sizing:border-box}}
aside li{{list-style:none;padding:6px 8px;cursor:pointer;border-left:2px solid transparent}}
aside li.on{{border-color:#89b4fa;background:#2d2e3f}}
aside ul{{padding:0}} aside p{{color:#a9a9a9;font-size:12px;line-height:1.5}}
main{{flex:1;padding:16px;overflow:auto}}
section{{display:none}} section.on{{display:block}}
h2{{font-weight:600;font-size:16px}}
nav button{{background:#252536;color:#cdd6f4;border:0;padding:6px 12px;margin:0 4px 8px 0;cursor:pointer;font:inherit}}
nav button.on{{background:#89b4fa;color:#1e1e2e}}
.panes{{display:block}} body.side .panes{{display:grid;grid-template-columns:repeat(auto-fit,minmax(700px,1fr));gap:12px}}
pre.term{{display:none;margin:0;padding:0;background:{hexc(TBG)};font:15px/1.25 "Maple Mono NF","Maple Mono","JetBrains Mono",monospace;letter-spacing:0;width:max-content}}
pre.term.on, body.side pre.term{{display:block}} body.side pre.term{{font-size:8px}}
.ic{{display:inline-block;width:2ch;height:1.25em;vertical-align:top}}
.ic i{{display:block;width:100%;height:100%;background:currentColor;-webkit-mask:var(--m) center/contain no-repeat;mask:var(--m) center/contain no-repeat}}
.i-spinner i{{animation:spin 1s steps(8) infinite}} @keyframes spin{{to{{transform:rotate(360deg)}}}}
{{ICONS}}
</style>
<aside><ul>{names}</ul>
<p>← → screen<br>1–6 view<br>s side by side<br><br>Proposed colours: sidebar and dialogs {hexc(mock['PANEL'])}, inputs and title rows {hexc(mock['ELEMENT'])}, selected row {hexc(mock['SELECT'])}, muted {hexc(mock['MUTED'])}.<br><br>Sidebar: {mock['PAD']} blank row above and below, {mock['GAP']} between spaces.</p></aside>
<main>{''.join(sections)}</main>
<script>
let s=0,v=[];const S=[...document.querySelectorAll('section')],L=[...document.querySelectorAll('aside li')];
function show(){{S.forEach((e,i)=>e.classList.toggle('on',i==s));L.forEach((e,i)=>e.classList.toggle('on',i==s));
const sec=S[s],k=v[s]||0;sec.querySelectorAll('nav button').forEach(b=>b.classList.toggle('on',b.dataset.v==k));
sec.querySelectorAll('pre').forEach(p=>p.classList.toggle('on',p.dataset.v==k));}}
L.forEach((e,i)=>e.onclick=()=>{{s=i;show()}});
S.forEach((sec,i)=>sec.querySelectorAll('nav button').forEach(b=>b.onclick=()=>{{v[i]=+b.dataset.v;show()}}));
onkeydown=e=>{{if(e.key=='ArrowRight'||e.key=='ArrowDown')s=Math.min(S.length-1,s+1);else if(e.key=='ArrowLeft'||e.key=='ArrowUp')s=Math.max(0,s-1);
else if(e.key=='s')document.body.classList.toggle('side');else if(/[1-9]/.test(e.key))v[s]=+e.key-1;else return;e.preventDefault();show()}};
show();
</script>""".replace("{ICONS}", icon_css())
open(os.path.join(HERE, "compare.html"), "w", encoding="utf-8").write(page)
print("wrote compare.html; icons:", " ".join(sorted(USED)))
