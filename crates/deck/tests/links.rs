//! Links end to end: an OSC 8 link printed in a panel, and a plain URL or the name of an
//! existing file, reach the client's outer terminal as OSC 8, read from the client's raw
//! output.

#![allow(
    clippy::unwrap_used,
    clippy::indexing_slicing,
    reason = "integration-test helpers fail the test on error"
)]

mod support;

use support::{Harness, TIMEOUT, wait_until};

const SIZE: (u16, u16) = (80, 24);
const CLOSE: &str = "\x1b]8;;\x1b\\";

/// `text` without its CSI sequences (cursor moves, colours).
fn without_csi(text: &str) -> String {
    let mut out = String::new();
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\x1b' && chars.peek() == Some(&'[') {
            chars.next();
            for c in chars.by_ref() {
                if ('@'..='~').contains(&c) {
                    break;
                }
            }
        } else {
            out.push(c);
        }
    }
    out
}

/// Every link to `uri` the client wrote: its id and the text up to the close, without CSI
/// sequences.
fn written(h: &Harness, uri: &str) -> Vec<(String, String)> {
    let raw = String::from_utf8_lossy(&h.raw_output()).into_owned();
    let mut found = Vec::new();
    let mut rest = raw.as_str();
    while let Some(at) = rest.find("\x1b]8;id=") {
        rest = &rest[at + 7..];
        let Some((id, after)) = rest.split_once(';') else {
            break;
        };
        let Some(after) = after
            .strip_prefix(uri)
            .and_then(|a| a.strip_prefix("\x1b\\"))
        else {
            continue;
        };
        let end = after.find("\x1b]8;").unwrap_or(after.len());
        found.push((id.to_owned(), without_csi(&after[..end])));
        rest = &after[end..];
    }
    found
}

#[test]
fn a_program_link_is_written_around_its_text() {
    let mut h = Harness::deck(SIZE);
    h.wait_for_text("$", TIMEOUT);
    h.send_keys(
        "printf '\\033]8;;https://example.com\\033\\\\a link\\033]8;;\\033\\\\ and \
         \\033]8;;file:///etc/hosts\\033\\\\a file\\033]8;;\\033\\\\\\n'\r",
    );
    h.wait_for_row_start("a link and a file", TIMEOUT);
    wait_until("the links written", TIMEOUT, || {
        !written(&h, "https://example.com").is_empty()
            && !written(&h, "file:///etc/hosts").is_empty()
    });
    // A cell that already held a space is not written again, so the text may lack it.
    let web = written(&h, "https://example.com");
    assert!(
        web.iter().any(|(_, text)| text.replace(' ', "") == "alink"),
        "{web:?}"
    );
    let file = written(&h, "file:///etc/hosts");
    assert!(
        file.iter()
            .any(|(_, text)| text.replace(' ', "") == "afile"),
        "{file:?}"
    );
    // Each open is followed by its close (or the next link's open).
    let raw = String::from_utf8_lossy(&h.raw_output()).into_owned();
    let at = raw.find("\x1b]8;id=").unwrap();
    assert!(raw[at..].contains(CLOSE), "no close after the link");
}

/// The underline the client's raw output `raw` has set at byte `at`: whether it is dotted,
/// and the last underline colour written since the last reset.
fn underline_at(raw: &str, at: usize) -> (bool, Option<&str>) {
    let before = &raw[..at];
    let last = |s: &str| before.rfind(s);
    let dotted = last("\x1b[4:4m");
    let ended = [
        "\x1b[24m",
        "\x1b[0m",
        "\x1b[4m",
        "\x1b[4:2m",
        "\x1b[4:3m",
        "\x1b[4:5m",
    ]
    .into_iter()
    .filter_map(last)
    .max();
    let is_dotted = dotted.is_some_and(|d| ended.is_none_or(|e| d > e));
    let colour = last("\x1b[58;").filter(|&c| {
        ["\x1b[59m", "\x1b[0m"]
            .into_iter()
            .filter_map(last)
            .all(|r| c > r)
    });
    let colour = colour.map(|c| {
        let rest = &before[c..];
        &rest[..=rest.find('m').unwrap()]
    });
    (is_dotted, colour)
}

#[test]
fn a_link_is_marked_with_a_dotted_underline_in_the_muted_colour() {
    // The default theme's muted is palette colour 8.
    const MUTED: &str = "\x1b[58;5;8m";
    let mut h = Harness::deck(SIZE);
    h.wait_for_text("$", TIMEOUT);
    h.send_keys("printf '\\033]8;;https://example.com\\033\\\\a link\\033]8;;\\033\\\\ and plain text\\n'\r");
    h.wait_for_row_start("a link and plain text", TIMEOUT);
    let open = "\x1b]8;id=";
    let program_link = |raw: &str| -> Option<usize> {
        raw.match_indices(open).map(|(at, _)| at).find(|&at| {
            let rest = &raw[at + open.len()..];
            let Some(after) = rest
                .split_once(';')
                .and_then(|(_, a)| a.strip_prefix("https://example.com\x1b\\"))
            else {
                return false;
            };
            let end = after.find("\x1b]8;").unwrap_or(after.len());
            without_csi(&after[..end]).replace(' ', "") == "alink"
        })
    };
    wait_until("the link written", TIMEOUT, || {
        program_link(&String::from_utf8_lossy(&h.raw_output())).is_some()
    });
    let raw = String::from_utf8_lossy(&h.raw_output()).into_owned();
    let at = program_link(&raw).unwrap();
    // The first letter of the link, past its open.
    let uri_end = "https://example.com\x1b\\";
    let text = at + raw[at..].find(uri_end).unwrap() + uri_end.len();
    let letter = text + raw[text..].find('a').unwrap();
    assert_eq!(underline_at(&raw, letter), (true, Some(MUTED)));
    // The output row is written after the command line: the last `plain` is its own.
    let plain = raw.rfind("plain").unwrap();
    assert!(plain > at);
    assert!(!underline_at(&raw, plain).0, "plain text is underlined");
}

