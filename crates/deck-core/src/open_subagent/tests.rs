//! The steps over the screens recorded on 7 Dec 2026 (Claude Code 2.1.335, Antigravity
//! 1.5.23), scrubbed of the account and its paths, and two hand-made from them.

use super::*;

macro_rules! fixture {
    ($name:literal) => {
        Screen::parse(include_str!(concat!(
            "../../tests/fixtures/open-subagent/",
            $name,
            ".ansi"
        )))
    };
}

/// `name`'s capture with `from` replaced by `to`: a screen the recordings lack.
macro_rules! edited {
    ($name:literal, $from:expr, $to:expr) => {
        Screen::parse(
            &include_str!(concat!(
                "../../tests/fixtures/open-subagent/",
                $name,
                ".ansi"
            ))
            .replacen($from, $to, 1),
        )
    };
}

use KeyCode::{Down, Enter, Esc, Up};

/// The conversation id the recorded detail view shows (the alpha probe's).
const ALPHA_ID: &str = "b1a96729-6f44-4cbc-9864-512d93c434a7";

fn target(title: &str, running: bool) -> Target {
    Target {
        title: title.into(),
        running,
        conversation: None,
        nth: 0,
        of: 1,
    }
}

fn claude(title: &str, running: bool) -> Opener {
    Opener::new(Agent::Claude, target(title, running)).unwrap()
}

fn agy(title: &str, conversation: &str) -> Opener {
    let t = Target {
        conversation: Some(conversation.into()),
        ..target(title, true)
    };
    Opener::new(Agent::Antigravity, t).unwrap()
}

fn keys(list: &[KeyCode]) -> Step {
    Step::Keys(list.to_vec())
}

fn typed(text: &str) -> Step {
    Step::Keys(text.chars().map(KeyCode::Char).collect())
}

#[test]
fn an_empty_prompt_types_the_command_and_a_draft_or_no_prompt_stops() {
    // Claude Code, a finished subagent from an empty prompt: `/tasks`.
    let mut o = claude("Probe alpha task", false);
    assert_eq!(o.typed(), None);
    assert_eq!(o.step(&fixture!("cc-01-empty")), typed("/tasks"));
    assert_eq!(o.typed(), Some("/tasks"));
    // A draft, or no prompt found: the notice, and no key.
    for screen in [fixture!("cc-02-draft"), Screen::parse("$ ls\nfoo")] {
        let mut o = claude("Probe alpha task", false);
        assert_eq!(o.step(&screen), Step::Stop(Stop::Draft));
        assert_eq!(o.typed(), None);
    }
    // Antigravity: its placeholder and the bare `>` are empty, a draft is not.
    for screen in [
        fixture!("ag-02-empty"),
        fixture!("ag-02b-empty-after-clear"),
    ] {
        assert_eq!(agy("Probe alpha", ALPHA_ID).step(&screen), typed("/agents"));
    }
    assert_eq!(
        agy("Probe alpha", ALPHA_ID).step(&fixture!("ag-03-draft")),
        Step::Stop(Stop::Draft)
    );
    assert_eq!(
        Stop::Draft.notice(Agent::Antigravity),
        "type nothing in Antigravity's prompt, then click again"
    );
}

#[test]
fn the_dim_placeholder_of_a_transcript_view_is_an_empty_prompt() {
    // A running subagent in the panel: `↓` from a transcript view's empty prompt.
    let mut o = claude("Probe beta task", true);
    assert_eq!(o.step(&fixture!("cc-12-transcript-prompt")), keys(&[Down]));
    // A finished one opens from the main view only.
    let mut o = claude("Probe gamma task", false);
    assert_eq!(
        o.step(&fixture!("cc-12-transcript-prompt")),
        Step::Stop(Stop::GoBack)
    );
    assert_eq!(o.typed(), None);
    assert_eq!(
        Stop::GoBack.notice(Agent::Claude),
        "go back to the main conversation in Claude Code, then click again"
    );
}

