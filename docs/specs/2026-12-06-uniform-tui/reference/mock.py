"""Static mock screens of the DECK-58 redesign, in the terminal's own colours.

Run in a terminal: python3 -I mock.py [screen]. Keys: n / right next, p / left previous, q quit.
compare.py draws the same screens into compare.html, where every icon is its real SVG
(Hugeicons, as deck draws them in Ghostty and kitty). In a terminal this script can only
show each icon's plain Unicode fallback.
"""
import os, sys, termios, tty

# The outer terminal's colours (what deck learns from OSC 10, 11 and 4).
TBG = (0x1E, 0x1E, 0x2E)
TFG = (0xCD, 0xD6, 0xF4)
PAL = {1: (0xF3, 0x8B, 0xA8), 2: (0xA6, 0xE3, 0xA1), 3: (0xF9, 0xE2, 0xAF), 4: (0x89, 0xB4, 0xFA), 5: (0xF5, 0xC2, 0xE7), 6: (0x94, 0xE2, 0xD5)}

LUM = 0.299 * TBG[0] + 0.587 * TBG[1] + 0.114 * TBG[2]
# OpenCode's muted text when it follows the terminal (theme/system.ts).
MUTED = (min(int(160 + LUM * 0.3), 200),) * 3


def mix(a, b, f):
    return tuple(round(x + (y - x) * f) for x, y in zip(a, b))


# Neutral steps toward the terminal's text colour; they reproduce the steps measured in
# OpenCode's Catppuccin captures (dialog, element, selected row).
PANEL, ELEMENT, SELECT = mix(TBG, TFG, 0.04), mix(TBG, TFG, 0.085), mix(TBG, TFG, 0.135)
ACCENT, WARN, OK, ERR = PAL[4], PAL[3], PAL[2], PAL[1]
CLAUDE, AGY = (0xD9, 0x77, 0x57), (0x31, 0x86, 0xFF)  # brand colours deck already uses
DIM = 1 - 150 / 255  # OpenCode's backdrop: black at alpha 150

# Icon name -> the Unicode fallback (deck's Unicode tier), for the terminal run only.
GLYPH = {
    "terminal": "❯", "claude": "✻", "opencode": "◇", "antigravity": "✦", "editor": "✎", "git": "⎇",
    "expanded": "▾", "collapsed": "▸", "collapse_sidebar": "«", "expand_sidebar": "»", "new": "+", "resume": "↻",
    "spinner": "⠹", "waiting": "!", "idle": "●", "quiet": "○", "unseen": "•",
    "folder": "▪", "folder_open": "▫", "git_mark": "⎇", "recent": "◷", "home": "⌂", "search": "⌕",
}


class Screen:
    """A grid of cells: [char | ("icon", name) | "" (second cell of an icon), fg, bg, bold]."""

    def __init__(s, w, h):
        s.w, s.h = w, h
        s.c = [[[" ", None, None, False] for _ in range(w)] for _ in range(h)]

    def put(s, x, y, text, fg=None, bg="keep", bold=False):
        if not (0 <= y < s.h):
            return
        for i, ch in enumerate(text):
            if 0 <= x + i < s.w:
                cell = s.c[y][x + i]
                cell[0], cell[1], cell[3] = ch, fg, bold
                if bg != "keep":
                    cell[2] = bg

    def icon(s, x, y, name, fg=None):
        """An icon: two cells, as in deck."""
        if 0 <= y < s.h and 0 <= x < s.w - 1:
            s.c[y][x][0], s.c[y][x][1], s.c[y][x][3] = ("icon", name), fg, False
            s.c[y][x + 1][0], s.c[y][x + 1][1] = "", fg

    def fill(s, x, y, w, h, bg):
        for yy in range(max(y, 0), min(y + h, s.h)):
            for xx in range(max(x, 0), min(x + w, s.w)):
                s.c[yy][xx] = [" ", None, bg, False]

    def bgrow(s, x, y, w, bg):
        for xx in range(max(x, 0), min(x + w, s.w)):
            s.c[y][xx][2] = bg

    def right(s, xend, y, text, fg=None, bold=False):
        s.put(xend - len(text), y, text, fg, bold=bold)

    def dim(s):
        for row in s.c:
            for cell in row:
                cell[1] = tuple(int(v * DIM) for v in (cell[1] or TFG))
                cell[2] = tuple(int(v * DIM) for v in (cell[2] or TBG))

    def ansi(s):
        out = ["\x1b[H"]
        for y, row in enumerate(s.c):
            out.append(f"\x1b[{y + 1};1H")
            for ch, fg, bg, bold in row:
                if isinstance(ch, tuple):
                    ch = GLYPH[ch[1]]
                elif ch == "":
                    ch = " "
                sgr = ["0"]
                if bold:
                    sgr.append("1")
                sgr.append("38;2;%d;%d;%d" % fg if fg else "39")
                sgr.append("48;2;%d;%d;%d" % bg if bg else "49")
                out.append("\x1b[" + ";".join(sgr) + "m" + ch)
        return "".join(out) + "\x1b[0m"


