# macOS app

Deck.app runs deck as an app of its own on macOS: "Deck" in the Dock and the app switcher, with its own icon, and deck in a window with no titlebar and no window buttons. It needs Ghostty, whose config it uses, and an installed `deck`.

## Building and installing

`just app` builds Deck.app with `packaging/macos/build.sh` into `target/app/` and copies it into `$APP_DIR` (default `~/Applications`), replacing an older copy. Build it after `just install`, which puts the `deck` it runs in place. The build needs `swiftc` from Xcode's command-line tools; it compiles `packaging/macos/Deck.swift`, makes the icon from `packaging/macos/Deck.png` (the icon's source, `Deck.svg`, rendered at 1024 px; re-render the PNG after editing the SVG), writes `Info.plist` with the workspace version, and signs the app ad hoc, for the Mac that built it. Deck.app is not part of the releases or the Homebrew formula.

## What it does

Deck.app (bundle id `io.github.marcosmoura.deck`) starts a Ghostty instance of its own, apart from any Ghostty already open, with `deck` as its command. That instance reads the user's normal Ghostty config, then these overrides:

| Setting                                | Why                                                                                                                         |
| -------------------------------------- | --------------------------------------------------------------------------------------------------------------------------- |
| `macos-titlebar-style = hidden`        | no titlebar and no window buttons; the frame and rounded corners stay                                                       |
| `macos-hidden = always`                | no second Ghostty icon in the Dock or the app switcher: Deck.app is it                                                      |
| `window-save-state = never`            | the window does not restore Ghostty tabs or splits                                                                          |
| `confirm-close-surface = false`        | closing the window only detaches deck; the sessions keep running                                                            |
| `wait-after-command = false`           | the window closes as soon as deck detaches                                                                                  |
| `quit-after-last-window-closed = true` | Ghostty, and with it Deck.app, quits when deck's window closes                                                              |
| `window-padding-x = 0`, `-y`           | deck draws its own margins                                                                                                  |
| `env = DECK_APP=<bundle id>`           | the client knows it runs in Deck.app ([agents](agents.md#attention))                                                        |
| `-e <shell> -l -i -c "exec '<deck>'"`  | the command: deck in the user's login, interactive shell, so it has the environment (`PATH` and the rest) a Ghostty tab has |

`deck` is the first executable of `~/.local/bin/deck`, `/opt/homebrew/bin/deck` and `/usr/local/bin/deck`, else what `command -v deck` prints in the user's shell started the same way (`<shell> -l -i -c`, given 5 seconds). The shell is the one the user database records for the user, else `$SHELL`, else `/bin/zsh`. `DECK_APP` is already set while the shell's startup files run, so a line that should not run in Deck.app (one that starts tmux, say) can test it.

- A click on Deck in the Dock, choosing it in the app switcher, or opening Deck.app again brings deck's window forward. A second Deck.app never starts.
- Closing the window, or detaching deck, quits Deck.app. Quitting Deck.app closes the window. Either way, and also when Deck.app is quit from the Dock, the deck daemon and its sessions keep running: deck starts the daemon as a job of your `launchd` session, so macOS does not count it as one of Deck.app's processes ([sessions](sessions.md#attach)). A daemon started by an older deck needs one restart (`deck kill-server`, then `deck`) for that.
- For the same reason, programs in deck do not use Ghostty's or Deck.app's privacy permissions: macOS asks once for `deck` itself, per folder (Documents, Desktop, Downloads), for the local network and for driving other apps, or you give `deck` Full Disk Access in System Settings ([privacy](privacy.md#things-that-may-surprise-you)).
- Without Ghostty, or without a `deck` it can find, Deck.app shows an alert that says what to install, and quits.
- A deck notification clicked while Deck.app runs brings Deck.app forward, not the user's other Ghostty ([agents](agents.md#attention)).

## Limits

- While deck's window is in front, the menu bar shows Ghostty's menus, and Ghostty's own shortcuts (copy, paste, font size, new window) work as in Ghostty.
- A new Ghostty window opened there (Cmd-N) runs a shell, not deck, and keeps Deck.app running after deck's window closes, until it is closed too.
- While Deck.app runs, a deck client in the user's other Ghostty may have its notification click or raise answered by Deck's instance, since both share Ghostty's bundle id.
- A hidden Ghostty does not follow keyboard layout changes on its own, a macOS limit that Ghostty documents for `macos-hidden`.
- With no titlebar, the window has nothing to drag it by: it is resized from its edges, and moved with macOS's window tiling or a window manager.
- macOS only; it needs Ghostty 1.2 or later (`macos-hidden`, `env`).