#[test]
fn an_open_list_or_view_stops_with_no_key_and_the_own_view_is_done() {
    let open = Step::Stop(Stop::ListOpen);
    assert_eq!(
        claude("Probe alpha task", false).step(&fixture!("cc-05-tasks-list")),
        open
    );
    for screen in [
        fixture!("ag-06-agents-panel"),
        fixture!("ag-07-agents-alpha-selected"),
        fixture!("ag-08-detail"),
        fixture!("ag-hand-collapsed-group"),
    ] {
        assert_eq!(agy("Probe beta", "another-id").step(&screen), open);
    }
    assert_eq!(
        Stop::ListOpen.notice(Agent::Claude),
        "close the list in Claude Code, then click again"
    );
    // The subagent's own view already shown: done, with no key.
    for screen in [
        fixture!("cc-12-transcript-prompt"),
        fixture!("cc-15-done-transcript"),
        fixture!("cc-17-running-transcript"),
    ] {
        assert_eq!(claude("Probe alpha task", true).step(&screen), Step::Done);
    }
    assert_eq!(
        agy("Probe alpha", ALPHA_ID).step(&fixture!("ag-08-detail")),
        Step::Done
    );
}

#[test]
fn a_running_subagent_opens_through_the_panel_and_its_close_never_sends_esc() {
    let mut o = claude("Probe alpha task", true);
    // The panel is found first; only then `↓`.
    assert_eq!(o.step(&fixture!("cc-03-working")), keys(&[Down]));
    // The same screen again: the key has not shown yet.
    assert_eq!(o.step(&fixture!("cc-03-working")), Step::Wait);
    // A footer item took the focus (`enter to view tasks`): `↓` again, towards `main`.
    assert_eq!(o.step(&fixture!("cc-13-panel-focused")), keys(&[Down]));
    // On its row: `Enter`.
    assert_eq!(
        o.step(&fixture!("cc-16-working-panel-selected")),
        keys(&[Enter])
    );
    assert_eq!(
        o.step(&fixture!("cc-16-working-panel-selected")),
        Step::Wait
    );
    // Done when the transcript view's rule ends with the description.
    assert_eq!(o.step(&fixture!("cc-17-running-transcript")), Step::Done);

    // `main` selected, the subagent under it: `↓`; another row above it: `↓`; past it: `↑`.
    let mut beta = claude("Probe beta task", true);
    beta.step(&fixture!("cc-03-working"));
    assert_eq!(beta.step(&fixture!("cc-14-back-main")), keys(&[Down]));
    // (cc-16, recorded apart, has its selected row where cc-14 has `main`: a new opener.)
    let mut beta = claude("Probe beta task", true);
    beta.step(&fixture!("cc-03-working"));
    assert_eq!(
        beta.step(&fixture!("cc-16-working-panel-selected")),
        keys(&[Down])
    );
    let mut alpha = claude("Probe alpha task", true);
    alpha.step(&fixture!("cc-03-working"));
    let below = from_rows(
        rows_of(&fixture!("cc-16-working-panel-selected"))
            .into_iter()
            .map(|t| match t.strip_prefix("❯ ◯") {
                Some(rest) => format!("  ◯{rest}"),
                None if t.starts_with("  ◯") && t.contains("Probe beta task") => {
                    format!("❯{}", &t[1..])
                }
                None => t,
            })
            .collect(),
    );
    assert_eq!(alpha.step(&below), keys(&[Up]));

    // A timeout in the panel: `↑` past the selected row and the footer item until the footer
    // shows `↓ to manage`; never `Esc`.
    let mut o = claude("Probe beta task", true);
    o.step(&fixture!("cc-03-working"));
    o.give_up();
    assert!(o.closing());
    assert_eq!(
        o.step(&fixture!("cc-16-working-panel-selected")),
        keys(&[Up])
    );
    assert_eq!(o.step(&fixture!("cc-13-panel-focused")), keys(&[Up]));
    assert_eq!(
        o.step(&fixture!("cc-07-after-esc")),
        Step::Stop(Stop::Failed)
    );
    // In a transcript view (footer `esc to stop`) too.
    let mut o = claude("Probe beta task", true);
    o.step(&fixture!("cc-12-transcript-prompt"));
    o.give_up();
    assert_eq!(
        o.step(&fixture!("cc-19-panel-from-transcript")),
        keys(&[Up])
    );
    assert_eq!(o.step(&fixture!("cc-18-footer-item-focused")), keys(&[Up]));
    assert_eq!(
        o.step(&fixture!("cc-12-transcript-prompt")),
        Step::Stop(Stop::Failed)
    );
}