SBW = 28  # sidebar_width, deck's default
GAP = 1  # sidebar_space_gap: blank rows between two spaces (0 to 3)
PAD = 1  # blank rows above the header and below the bottom bar
CBW = 8  # the collapsed sidebar's width

# The sidebar's rows, in deck's own layout (docs/features/sidebar.md).
ROWS = [
    ("space", "deck", True, None),
    ("panel", "editor", None, "nvim", None, None, None, False),
    ("panel", "claude", CLAUDE, "Fix login bug", "waiting", WARN, "needs permission: Bash", False),
    ("panel", "terminal", None, "api + tests", None, None, None, True),
    ("term", False, "claude", CLAUDE, "Redesign the TUI", "spinner", ACCENT, "editing sidebar.rs", True),
    ("term", True, "terminal", None, "zsh", "spinner", MUTED, None, False),
    ("panel", "opencode", None, "Write tests", "idle", OK, "All 12 tests pass, lint clean", False),
    ("panel", "antigravity", AGY, "Import transcripts", "quiet", MUTED, "quiet", False),
    ("space", "client", True, None),
    ("empty",),
    ("space", "dotfiles", False, "2"),
]


def cut(text, width):
    return text if len(text) <= width else text[: width - 1] + "…"


def sidebar(s):
    W = SBW
    s.fill(0, 0, W, s.h, PANEL)
    slot = W - 3  # the two-cell status slot, before the one-cell margin
    # Header: collapse chip, session name, New space chip.
    y = PAD
    s.icon(1, y, "collapse_sidebar", MUTED)
    s.put(4, y, "main", ACCENT, bold=True)
    s.icon(W - 14, y, "new", MUTED)
    s.put(W - 11, y, "New space", MUTED)
    y += 2
    first = True
    for r in ROWS:
        kind = r[0]
        if kind == "space":
            if not first:
                y += GAP
            first = False
            _, name, open_, count = r
            s.put(1, y, name, None, bold=True)
            s.icon(slot, y, "expanded" if open_ else "collapsed", MUTED)
            if count:
                s.right(slot - 1, y, count, MUTED)
            y += 1
        elif kind == "empty":
            s.put(3, y, "no panels", MUTED)
            y += 1
        elif kind == "panel":
            _, icon, icol, name, st, stcol, act, active = r
            h = 2 if act else 1
            if active:
                for k in range(h):
                    s.bgrow(0, y + k, W, SELECT)
                    s.put(0, y + k, "┃", ACCENT)
            s.icon(1, y, icon, icol)
            s.put(4, y, name, None, bold=active)
            if st:
                s.icon(slot, y, st, stcol)
            if act:
                s.put(4, y + 1, cut(act, W - 5), WARN if st == "waiting" else MUTED)
            y += h
        else:
            _, last, icon, icol, name, st, stcol, act, focused = r
            s.put(2, y, "└" if last else "├", MUTED)
            s.icon(4, y, icon, icol or (ACCENT if focused else None))
            s.put(7, y, name, ACCENT if focused else None, bold=focused)
            if st:
                s.icon(slot, y, st, stcol)
            if act:
                if not last:
                    s.put(2, y + 1, "│", MUTED)
                s.put(7, y + 1, cut(act, W - 8), MUTED)
            y += 2 if act else 1
    # Bottom bar: New and Resume chips, where they are today.
    y = s.h - 1 - PAD
    s.icon(2, y, "new", MUTED)
    s.put(5, y, "New", MUTED)
    s.icon(W - 11, y, "resume", MUTED)
    s.put(W - 8, y, "Resume", MUTED)


def term_title(s, x, w, num, icon, icol, name, st, stcol, focused):
    s.bgrow(x, 0, w, ELEMENT if focused else PANEL)
    if focused:
        s.put(x, 0, "┃", ACCENT)
    s.put(x + 2, 0, str(num), MUTED)
    s.icon(x + 4, 0, icon, icol or (None if focused else MUTED))
    s.put(x + 7, 0, name, None if focused else MUTED, bold=focused)
    if st:
        s.icon(x + w - 4, 0, st, stcol)


