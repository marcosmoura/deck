//! Claude Code's usage limits read from its interactive TUI (DECK-59 sub-spec 12). `claude -p
//! /usage` scans every local session before it prints (about 35 s); the TUI's `/usage` draws
//! the limits at once and scans afterwards. The daemon runs Claude Code in a hidden PTY of its
//! own and feeds each screen, read by [`crate::screen`], to a [`UsageRun`], which answers the
//! keys to send next or a verdict. Pure: no I/O.

use crate::agent_info::claude::usage_line;
use crate::agent_info::{METERS_MAX, Meter};
use crate::keys::KeyCode;
use crate::open_subagent::{claude_menu_offers, claude_prompt};
use crate::screen::Screen;

/// The command typed into the prompt.
pub const USAGE: &str = "/usage";

/// What to do after a screen.
#[derive(Debug, Clone, PartialEq)]
pub enum UsageStep {
    /// Send these keys, then read the screen again.
    Keys(Vec<KeyCode>),
    /// Nothing recognised yet: wait for more output.
    Wait,
    /// The limits, drawn whole.
    Done(Vec<Meter>),
    /// A screen the run must not answer (a trust dialog for another folder).
    Stop,
}

/// The looks at an unchanged dialog after which its `↓` is sent again.
const RESEND_AFTER: u8 = 4;
/// The times a dialog that came back is answered again.
const MAX_RESETS: u8 = 3;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Phase {
    /// Before the prompt: the trust dialog may come.
    Start,
    /// `↓` sent to the dialog: `Yes` awaited, `↓` again after [`RESEND_AFTER`] looks without
    /// it (a key that came before the dialog took input is lost).
    TrustDown(u8),
    /// The dialog answered.
    Trusted,
    /// `/usage` typed, its completion menu awaited.
    Typed,
    /// `Enter` sent: the limits awaited.
    Entered,
}

/// One usage run, fed with screens.
#[derive(Debug, Clone)]
pub struct UsageRun {
    /// The ways the trust dialog may name deck's own folder (its path, its real path).
    folders: Vec<String>,
    phase: Phase,
    /// The times the dialog came back after its `Enter`.
    resets: u8,
}

impl UsageRun {
    /// A run in the folder named by any of `folders`.
    pub fn new(folders: Vec<String>) -> Self {
        Self {
            folders,
            phase: Phase::Start,
            resets: 0,
        }
    }

    /// The next step for the screen as it is now.
    pub fn step(&mut self, screen: &Screen) -> UsageStep {
        match self.phase {
            Phase::Start | Phase::TrustDown(_) | Phase::Trusted => {
                if let Some(folder) = trust_dialog(screen) {
                    if !self.folders.contains(&folder) {
                        return UsageStep::Stop;
                    }
                    return match self.phase {
                        Phase::Start => {
                            self.phase = Phase::TrustDown(0);
                            UsageStep::Keys(vec![KeyCode::Down])
                        }
                        Phase::TrustDown(_) if yes_selected(screen) => {
                            self.phase = Phase::Trusted;
                            UsageStep::Keys(vec![KeyCode::Enter])
                        }
                        Phase::TrustDown(looks) if looks + 1 >= RESEND_AFTER => {
                            self.phase = Phase::TrustDown(0);
                            UsageStep::Keys(vec![KeyCode::Down])
                        }
                        Phase::TrustDown(looks) => {
                            self.phase = Phase::TrustDown(looks + 1);
                            UsageStep::Wait
                        }
                        // The dialog back with `No` selected (an `Enter` it took too soon resets
                        // it, seen live): answered again, a few times at most.
                        Phase::Trusted if !yes_selected(screen) && self.resets < MAX_RESETS => {
                            self.resets += 1;
                            self.phase = Phase::TrustDown(0);
                            UsageStep::Keys(vec![KeyCode::Down])
                        }
                        Phase::Trusted if !yes_selected(screen) => UsageStep::Stop,
                        _ => UsageStep::Wait,
                    };
                }
                match claude_prompt(screen) {
                    Some((_, true)) => {
                        self.phase = Phase::Typed;
                        UsageStep::Keys(USAGE.chars().map(KeyCode::Char).collect())
                    }
                    _ => UsageStep::Wait,
                }
            }
            Phase::Typed => {
                let typed = claude_prompt(screen).is_some_and(|(text, _)| text == USAGE);
                if typed && claude_menu_offers(screen, USAGE) {
                    self.phase = Phase::Entered;
                    UsageStep::Keys(vec![KeyCode::Enter])
                } else {
                    UsageStep::Wait
                }
            }
            Phase::Entered => limits(screen).map_or(UsageStep::Wait, UsageStep::Done),
        }
    }
}