#[test]
fn the_agents_own_redraw_never_passes_for_a_keys_effect() {
    // `↓` sent on cc-03; the agent redraws only its clock: still waiting, no second `↓`.
    let mut o = claude("Probe alpha task", true);
    assert_eq!(o.step(&fixture!("cc-03-working")), keys(&[Down]));
    let ticked = edited!("cc-03-working", "since 18:29", "since 18:30");
    assert_ne!(ticked, fixture!("cc-03-working"));
    assert_eq!(o.step(&ticked), Step::Wait);
    // The `↓` lands (a footer item takes the focus): the next one.
    assert_eq!(o.step(&fixture!("cc-13-panel-focused")), keys(&[Down]));
    // In the `/tasks` list: `↓` on beta, a redraw of the list with beta still selected.
    let mut o = claude("Probe alpha task", false);
    o.step(&fixture!("cc-09-idle-after"));
    o.step(&fixture!("cc-04-tasks-typed"));
    assert_eq!(o.step(&fixture!("cc-10-tasks-done")), keys(&[Down]));
    let redrawn = edited!("cc-10-tasks-done", "Worked for 7s", "Worked for 8s");
    assert_ne!(redrawn, fixture!("cc-10-tasks-done"));
    assert_eq!(o.step(&redrawn), Step::Wait);
    assert_eq!(
        o.step(&fixture!("cc-11-tasks-second-selected")),
        keys(&[Enter])
    );
    // A closing `Esc`: the list redrawn but still open is no reason for a second one.
    let mut o = claude("Probe alpha task", false);
    o.step(&fixture!("cc-09-idle-after"));
    o.step(&fixture!("cc-04-tasks-typed"));
    assert_eq!(o.step(&fixture!("cc-05-tasks-list")), keys(&[Esc]));
    let still = edited!("cc-05-tasks-list", "Brewed for 1s", "Brewed for 2s");
    assert_eq!(o.step(&still), Step::Wait);
    assert_eq!(
        o.step(&fixture!("cc-07-after-esc")),
        Step::Stop(Stop::NoLongerListed)
    );
    // Antigravity: `↑` from `default`, the manager redrawn with its clocks only.
    let mut o = agy("Probe alpha", ALPHA_ID);
    o.step(&fixture!("ag-02-empty"));
    o.step(&fixture!("ag-05-agents-typed"));
    assert_eq!(o.step(&fixture!("ag-06-agents-panel")), keys(&[Up]));
    let redrawn = edited!("ag-06-agents-panel", "13s", "14s");
    assert_eq!(o.step(&redrawn), Step::Wait);
    assert_eq!(
        o.step(&fixture!("ag-07-agents-alpha-selected")),
        keys(&[Enter])
    );
}

#[test]
fn one_character_under_the_cursor_is_a_draft_and_the_placeholder_is_not() {
    // `x` typed, then `←`: the cursor covers it, drawn inverse.
    let under = edited!("cc-01-empty", "\x1b[0;7m \x1b[0m", "\x1b[0;7mx\x1b[0m");
    assert_eq!(
        claude("Probe alpha task", false).step(&under),
        Step::Stop(Stop::Draft)
    );
    // The transcript view's dim placeholder, its first letter under the cursor: empty.
    assert_eq!(
        claude("Probe beta task", true).step(&fixture!("cc-12-transcript-prompt")),
        keys(&[Down])
    );
}