def sidebar_collapsed(s):
    """The collapsed strip: one entry per terminal (its mark and its number), as today."""
    W = CBW
    s.fill(0, 0, W, s.h, PANEL)
    s.icon(3, PAD, "expand_sidebar", MUTED)
    entries = [("editor", None), ("waiting", WARN), ("spinner", ACCENT), ("spinner", MUTED), ("idle", OK), ("quiet", MUTED), None, ("terminal", None), ("terminal", None)]
    y, n = PAD + 2, 0
    for e in entries:
        if e is None:
            s.put(1, y, "─" * (W - 2), MUTED)
        else:
            n += 1
            if n == 3:
                s.bgrow(0, y, W, SELECT)
                s.put(0, y, "┃", ACCENT)
            s.icon(1, y, e[0], e[1])
            s.put(4, y, str(n), None, bold=n == 3)
        y += 1
    s.icon(3, s.h - 1 - PAD, "new", MUTED)


def terminals(s, x0=SBW):
    w = s.w - x0
    lw = (w - 1) // 2
    rx = x0 + lw + 1
    term_title(s, x0, lw, 1, "claude", CLAUDE, "claude · Redesign the TUI", "spinner", ACCENT, True)
    term_title(s, rx, s.w - rx, 2, "terminal", None, "zsh", "spinner", MUTED, False)
    claude = [
        ("", None),
        ("> redesign the sidebar in OpenCode's style", MUTED),
        ("", None),
        ("⏺ Reading crates/deck-tui/src/sidebar.rs", None),
        ("  ⎿  Read 412 lines", MUTED),
        ("", None),
        ("⏺ Update(crates/deck-tui/src/sidebar.rs)", None),
        ("  ⎿  Updated with 24 additions and 9 removals", MUTED),
        ("", None),
        ("✻ Thinking… (12s · esc to interrupt)", CLAUDE),
    ]
    for i, (t, c) in enumerate(claude):
        s.put(x0 + 1, 1 + i, t[: lw - 2], c)
    sh = [
        ("", None),
        ("deck on main [!9] is v0.3.0", PAL[6]),
        ("❯ just test-crate deck-tui", None),
        ("    Compiling deck-tui v0.3.0", MUTED),
    ]
    for i, (t, c) in enumerate(sh):
        s.put(rx + 1, 1 + i, t, c)


def floating(s, badge, hints, x0=SBW):
    text_len = len(badge) + 2 + sum(len(k) + 1 + len(l) + 2 for k, l in hints) - 2
    w = text_len + 4
    x = x0 + (s.w - x0 - w) // 2
    y = s.h - 1
    s.fill(x, y, w, 1, ELEMENT)
    s.put(x + 2, y, badge, ACCENT, bold=True)
    xx = x + 2 + len(badge) + 2
    for k, l in hints:
        s.put(xx, y, k, None, bold=True)
        s.put(xx + len(k) + 1, y, l, MUTED)
        xx += len(k) + 1 + len(l) + 2


def toast(s, level, text):
    """OpenCode's toast: top 1, right 2, at most 60 wide, a bar in the level's colour on each side."""
    col = {"info": ACCENT, "warn": WARN, "error": ERR}[level]
    lines, line = [], ""
    for word in text.split(" "):
        if line and len(line) + 1 + len(word) > 54:
            lines.append(line)
            line = word
        else:
            line = (line + " " + word).strip()
    lines.append(line)
    w = max(len(l) for l in lines) + 6
    x, y, h = s.w - 2 - w, 1, len(lines) + 2
    s.fill(x, y, w, h, ELEMENT)
    for k in range(h):
        s.put(x, y + k, "┃", col)
        s.put(x + w - 1, y + k, "┃", col)
    for k, l in enumerate(lines):
        s.put(x + 3, y + 1 + k, l, None)