/// Whether the trust dialog's selection is on `Yes, I trust this folder`.
fn yes_selected(screen: &Screen) -> bool {
    (0..screen.rows.len()).any(|y| screen.text(y).trim() == "❯ Yes, I trust this folder")
}

/// The folder Claude Code's trust dialog names (`Accessing workspace:` then the path), when
/// the dialog (`Yes, I trust this folder`) is on screen.
fn trust_dialog(screen: &Screen) -> Option<String> {
    let rows: Vec<String> = (0..screen.rows.len())
        .map(|y| screen.text(y).trim().to_string())
        .collect();
    if !rows.iter().any(|r| r.ends_with("Yes, I trust this folder")) {
        return None;
    }
    let at = rows.iter().position(|r| r == "Accessing workspace:")?;
    // The path, after a blank row, which a narrow dialog wraps over rows, up to the blank
    // row under it.
    let path: String = rows
        .get(at + 1..)?
        .iter()
        .skip_while(|r| r.is_empty())
        .take_while(|r| !r.is_empty())
        .map(String::as_str)
        .collect();
    (!path.is_empty()).then_some(path)
}

/// Whether `title` is the title row of a limit's block.
fn is_title(title: &str) -> bool {
    title == "Current session" || (title.starts_with("Current week (") && title.ends_with(')'))
}

/// What follows the limits, so they are drawn whole when one of these is under them.
fn is_after(row: &str) -> bool {
    row.starts_with("What's contributing") || row.starts_with("Usage credits") || row == "Session"
}