#[test]
fn a_shared_title_never_counts_as_already_shown() {
    // cc-12 shows alpha's transcript; deck knows two subagents titled so.
    let two = Target {
        of: 2,
        ..target("Probe alpha task", true)
    };
    let mut o = Opener::new(Agent::Claude, two).unwrap();
    assert_ne!(o.step(&fixture!("cc-12-transcript-prompt")), Step::Done);
}

#[test]
fn only_the_lists_footer_says_it_is_open() {
    // `Esc to close` in the conversation is not the `/tasks` list.
    let said = edited!(
        "cc-09-idle-after",
        "nothing to act on.",
        "nothing to act on. Esc to close"
    );
    assert_eq!(
        claude("Probe alpha task", false).step(&said),
        typed("/tasks")
    );
}

#[test]
fn from_a_transcript_view_the_footer_item_comes_before_main() {
    let mut o = claude("Probe beta task", true);
    assert_eq!(o.step(&fixture!("cc-12-transcript-prompt")), keys(&[Down]));
    assert_eq!(
        o.step(&fixture!("cc-18-footer-item-focused")),
        keys(&[Down])
    );
    // `main` (row 47) selected, beta at row 49: `↓`.
    assert_eq!(
        o.step(&fixture!("cc-19-panel-from-transcript")),
        keys(&[Down])
    );
}

#[test]
fn the_panel_already_focused_is_where_the_driver_starts() {
    // cc-16: no cursor in the prompt, alpha's row selected.
    let mut o = claude("Probe alpha task", true);
    assert_eq!(
        o.step(&fixture!("cc-16-working-panel-selected")),
        keys(&[Enter])
    );
    let mut o = claude("Probe beta task", true);
    assert_eq!(
        o.step(&fixture!("cc-16-working-panel-selected")),
        keys(&[Down])
    );
    // cc-13: a footer item has the focus: on to `main`.
    let mut o = claude("Probe beta task", true);
    assert_eq!(o.step(&fixture!("cc-13-panel-focused")), keys(&[Down]));
    // The driver did not focus it, so a stop leaves it as it was.
    let mut o = claude("Probe zeta task", true);
    assert_eq!(
        o.step(&fixture!("cc-16-working-panel-selected")),
        Step::Stop(Stop::Failed)
    );
}

#[test]
fn no_down_without_a_panel() {
    // Running in deck's info, but no panel under the prompt (cc-09): as a finished one.
    let mut o = claude("Probe alpha task", true);
    assert_eq!(o.step(&fixture!("cc-09-idle-after")), typed("/tasks"));
    // A panel without the subagent's row: the same.
    let mut o = claude("Probe gamma task", true);
    assert_eq!(o.step(&fixture!("cc-07-after-esc")), typed("/tasks"));
}

#[test]
fn a_finished_subagent_opens_through_tasks() {
    let mut o = claude("Probe alpha task", false);
    assert_eq!(o.step(&fixture!("cc-09-idle-after")), typed("/tasks"));
    // Typed, and the completion menu's first row is `❯ /tasks`: `Enter`.
    assert_eq!(o.step(&fixture!("cc-04-tasks-typed")), keys(&[Enter]));
    // The list: beta selected, alpha under it.
    assert_eq!(o.step(&fixture!("cc-10-tasks-done")), keys(&[Down]));
    assert_eq!(
        o.step(&fixture!("cc-11-tasks-second-selected")),
        keys(&[Enter])
    );
    assert_eq!(o.step(&fixture!("cc-15-done-transcript")), Step::Done);
    // Beta, selected at once.
    let mut o = claude("Probe beta task", false);
    o.step(&fixture!("cc-09-idle-after"));
    o.step(&fixture!("cc-04-tasks-typed"));
    assert_eq!(o.step(&fixture!("cc-10-tasks-done")), keys(&[Enter]));
    // From the second row up.
    let mut o = claude("Probe beta task", false);
    o.step(&fixture!("cc-09-idle-after"));
    o.step(&fixture!("cc-04-tasks-typed"));
    assert_eq!(
        o.step(&fixture!("cc-11-tasks-second-selected")),
        keys(&[Up])
    );
}

