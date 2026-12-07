# Links

Read when you need how links printed inside deck become clickable.

Deck draws each terminal's text into your outer terminal (Ghostty, iTerm2, WezTerm, kitty) and passes every link on to it as OSC 8. Because deck has the mouse, the outer terminal reports clicks to deck instead of opening links, so deck opens them itself: **ctrl+click** a link (left or right button) and deck hands its URI to the system's opener, `/usr/bin/open` on macOS and `xdg-open` on Linux, as its only argument and never through a shell. The click reaches neither the program nor deck's selection or menu. A link whose URI has no scheme (`https:`, `file:`, ...) is not opened, and an error [toast](keys.md#messages) says so; an opener that fails shows its error the same way. A ctrl+click off a link goes to the program as before.

## The mark

Every link, a program's or a detected one, is drawn with a dotted underline in the theme's muted colour (`[theme] muted`), on every row it covers, so you can see it without hovering. A linked cell whose program set an underline of its own keeps that underline and its colour. Cells an overlay covers carry no link and no mark; selected and highlighted cells keep both. Without truecolor the mark's colour is the nearest of the 256-colour palette, like every other colour. An outer terminal that does not draw dotted underlines shows a plain one, and one without coloured underlines uses the text colour.

## Program links

Many programs attach a link to the text they print, with OSC 8 (`ESC ] 8 ; ; <uri> ESC \`): Claude Code's and OpenCode's file and web links, `ls --hyperlink=always` (GNU `ls`; `gls` from coreutils on macOS), `gh`, `delta` and many other CLIs. Deck passes every such link to the outer terminal on the same cells, so the whole link opens from any of its cells, including when it wraps onto the next row.

```sh
printf '\e]8;;https://example.com\e\\a link\e]8;;\e\\ and \e]8;;file:///etc/hosts\e\\a file\e]8;;\e\\\n'
```

- **Any scheme** passes (`https`, `file`, `mailto`, ...): the opener decides what it opens, as the outer terminal's would outside deck.
- **The URI check.** The daemon keeps a link only when its URI is 1 to 2048 bytes and every byte is printable ASCII without the space (`0x21` to `0x7e`). Any other link is dropped and its text is kept, so no control character from a program reaches the outer terminal. The emulator itself drops an OSC 8 sequence of 2048 bytes or more, so in practice a URI must be a little shorter. The links of one row carry at most 16 KiB of URIs in all: past that, the row's further links are dropped and their text kept, so output whose links change at every cell cannot make a frame too large to send.
- **One link, one id.** Deck writes each link as `ESC ] 8 ; id=<id> ; <uri> ESC \` and closes it with `ESC ] 8 ; ; ESC \`. The id comes from the terminal, the URI and the position of the link's first cell, so every cell of the link, on every row it wraps to, carries the same id and the outer terminal treats it as one link. A link that continues from a row above the screen starts again on the first visible row.
- **Overlays.** A menu, dialog, the command palette, the floating bar, a toast or anything else drawn over a linked cell takes the link away from that cell. A selection, search highlighting and scroll mode keep it. Image cells never carry a link.
- **Outer terminals without OSC 8** ignore the sequence and show the text only.
- **Live upgrade and restart.** `deck upgrade` hands the emulator's state to the new daemon with the links in it, so links on screen and in the scrollback keep working. A daemon restart (`deck kill-server`, a crash, a reboot) starts every terminal fresh, without its screen ([persistence](persistence.md)): a link is back only once the program prints it again.

## Detected links

Deck also links plain URLs and paths of existing files that a program prints as text, each as one link across the rows it wraps onto, with the same ids and overlay rules as program links. A program's own link wins: text inside it gets no detected link.

```sh
echo https://example.com/a/very/long/path/that/wraps/onto/the/next/row/of/the/panel?q=1
echo "see README.md and src/main.rs:42, or $HOME/.zshrc"
```

- **URLs**: `http://`, `https://`, `ftp://`, `file://` and `mailto:`, then ASCII URL characters up to whitespace, a control or non-ASCII character, or one of `<>"` `` ` `` `{}|\^`. Trailing `.,:;!?'` stay out, and so does a trailing `)` or `]` unless the URL holds its opening pair (`https://en.wikipedia.org/wiki/Rust_(language)` keeps it). A URL over 2048 bytes is not linked.
- **Paths**: a word (cut at whitespace and at `"'` `` ` `` `()[]{}<>`, trailing `.,;!?:` dropped) that starts with `/`, `~/`, `./` or `../`, contains a `/`, or ends in an extension (`README.md`; not `3.14`, `1.2.3` or a word without one), at most 1024 bytes. A `:line` or `:line:col` suffix is part of the link but not of its target, at the end of the word (`src/main.rs:42`) or followed by `:` and more text, as compilers and `grep -n` print it (`foo.c:12:5: error`, `src/main.rs:42:fn main`: the link covers `foo.c:12:5` and `src/main.rs:42`). The link opens the file, and the line is not passed (`file://` URLs have no standard way to carry one).
- **Only when the path exists here.** A relative path is resolved against the terminal's directory, `~/` against your `HOME`; it is linked only when it names an existing file or directory on this machine, as `file://` and the absolute path. Output of a program on another machine (`ssh`) therefore links only paths that also exist locally, and opens the local file. Without a known directory, only absolute and `~/` paths are checked.
- **What printed text makes deck check.** The text on screen decides which local paths the client looks up (a `stat`, never a read): any program's output, a file you `cat` or a remote host's output can name any path on this machine, including one under an automount point such as `/net/<host>/...`, which can make the system mount it or reach for a network server.
- **The checks never hold the screen.** They run on a thread of the client: a path is unlinked until its answer arrives, then the screen redraws. An answer is fresh for 5 seconds; after that a path still on screen is checked again and keeps its link meanwhile, and an answer is dropped once it is 10 seconds old. At most 4096 answers are kept (the least recently used go first), at most 256 paths wait to be checked (more are checked on a later draw), and at most 1024 paths of one terminal are looked at; paths past those on a crowded screen are not linked.
- **A check that hangs.** The checks run one at a time on a single thread. A path on a dead network mount can hold that thread for as long as the system does, possibly for good: while it waits, no new path gets a link, and paths already linked lose their link once their answer is 10 seconds old. The screen keeps drawing; restarting the client (detach and attach again) starts a new thread.
- **A `cd` without OSC 7.** Deck learns a terminal's directory from OSC 7 when the shell sends it, else by asking the system every few seconds. In a shell without OSC 7, a relative path printed right after a `cd` may be checked against the previous directory until deck next asks.

Deck opens a link on ctrl+click itself ([keys](keys.md#mouse-and-focus)); an outer terminal that handles its own link gesture (cmd+click in some setups) before reporting the click opens the link too.

Links are not part of `deck capture`, search or copied text.