def dialog(s, w, h, top=None):
    x = (s.w - w) // 2
    y = top if top is not None else max(1, s.h // 4)
    s.fill(x, y, w, h, PANEL)
    return x, y


def band(s, x, y, w, left, rights):
    s.fill(x, y, w, 3, ELEMENT)
    xx = x + 4
    for a, k in left:
        s.put(xx, y + 1, a, None)
        s.put(xx + len(a) + 1, y + 1, k, MUTED)
        xx += len(a) + len(k) + 4
    xr = x + w - 4
    for a, k in reversed(rights):
        xr -= len(a) + 1 + len(k)
        s.put(xr, y + 1, a, None)
        s.put(xr + len(a) + 1, y + 1, k, MUTED)
        xr -= 3


def base(s):
    sidebar(s)
    terminals(s)


# ---------------------------------------------------------------- screens
def scr_main(s):
    base(s)
    floating(s, "PREFIX", [("esc", "cancel"), ("?", "commands")])
    toast(s, "info", "copied 3 lines")
    return "Main view: deck's sidebar layout on a shaded surface, title rows, floating bar, a toast"


def scr_confirm(s):
    base(s)
    s.dim()
    w = 56
    x, y = dialog(s, w, 8, s.h // 3)
    s.put(x + 4, y + 1, "Close terminal", None, bold=True)
    s.right(x + w - 4, y + 1, "esc", MUTED)
    s.put(x + 4, y + 3, "Close terminal 1, claude · Redesign the TUI?", MUTED)
    s.right(x + w - 4, y + 5, " Close ", TBG)
    s.bgrow(x + w - 4 - 7, y + 5, 7, ACCENT)
    s.right(x + w - 4 - 8, y + 5, " Cancel ", MUTED)
    return "Confirm: OpenCode's buttons; ←/→/Tab switch, Enter chooses, y/n still work"


def scr_palette(s):
    base(s)
    s.dim()
    w = 64
    items = [
        ("Suggested", None),
        ("New session: terminal or agent", "⌥Space s"),
        ("Switch, create or kill sessions", "⌥Space S"),
        ("Resume an agent session", "⌥Space u"),
        (None, None),
        ("Panels", None),
        ("New panel", "⌥Space c"),
        ("Rename the panel", "⌥Space r"),
        ("Close the panel", "⌥Space X"),
        ("Jump to the next agent that needs you", "⌥Space a"),
        (None, None),
        ("Terminal", None),
        ("New terminal in the panel", "⌥Space t"),
        ("View the history", "⌥Space v"),
    ]
    x, y = dialog(s, w, len(items) + 5)
    s.put(x + 4, y + 1, "Search commands", MUTED)
    s.right(x + w - 4, y + 1, "esc", MUTED)
    yy = y + 3
    for i, (t, k) in enumerate(items):
        if t and k is None:
            s.put(x + 4, yy, t, MUTED, bold=True)
        elif t:
            if i == 2:
                s.bgrow(x, yy, w, SELECT)
                s.put(x, yy, "┃", ACCENT)
            s.put(x + 4, yy, t, None)
            s.right(x + w - 4, yy, k, MUTED)
        yy += 1
    return "Help becomes a command palette: type to filter, Enter runs, keys on the right"


def scr_restore(s):
    base(s)
    s.dim()
    w = min(100, s.w - 8)
    groups = [
        ("claude", CLAUDE, "Claude Code", [("Fix login bug", "~/Projects/client", "2h"), ("Write release notes", "~/Projects/deck", "1d")]),
        ("opencode", None, "OpenCode", [("Redesign the settings page layout", "~/Projects/deck", "now"), ("Add retries to the uploads importer", "~/Projects/deck", "2m"), ("Fix the flaky socket reconnects", "~/Projects/deck", "7h")]),
        ("antigravity", AGY, "Antigravity", [("Import antigravity transcripts", "~/Projects/dotfiles", "18h")]),
    ]
    h = 3 + sum(len(g[3]) + 2 for g in groups) + 3
    x, y = dialog(s, w, h)
    s.put(x + 4, y + 1, "Search agent sessions", MUTED)
    s.right(x + w - 4, y + 1, "esc", MUTED)
    yy = y + 3
    for icon, icol, name, rows in groups:
        s.icon(x + 4, yy, icon, icol or MUTED)
        s.put(x + 7, yy, name, MUTED, bold=True)
        s.put(x + 7 + len(name) + 1, yy, str(len(rows)), MUTED)
        yy += 1
        for n, (t, d, a) in enumerate(rows):
            if name == "OpenCode" and n == 0:
                s.bgrow(x, yy, w, SELECT)
                s.put(x, yy, "┃", ACCENT)
            s.put(x + 7, yy, t, None)
            s.right(x + w - 4, yy, f"{d} · {a}", MUTED)
            yy += 1
        yy += 1
    band(s, x, y + h - 3, w, [("resume", "enter")], [("next agent", "tab")])
    return "Restore: one list grouped by agent, search on top, action band"


def scr_navigator(s):
    """The directory picker, laid out as yazi: parent | current | what is inside the hovered folder."""
    base(s)
    s.dim()
    w = min(s.w - 16, 100)
    h = min(s.h - 10, 23)  # 14 list rows: the dialog keeps its size while you move
    x, y = dialog(s, w, h, max(2, (s.h - h) // 3))
    s.put(x + 4, y + 1, "New space", None, bold=True)
    s.right(x + w - 4, y + 1, "esc", MUTED)
    # The path: the folder you are in (muted) and the hovered one. Tab makes it an input.
    s.bgrow(x + 4, y + 3, w - 8, ELEMENT)
    s.put(x + 6, y + 3, "~/Projects/", MUTED)
    s.put(x + 6 + 11, y + 3, "deck", None, bold=True)
    s.right(x + w - 6, y + 3, "4/9", MUTED)

    iw = w - 8
    pw, cw = iw * 3 // 10, iw * 4 // 10
    px, cx = x + 4, x + 4 + pw + 2
    vx, vw = cx + cw + 2, iw - pw - cw - 4
    top, rows = y + 5, h - 9

    def entry(ex, ew, yy, name, git=False, state=None):
        # A closed folder; an open one for the folder whose contents show in the next column.
        # A git repository has a small git mark at the right end of its row.
        if state == "hover":
            s.bgrow(ex - 2, yy, ew + 2, SELECT)
            s.put(ex - 2, yy, "┃", ACCENT)
        elif state == "path":
            s.bgrow(ex - 2, yy, ew + 2, ELEMENT)
        s.icon(ex, yy, "folder_open" if state else "folder", None if state else MUTED)
        s.put(ex + 3, yy, name[: ew - 7], None, bold=state == "hover")
        if git:
            s.icon(ex + ew - 3, yy, "git_mark", MUTED)

    parent = ["Applications", "Desktop", "Documents", "Downloads", "Library", "Movies", "Music", "Pictures", "Projects", "Public"]
    for i, n in enumerate(parent[:rows]):
        entry(px, pw, top + i, n, state="path" if n == "Projects" else None)
    current = [("analytics-site", True), ("backend", True), ("client", True), ("deck", True), ("dotfiles", True), ("landing-page", False), ("shop-backend", True), ("server", True), ("studio", True)]
    for i, (n, git) in enumerate(current[:rows]):
        entry(cx, cw, top + i, n, git=git, state="hover" if n == "deck" else None)
    for i, (n, git) in enumerate([("crates", False), ("docs", False), ("packaging", False), ("skills", False), ("target", False)][:rows]):
        entry(vx, vw, top + i, n, git=git)
    band(s, x, y + h - 3, w, [("create space", "enter")], [("open", "→"), ("up", "←"), ("filter", "/"), ("type a path", "tab"), ("recent", "ctrl+r"), ("hidden", ".")])
    return "New space: a directory picker laid out as yazi (parent | current | inside the highlighted folder), folders only"


def scr_newdialog(s):
    base(s)
    s.dim()
    items = [("terminal", None, "Terminal", "1"), ("claude", CLAUDE, "Claude", "2"), ("opencode", None, "OpenCode", "3"), ("antigravity", AGY, "Antigravity", "4")]
    w, h = 48, len(items) + 4
    x, y = dialog(s, w, h, s.h // 3)
    s.put(x + 4, y + 1, "New panel in deck", None, bold=True)
    s.right(x + w - 4, y + 1, "esc", MUTED)
    for i, (ic, col, t, k) in enumerate(items):
        yy = y + 3 + i
        if i == 1:
            s.bgrow(x, yy, w, SELECT)
            s.put(x, yy, "┃", ACCENT)
        s.icon(x + 4, yy, ic, col)
        s.put(x + 7, yy, t, None)
        s.right(x + w - 4, yy, k, MUTED)
    return "New session (prefix s, or the sidebar's New button): always this centred dialog; 1 to 4 or Enter chooses"


def scr_rename(s):
    base(s)
    s.dim()
    w = 56
    x, y = dialog(s, w, 8, s.h // 3)
    s.put(x + 4, y + 1, "Rename panel", None, bold=True)
    s.right(x + w - 4, y + 1, "esc", MUTED)
    s.bgrow(x + 4, y + 3, w - 8, ELEMENT)
    s.put(x + 6, y + 3, "api + tests", None)
    s.put(x + 6 + 11, y + 3, " ", None, bg=TFG)
    s.right(x + w - 4, y + 5, " Save ", TBG)
    s.bgrow(x + w - 4 - 6, y + 5, 6, ACCENT)
    return "Rename and other one-line inputs: a field and OpenCode's button; Enter saves"


def scr_sessions(s):
    base(s)
    s.dim()
    w = 72
    rows = [("main", "3 spaces · 8 terminals", True), ("work", "1 space · 2 terminals", False), ("scratch", "1 space · 1 terminal", False)]
    h = 3 + len(rows) + 1 + 3
    x, y = dialog(s, w, h)
    s.put(x + 4, y + 1, "Search sessions", MUTED)
    s.right(x + w - 4, y + 1, "esc", MUTED)
    for i, (n, d, cur) in enumerate(rows):
        yy = y + 3 + i
        if i == 0:
            s.bgrow(x, yy, w, SELECT)
            s.put(x, yy, "┃", ACCENT)
        if cur:
            s.put(x + 2, yy, "●", ACCENT)
        s.put(x + 4, yy, n, None)
        s.right(x + w - 4, yy, d, MUTED)
    band(s, x, y + h - 3, w, [("switch", "enter")], [("new", "ctrl+o"), ("rename", "ctrl+r"), ("kill", "ctrl+x")])
    return "Session picker: OpenCode's sessions list; the dot marks the session you are in"


def scr_scroll(s):
    base(s)
    # A right click on the "Fix login bug" row: the row keeps the hover shade, the menu opens at the pointer.
    s.bgrow(0, PAD + 4, SBW, ELEMENT)
    s.bgrow(0, PAD + 5, SBW, ELEMENT)
    x, y, w = 14, PAD + 5, 20
    s.fill(x, y, w, 4, ELEMENT)
    for i, (t, k) in enumerate([("Rename", "1"), ("Close", "2")]):
        if i == 0:
            s.bgrow(x, y + 1 + i, w, SELECT)
            s.put(x, y + 1 + i, "┃", ACCENT)
        s.put(x + 3, y + 1 + i, t, None)
        s.right(x + w - 3, y + 1 + i, k, MUTED)
    floating(s, "SCROLL", [("", "120/3400"), ("q", "exit"), ("v", "select"), ("/", "search"), ("y", "copy")])
    toast(s, "error", "config.toml:12:3: unknown colour \"blu\" (kept the previous config)")
    for yy in range(s.h):
        if s.c[yy][SBW - 1][0] == " ":
            s.put(SBW - 1, yy, "│", MUTED)
    return "Right-click menu on a row, the floating bar in scroll mode, an error toast, the sidebar's edge line as on hover"


def scr_collapsed(s):
    sidebar_collapsed(s)
    terminals(s, CBW)
    floating(s, "RESIZE", [("H J K L", "resize"), ("=", "reset")], CBW)
    return "Collapsed sidebar: the same strip as today (mark and number per terminal) on the shaded surface"


SCREENS = [scr_main, scr_confirm, scr_palette, scr_restore, scr_navigator, scr_newdialog, scr_rename, scr_sessions, scr_scroll, scr_collapsed]


def draw(i):
    cols, rows = os.get_terminal_size()
    s = Screen(cols, rows - 1)
    caption = SCREENS[i](s)
    sys.stdout.write(s.ansi())
    sys.stdout.write(f"\x1b[{rows};1H\x1b[0;2m\x1b[2K  {i + 1}/{len(SCREENS)}  {caption}   (n next · p prev · q quit)\x1b[0m")
    sys.stdout.flush()


def main():
    i = int(sys.argv[1]) - 1 if len(sys.argv) > 1 else 0
    fd = sys.stdin.fileno()
    old = termios.tcgetattr(fd)
    sys.stdout.write("\x1b[?1049h\x1b[?25l")
    try:
        tty.setraw(fd)
        while True:
            draw(i)
            k = os.read(fd, 8)
            if k in (b"q", b"\x03"):
                break
            if k in (b"n", b"\x1b[C", b" "):
                i = (i + 1) % len(SCREENS)
            if k in (b"p", b"\x1b[D"):
                i = (i - 1) % len(SCREENS)
    finally:
        termios.tcsetattr(fd, termios.TCSADRAIN, old)
        sys.stdout.write("\x1b[?25h\x1b[?1049l")
        sys.stdout.flush()


if __name__ == "__main__":
    main()