#[test]
fn the_completion_menu_must_offer_the_command_first() {
    // Not typed yet on screen: wait.
    let mut o = claude("Probe alpha task", false);
    o.step(&fixture!("cc-09-idle-after"));
    assert_eq!(o.step(&fixture!("cc-07-after-esc")), Step::Wait);
    // Another command first in the menu: stop, with no `Enter`.
    let mut o = claude("Probe alpha task", false);
    o.step(&fixture!("cc-09-idle-after"));
    let mut rows = rows_of(&fixture!("cc-04-tasks-typed"));
    rows[37] = rows[37].replacen("  ❯ /tasks", "    /tasks", 1);
    rows[38] = rows[38].replacen("    /subtask", "  ❯ /subtask", 1);
    rows.swap(37, 38);
    assert_eq!(o.step(&from_rows(rows)), Step::Stop(Stop::Failed));
    // Antigravity: the menu under the prompt starts with `> /agents`.
    let mut o = agy("Probe alpha", ALPHA_ID);
    o.step(&fixture!("ag-02-empty"));
    assert_eq!(o.step(&fixture!("ag-05-agents-typed")), keys(&[Enter]));
}

/// The text of each row (the attributes dropped).
fn rows_of(screen: &Screen) -> Vec<String> {
    (0..screen.rows.len()).map(|y| screen.text(y)).collect()
}

fn from_rows(rows: Vec<String>) -> Screen {
    Screen::parse(&rows.join("\n"))
}

#[test]
fn a_subagent_tasks_no_longer_lists_stops_and_closes_the_list() {
    let mut o = claude("Probe alpha task", false);
    o.step(&fixture!("cc-09-idle-after"));
    o.step(&fixture!("cc-04-tasks-typed"));
    // cc-05 lists only shells: the list is closed with `Esc` (its footer says so).
    assert_eq!(o.step(&fixture!("cc-05-tasks-list")), keys(&[Esc]));
    assert_eq!(
        o.step(&fixture!("cc-07-after-esc")),
        Step::Stop(Stop::NoLongerListed)
    );
    assert_eq!(
        Stop::NoLongerListed.notice(Agent::Claude),
        "Claude Code no longer lists this subagent"
    );
    // The **Earlier in this session** row is never opened: selected, it is passed upwards.
    let mut o = claude("Probe alpha task", false);
    o.step(&fixture!("cc-09-idle-after"));
    o.step(&fixture!("cc-04-tasks-typed"));
    let earlier = from_rows(
        rows_of(&fixture!("cc-11-tasks-second-selected"))
            .into_iter()
            .map(|t| {
                t.replacen("  ❯ ✔", "    ✔", 1)
                    .replacen("      Earlier", "  ❯   Earlier", 1)
            })
            .collect(),
    );
    assert_eq!(o.step(&earlier), keys(&[Up]));
}

#[test]
fn antigravity_opens_from_the_agent_manager_and_checks_the_id() {
    let mut o = agy("Probe alpha", ALPHA_ID);
    assert_eq!(o.step(&fixture!("ag-04-working")), typed("/agents"));
    assert_eq!(o.typed(), Some("/agents"));
    assert_eq!(o.step(&fixture!("ag-05-agents-typed")), keys(&[Enter]));
    // `default` selected, alpha above it: `↑`; on it: `Enter`; its detail view: done.
    assert_eq!(o.step(&fixture!("ag-06-agents-panel")), keys(&[Up]));
    assert_eq!(
        o.step(&fixture!("ag-07-agents-alpha-selected")),
        keys(&[Enter])
    );
    assert_eq!(o.step(&fixture!("ag-08-detail")), Step::Done);
    // Done rows too (ag-10).
    let mut o = agy("Probe beta", "beta-id");
    o.step(&fixture!("ag-09-idle-after"));
    o.step(&fixture!("ag-05-agents-typed"));
    assert_eq!(o.step(&fixture!("ag-10-agents-done")), keys(&[Up]));
    // Another id in the detail view: closed with `Esc` per level, then the notice.
    let mut o = agy("Probe alpha", "another-id");
    o.step(&fixture!("ag-02-empty"));
    o.step(&fixture!("ag-05-agents-typed"));
    o.step(&fixture!("ag-06-agents-panel"));
    o.step(&fixture!("ag-07-agents-alpha-selected"));
    assert_eq!(o.step(&fixture!("ag-08-detail")), keys(&[Esc]));
    assert_eq!(o.step(&fixture!("ag-08b-after-one-esc")), keys(&[Esc]));
    assert_eq!(
        o.step(&fixture!("ag-08c-after-two-esc")),
        Step::Stop(Stop::Failed)
    );
    // No conversation bound yet: a stop at once, before any key.
    let unbound = Target {
        conversation: None,
        ..target("Probe alpha", true)
    };
    assert_eq!(
        Opener::new(Agent::Antigravity, unbound).unwrap_err(),
        Stop::Failed
    );
    assert_eq!(
        Stop::Failed.notice(Agent::Antigravity),
        "couldn't open the subagent in Antigravity"
    );
}