/// The limits of the `Usage` tab, once drawn whole: blocks of a title row (`Current
/// session`, `Current week (all models)`, `Current week (<model>)`), a row ending `<n>% used`
/// (a bar before it) and a `Resets …` row, then what follows them (`What's contributing`,
/// `Usage credits`, `Session`). Each block is the line `claude -p /usage` prints for it and
/// read by the same rules ([`usage_line`]), so the meters are those of the print mode. `None`
/// while a block is half drawn, nothing follows the blocks, or none is drawn.
fn limits(screen: &Screen) -> Option<Vec<Meter>> {
    let rows: Vec<String> = (0..screen.rows.len())
        .map(|y| screen.text(y).trim().to_string())
        .collect();
    let next =
        |from: usize| (from..rows.len()).find(|&y| rows.get(y).is_some_and(|r| !r.is_empty()));
    let mut meters = Vec::new();
    let mut y = 0;
    let mut end = None;
    while y < rows.len() {
        let title = rows.get(y)?;
        if !is_title(title) {
            if !meters.is_empty() && is_after(title) {
                end = Some(y);
                break;
            }
            y += 1;
            continue;
        }
        // A title with nothing drawn under it yet: the block is half drawn.
        let used_at = next(y + 1)?;
        let used = rows.get(used_at)?;
        let Some(number) = used.strip_suffix("% used") else {
            // No `% used` row: no limit's block; that row is looked at on its own.
            y = used_at;
            continue;
        };
        let digits: String = number
            .chars()
            .rev()
            .take_while(|c| c.is_ascii_digit() || *c == '.')
            .collect::<Vec<_>>()
            .into_iter()
            .rev()
            .collect();
        let mut line = format!("{title}: {digits}% used");
        y = used_at + 1;
        if let Some(reset_at) = next(y)
            && let Some(reset) = rows.get(reset_at).and_then(|r| r.strip_prefix("Resets "))
        {
            line.push_str(" · resets ");
            line.push_str(reset);
            y = reset_at + 1;
        }
        // A block that does not read as a limit is skipped, as print mode skips its line.
        if let Some(meter) = usage_line(&line) {
            meters.push(meter);
        }
    }
    end?;
    meters.truncate(METERS_MAX);
    (!meters.is_empty()).then_some(meters)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agent_info::parse_claude_usage;

    macro_rules! fixture {
        ($name:literal) => {
            Screen::parse(include_str!(concat!(
                "../../tests/fixtures/claude-usage/",
                $name,
                ".ansi"
            )))
        };
    }

    const FOLDER: &str = "/home/sample-user1/.cache/deck-rec2/usage-dir";

    fn run() -> UsageRun {
        UsageRun::new(vec![FOLDER.to_string()])
    }

    fn typed() -> UsageStep {
        UsageStep::Keys(USAGE.chars().map(KeyCode::Char).collect())
    }

    #[test]
    fn a_whole_run_answers_the_trust_dialog_types_usage_and_reads_the_limits() {
        let mut r = run();
        assert_eq!(
            r.step(&fixture!("u-01-trust")),
            UsageStep::Keys(vec![KeyCode::Down])
        );
        // `Yes` selected: `Enter`.
        assert_eq!(
            r.step(&yes_selected_dialog()),
            UsageStep::Keys(vec![KeyCode::Enter])
        );
        // Still the dialog with `Yes`: no second answer.
        assert_eq!(r.step(&yes_selected_dialog()), UsageStep::Wait);
        assert_eq!(r.step(&fixture!("u-02-ready")), typed());
        // Typed, the menu not drawn yet: waits.
        assert_eq!(r.step(&fixture!("u-02-ready")), UsageStep::Wait);
        assert_eq!(
            r.step(&fixture!("u-03-menu")),
            UsageStep::Keys(vec![KeyCode::Enter])
        );
        assert_eq!(r.step(&fixture!("u-03-menu")), UsageStep::Wait);
        let UsageStep::Done(meters) = r.step(&fixture!("u-04-usage")) else {
            panic!("no limits");
        };
        // The same meters as the print mode gives for the same values.
        let printed = "Current week (all models): 1% used · resets Dec 12 at 10am (UTC)\n\
                       Current week (Fable): 0% used · resets Dec 12 at 10am (UTC)\n";
        assert_eq!(Some(meters), parse_claude_usage(printed));
    }

    /// u-01 with the selection moved to `Yes`, as `↓` draws it.
    fn yes_selected_dialog() -> Screen {
        let text = include_str!("../../tests/fixtures/claude-usage/u-01-trust.ansi")
            .replace(
                " \x1b[0;38;2;180;190;254m❯\x1b[0m \x1b[0;38;2;180;190;254mNo,\x1b[0m \x1b[0;38;2;180;190;254mexit\x1b[0m",
                "   No, exit",
            )
            .replace("   Yes, I trust this folder", " ❯ Yes, I trust this folder");
        Screen::parse(&text)
    }

    #[test]
    fn a_lost_down_in_the_trust_dialog_is_sent_again() {
        let mut r = run();
        assert_eq!(
            r.step(&fixture!("u-01-trust")),
            UsageStep::Keys(vec![KeyCode::Down])
        );
        for _ in 1..RESEND_AFTER {
            assert_eq!(r.step(&fixture!("u-01-trust")), UsageStep::Wait);
        }
        assert_eq!(
            r.step(&fixture!("u-01-trust")),
            UsageStep::Keys(vec![KeyCode::Down])
        );
        assert_eq!(
            r.step(&yes_selected_dialog()),
            UsageStep::Keys(vec![KeyCode::Enter])
        );
    }

    #[test]
    fn a_dialog_that_comes_back_is_answered_again_a_few_times() {
        let mut r = run();
        for _ in 0..=MAX_RESETS {
            assert_eq!(
                r.step(&fixture!("u-01-trust")),
                UsageStep::Keys(vec![KeyCode::Down])
            );
            assert_eq!(
                r.step(&yes_selected_dialog()),
                UsageStep::Keys(vec![KeyCode::Enter])
            );
        }
        assert_eq!(r.step(&fixture!("u-01-trust")), UsageStep::Stop);
    }

    #[test]
    fn a_ready_prompt_with_no_dialog_types_at_once() {
        assert_eq!(run().step(&fixture!("u-02-ready")), typed());
    }

    #[test]
    fn a_trust_dialog_for_another_folder_is_a_stop() {
        let mut r = UsageRun::new(vec!["/home/u/.local/state/deck/claude-usage".into()]);
        assert_eq!(r.step(&fixture!("u-01-trust")), UsageStep::Stop);
    }

    #[test]
    fn half_drawn_limits_and_unknown_screens_wait() {
        let whole = include_str!("../../tests/fixtures/claude-usage/u-04-usage.ansi");
        let entered = || {
            let mut r = run();
            r.step(&fixture!("u-02-ready"));
            r.step(&fixture!("u-03-menu"));
            r
        };
        // Cut after the first block's `% used`: the rest not drawn yet.
        let cut = whole
            .find("Current week (Fable)")
            .map(|at| whole.get(..at).unwrap_or(whole))
            .unwrap_or(whole);
        assert_eq!(entered().step(&Screen::parse(cut)), UsageStep::Wait);
        // Blocks drawn, nothing under them yet.
        let cut = whole
            .find("What's contributing")
            .map(|at| whole.get(..at).unwrap_or(whole))
            .unwrap_or(whole);
        assert_eq!(entered().step(&Screen::parse(cut)), UsageStep::Wait);
        // An unknown screen, at any phase.
        let unknown = Screen::parse("something else entirely\n");
        assert_eq!(run().step(&unknown), UsageStep::Wait);
        assert_eq!(entered().step(&unknown), UsageStep::Wait);
        // The limits never count before `/usage` was entered.
        assert_eq!(run().step(&fixture!("u-04-usage")), UsageStep::Wait);
    }

    /// A run that typed `/usage` and pressed `Enter`.
    fn entered() -> UsageRun {
        let mut r = run();
        r.step(&fixture!("u-02-ready"));
        r.step(&fixture!("u-03-menu"));
        r
    }

    #[test]
    fn a_block_that_does_not_read_as_a_limit_is_skipped() {
        let screen = Screen::from_lines([
            "  Current week (all models)",
            "  ███▌                        lots% used",
            "  Resets Dec 12 at 9:59am (UTC)",
            "",
            "  Current session",
            "  Limits are unavailable right now",
            "",
            "  Current week (Fable)",
            "                              7% used",
            "  Resets Dec 12 at 9:59am (UTC)",
            "",
            "  What's contributing to your usage?",
        ]);
        let printed = "Current week (Fable): 7% used · resets Dec 12 at 9:59am (UTC)\n";
        assert_eq!(
            entered().step(&screen),
            UsageStep::Done(parse_claude_usage(printed).unwrap())
        );
        // The same blocks with the last one only half drawn: it waits.
        let half = Screen::from_lines([
            "  Current week (all models)",
            "  ███▌                        lots% used",
            "",
            "  Current week (Fable)",
        ]);
        assert_eq!(entered().step(&half), UsageStep::Wait);
        // No block that reads as a limit: it waits (and the run fails at its time limit).
        let none = Screen::from_lines([
            "  Current week (all models)",
            "                              lots% used",
            "",
            "  What's contributing to your usage?",
        ]);
        assert_eq!(entered().step(&none), UsageStep::Wait);
    }

    #[test]
    fn a_current_session_block_is_the_five_hour_meter() {
        let screen = Screen::from_lines([
            "  Current session",
            "  ████▌                       12% used",
            "  Resets 3pm (UTC)",
            "",
            "  Current week (all models)",
            "                              13% used",
            "  Resets Dec 12 at 9:59am (UTC)",
            "",
            "  Session",
        ]);
        let mut r = run();
        r.step(&fixture!("u-02-ready"));
        r.step(&fixture!("u-03-menu"));
        let printed = "Current session: 12% used · resets 3pm (UTC)\n\
                       Current week (all models): 13% used · resets Dec 12 at 9:59am (UTC)\n";
        assert_eq!(
            r.step(&screen),
            UsageStep::Done(parse_claude_usage(printed).unwrap())
        );
    }
}