/// Every link the client wrote whose URI starts with `prefix`: its id and URI.
fn written_uris(h: &Harness, prefix: &str) -> Vec<(String, String)> {
    let raw = String::from_utf8_lossy(&h.raw_output()).into_owned();
    raw.split("\x1b]8;id=")
        .skip(1)
        .filter_map(|rest| {
            let (id, after) = rest.split_once(';')?;
            let (uri, _) = after.split_once("\x1b\\")?;
            uri.starts_with(prefix)
                .then(|| (id.to_owned(), uri.to_owned()))
        })
        .collect()
}

#[test]
fn a_plain_url_wider_than_the_panel_has_one_id_on_both_rows() {
    let mut h = Harness::deck(SIZE);
    h.wait_for_text("$", TIMEOUT);
    let url = format!("https://example.com/{}", "p".repeat(100));
    h.send_keys(&format!("echo {url}\r"));
    h.wait_for_row_start("ppppp", TIMEOUT);
    let cells = |h: &Harness| -> usize {
        written(h, &url)
            .iter()
            .map(|(_, t)| t.matches('p').count())
            .sum()
    };
    // The command line echoes the URL too; its output is a second, separate link.
    wait_until("the wrapped URL written", TIMEOUT, || cells(&h) >= 100);
    let links = written(&h, &url);
    let ids: std::collections::BTreeSet<&str> = links.iter().map(|(id, _)| id.as_str()).collect();
    // One id per printed copy (the command line and the output), never one per row.
    assert!(!ids.is_empty() && ids.len() <= 2, "{links:?}");
    for id in ids {
        let of: usize = links
            .iter()
            .filter(|(other, _)| other == id)
            .map(|(_, t)| t.matches('p').count())
            .sum();
        assert!(of >= 100, "id {id} covers {of} cells: {links:?}");
    }
}

#[test]
fn a_printed_file_name_is_linked_to_its_file_and_a_missing_one_is_not() {
    let mut h = Harness::deck(SIZE);
    h.wait_for_text("$", TIMEOUT);
    // The terminal was launched in the harness's home directory, and no `cd` follows.
    let dir = h.home().path().to_path_buf();
    std::fs::write(dir.join("linked-here.txt"), "x").unwrap();
    h.send_keys("echo linked-here.txt not-here.txt\r");
    h.wait_for_row_start("linked-here.txt not-here.txt", TIMEOUT);
    wait_until("the file link written", TIMEOUT, || {
        written_uris(&h, "file://")
            .iter()
            .any(|(_, uri)| uri.ends_with("/linked-here.txt"))
    });
    let uris = written_uris(&h, "file://");
    let (_, uri) = uris
        .iter()
        .find(|(_, uri)| uri.ends_with("/linked-here.txt"))
        .unwrap();
    // The directory as the daemon knows it, maybe with its symbolic links resolved.
    let path = std::path::Path::new(uri.strip_prefix("file://").unwrap());
    assert_eq!(
        path.canonicalize().unwrap(),
        dir.join("linked-here.txt").canonicalize().unwrap()
    );
    assert!(
        !uris.iter().any(|(_, uri)| uri.ends_with("/not-here.txt")),
        "{uris:?}"
    );
}

#[test]
fn a_link_wider_than_the_panel_has_one_id_on_both_rows() {
    let mut h = Harness::deck(SIZE);
    h.wait_for_text("$", TIMEOUT);
    let text = "w".repeat(120);
    h.send_keys(&format!(
        "printf '\\033]8;;https://example.com/wrap\\033\\\\{text}\\033]8;;\\033\\\\\\n'\r"
    ));
    // The command line shows the URI as text, which deck links itself: only the writes of
    // the program's `w`s count.
    let program = |h: &Harness| -> Vec<(String, String)> {
        written(h, "https://example.com/wrap")
            .into_iter()
            .filter(|(_, t)| t.chars().all(|c| c == 'w' || c == ' ') && t.contains('w'))
            .collect()
    };
    // The two rows may be written in one draw (one open, the row change a cursor move inside
    // the link) or in two (an open each): together the writes hold every cell.
    let cells =
        |h: &Harness| -> usize { program(h).iter().map(|(_, t)| t.matches('w').count()).sum() };
    wait_until("the wrapped link written", TIMEOUT, || cells(&h) >= 120);
    // Every write of the link, on either row, carries the same id.
    let links = program(&h);
    let id = &links[0].0;
    assert!(id.len() <= 32 && !id.is_empty(), "{id}");
    assert!(links.iter().all(|(other, _)| other == id), "{links:?}");
}