#[test]
fn a_collapsed_group_or_an_unknown_screen_sends_nothing_more() {
    // In the manager the driver opened, a collapsed group: the manager is closed, nothing
    // else.
    let mut o = agy("Probe alpha", ALPHA_ID);
    o.step(&fixture!("ag-02-empty"));
    o.step(&fixture!("ag-05-agents-typed"));
    assert_eq!(o.step(&fixture!("ag-hand-collapsed-group")), keys(&[Esc]));
    assert_eq!(
        o.step(&fixture!("ag-08c-after-two-esc")),
        Step::Stop(Stop::Failed)
    );
    // A screen it does not know while it waits, then a timeout: no key at all.
    let mut o = claude("Probe alpha task", false);
    o.step(&fixture!("cc-09-idle-after"));
    let unknown = Screen::parse("something else entirely");
    assert_eq!(o.step(&unknown), Step::Wait);
    o.give_up();
    assert_eq!(o.step(&unknown), Step::Stop(Stop::Failed));
}

#[test]
fn a_title_cut_by_the_agent_matches() {
    assert!(shows("Probe alpha task", "Probe alpha task"));
    assert!(shows("Probe alp…", "Probe alpha task"));
    assert!(shows("Probe alp...", "Probe alpha task"));
    assert!(!shows("Probe beta…", "Probe alpha task"));
    assert!(!shows("…", "Probe alpha task"));
    assert!(!shows("Probe alpha", "Probe alpha task"));
    // On screen: the panel row's description cut.
    let mut o = claude("Probe alpha task", true);
    let cut = edited!("cc-03-working", "Probe alpha task", "Probe alpha t…");
    assert_eq!(o.step(&cut), keys(&[Down]));
}

#[test]
fn rows_with_one_description_are_told_apart_by_order() {
    let screen = fixture!("cc-hand-two-rows-one-description");
    // The second of two: `↓` into the panel, then down to the second row.
    let second = Target {
        nth: 1,
        of: 2,
        ..target("Probe alpha task", true)
    };
    let mut o = Opener::new(Agent::Claude, second.clone()).unwrap();
    assert_eq!(o.step(&screen), keys(&[Down]));
    assert_eq!(pick(&[48, 49], &second), Some(Ok(49)));
    // Deck knows three of them and the agent shows two: it cannot tell.
    let three = Target {
        of: 3,
        ..second.clone()
    };
    let mut o = Opener::new(Agent::Claude, three).unwrap();
    assert_eq!(o.step(&screen), Step::Stop(Stop::Ambiguous));
    assert_eq!(
        Stop::Ambiguous.notice(Agent::Claude),
        "couldn't tell which subagent to open in Claude Code"
    );
    // Deck knows one: the agent shows two.
    let mut o = claude("Probe alpha task", true);
    assert_eq!(o.step(&screen), Step::Stop(Stop::Ambiguous));
}

#[test]
fn the_order_of_same_titled_subagents_follows_each_list() {
    let s = |title, running, started_ms, ended_ms| Sibling {
        title,
        running,
        started_ms,
        ended_ms,
    };
    let list = [
        s("a", false, 1, Some(9)),
        s("a", true, 2, None),
        s("b", false, 3, Some(4)),
        s("a", false, 5, Some(6)),
        s("a", true, 7, None),
    ];
    // Claude Code's panel: the running ones by start.
    assert_eq!(Target::order(Agent::Claude, &list, 4), (1, 2));
    assert_eq!(Target::order(Agent::Claude, &list, 1), (0, 2));
    // Its `/tasks` list: the finished ones by end.
    assert_eq!(Target::order(Agent::Claude, &list, 0), (1, 2));
    assert_eq!(Target::order(Agent::Claude, &list, 3), (0, 2));
    // Antigravity: all of them, newest first.
    assert_eq!(Target::order(Agent::Antigravity, &list, 4), (0, 4));
    assert_eq!(Target::order(Agent::Antigravity, &list, 0), (3, 4));
    assert_eq!(Target::order(Agent::Claude, &list, 9), (0, 0));
}

#[test]
fn no_title_stops_at_once() {
    assert_eq!(
        Opener::new(Agent::Claude, target("  ", true)).unwrap_err(),
        Stop::NoTitle
    );
    assert_eq!(
        Stop::NoTitle.notice(Agent::Claude),
        "couldn't open the subagent in Claude Code"
    );
    assert_eq!(Agent::of(AgentKind::OpenCode), None);
}

fn sub(id: &str, title: &str, conversation: Option<&str>) -> crate::agent_info::Subagent {
    crate::agent_info::Subagent {
        id: id.into(),
        depth: 0,
        title: Some(title.into()),
        agent: None,
        model: None,
        effort: None,
        tokens: None,
        status: crate::agent_info::SubagentStatus::Running,
        started_ms: 1,
        ended_ms: None,
        conversation: conversation.map(Into::into),
    }
}

#[test]
fn the_shown_subagent_is_read_from_the_agents_own_view() {
    let list = [
        sub("a", "Probe alpha task", None),
        sub("b", "Probe beta task", None),
    ];
    for screen in [
        fixture!("cc-12-transcript-prompt"),
        fixture!("cc-15-done-transcript"),
        fixture!("cc-17-running-transcript"),
    ] {
        assert_eq!(shown(Agent::Claude, &screen, &list).as_deref(), Some("a"));
    }
    for screen in [fixture!("cc-01-empty"), fixture!("cc-14-back-main")] {
        assert_eq!(shown(Agent::Claude, &screen, &list), None);
    }
    // A description two subagents share: none of them.
    let shared = [
        sub("a", "Probe alpha task", None),
        sub("c", "Probe alpha task", None),
    ];
    assert_eq!(
        shown(Agent::Claude, &fixture!("cc-12-transcript-prompt"), &shared),
        None
    );
    // Antigravity: the detail view's `ID:` bound to a subagent, or nothing.
    let bound = [sub("x", "Probe alpha", Some(ALPHA_ID))];
    let detail = fixture!("ag-08-detail");
    assert_eq!(
        shown(Agent::Antigravity, &detail, &bound).as_deref(),
        Some("x")
    );
    let unbound = [sub("x", "Probe alpha", None)];
    assert_eq!(shown(Agent::Antigravity, &detail, &unbound), None);
    assert_eq!(
        shown(
            Agent::Antigravity,
            &fixture!("ag-08b-after-one-esc"),
            &bound
        ),
        None
    );
}

fn back(agent: Agent) -> BackToMain {
    BackToMain::new(agent)
}

#[test]
fn claude_code_goes_back_to_main_through_the_panel_never_enter_on_a_footer_item() {
    // From cc-12's prompt: `↓` (a footer item), `↓` (`main`), `Enter`, done in cc-14.
    let mut b = back(Agent::Claude);
    assert_eq!(b.step(&fixture!("cc-12-transcript-prompt")), keys(&[Down]));
    assert_eq!(b.step(&fixture!("cc-12-transcript-prompt")), Step::Wait);
    assert_eq!(
        b.step(&fixture!("cc-18-footer-item-focused")),
        keys(&[Down])
    );
    assert_eq!(
        b.step(&fixture!("cc-19-panel-from-transcript")),
        keys(&[Enter])
    );
    assert_eq!(
        b.step(&fixture!("cc-12-transcript-prompt")),
        Step::Wait,
        "still the transcript"
    );
    assert_eq!(b.step(&fixture!("cc-14-back-main")), Step::Done);
    // From cc-15 (no footer item): `↓`, then `Enter` on `main`.
    let mut b = back(Agent::Claude);
    assert_eq!(b.step(&fixture!("cc-15-done-transcript")), keys(&[Down]));
    assert_eq!(
        b.step(&fixture!("cc-19-panel-from-transcript")),
        keys(&[Enter])
    );
    // From cc-17 (the subagent's row selected): `↑` to `main`, then `Enter`.
    let mut b = back(Agent::Claude);
    assert_eq!(b.step(&fixture!("cc-17-running-transcript")), keys(&[Up]));
    assert_eq!(
        b.step(&fixture!("cc-19-panel-from-transcript")),
        keys(&[Enter])
    );
    // The footer item focused is never `Enter`.
    let mut b = back(Agent::Claude);
    assert_eq!(
        b.step(&fixture!("cc-18-footer-item-focused")),
        keys(&[Down])
    );
    // Already the main conversation: done, no key.
    assert_eq!(
        back(Agent::Claude).step(&fixture!("cc-14-back-main")),
        Step::Done
    );
    assert_eq!(
        back(Agent::Claude).step(&fixture!("cc-01-empty")),
        Step::Done
    );
    // A draft in the transcript view's prompt: the notice, no key.
    let draft = edited!(
        "cc-12-transcript-prompt",
        "\x1b[0;7mM\x1b[0;2message @general-purpose…",
        "draft\x1b[0;7m "
    );
    assert_eq!(back(Agent::Claude).step(&draft), Step::Stop(Stop::Draft));
    // A timeout in the panel it focused: `↑` out of it, never `Esc`.
    let mut b = back(Agent::Claude);
    b.step(&fixture!("cc-12-transcript-prompt"));
    b.give_up();
    assert_eq!(
        b.step(&fixture!("cc-19-panel-from-transcript")),
        keys(&[Up])
    );
    assert_eq!(b.step(&fixture!("cc-18-footer-item-focused")), keys(&[Up]));
    assert_eq!(
        b.step(&fixture!("cc-12-transcript-prompt")),
        Step::Stop(Stop::BackFailed)
    );
    assert_eq!(
        Stop::BackFailed.notice(Agent::Claude),
        "couldn't go back to the main conversation in Claude Code"
    );
}

#[test]
fn antigravity_goes_back_with_one_esc_per_recognised_view() {
    let mut b = back(Agent::Antigravity);
    assert_eq!(b.step(&fixture!("ag-08-detail")), keys(&[Esc]));
    assert_eq!(b.step(&fixture!("ag-08-detail")), Step::Wait);
    assert_eq!(b.step(&fixture!("ag-08b-after-one-esc")), keys(&[Esc]));
    assert_eq!(b.step(&fixture!("ag-08c-after-two-esc")), Step::Done);
    // An unrecognised screen: no key.
    assert_eq!(
        back(Agent::Antigravity).step(&Screen::parse("something else")),
        Step::Stop(Stop::BackFailed)
    );
    assert_eq!(
        Stop::BackFailed.notice(Agent::Antigravity),
        "couldn't go back to the main conversation in Antigravity"
    );
    // After an `Esc`, a screen it does not know: it waits, then stops without a key more.
    let mut b = back(Agent::Antigravity);
    b.step(&fixture!("ag-08-detail"));
    let unknown = Screen::parse("something else");
    assert_eq!(b.step(&unknown), Step::Wait);
    b.give_up();
    assert_eq!(b.step(&unknown), Step::Stop(Stop::BackFailed));
}
