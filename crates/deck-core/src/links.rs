//! Plain URLs and path candidates in a line of text, for the client to turn into links
//! (decisions 7 and 8 of the links spec). Pure: whether a path names a file is the client's
//! business.

/// What a [`Span`] holds.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Kind {
    /// A URL; the URI is the span's text.
    Url(String),
    /// A path candidate, and the length in characters of its `:line` or `:line:col` suffix,
    /// which ends the span and is not part of `path`.
    Path { path: String, suffix: usize },
}

/// A link candidate: the characters `start..end` of the text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Span {
    pub start: usize,
    pub end: usize,
    pub kind: Kind,
}

/// The longest path candidate, in bytes.
pub const MAX_PATH: usize = 1024;
/// The longest URL linked, in bytes: what a program's link may be.
pub const MAX_URL: usize = 2048;

const SCHEMES: [&str; 5] = ["http://", "https://", "ftp://", "file://", "mailto:"];

/// The URLs and path candidates of `text`, in order and never overlapping. A character the
/// caller wants skipped (one a program already linked) is passed as a space.
pub fn detect(text: &[char]) -> Vec<Span> {
    let mut spans = Vec::new();
    let mut taken = vec![false; text.len()];
    let mut i = 0;
    while i < text.len() {
        match url_at(text, i) {
            Found::Url(end) => {
                let uri: String = text.get(i..end).unwrap_or_default().iter().collect();
                spans.push(Span {
                    start: i,
                    end,
                    kind: Kind::Url(uri),
                });
                taken.iter_mut().take(end).skip(i).for_each(|t| *t = true);
                i = end;
            }
            // Nothing in a URL too long to link is a path either.
            Found::TooLong(end) => {
                taken.iter_mut().take(end).skip(i).for_each(|t| *t = true);
                i = end;
            }
            Found::Nothing => i += 1,
        }
    }
    // The paths, in the words between the URLs.
    let mut paths = Vec::new();
    let mut word = None;
    for i in 0..=text.len() {
        let cut = taken.get(i).is_none_or(|t| *t) || text.get(i).is_none_or(|c| breaks_word(*c));
        match (cut, word) {
            (true, Some(start)) => {
                paths.extend(path_in(text, start, i));
                word = None;
            }
            (false, None) => word = Some(i),
            _ => {}
        }
    }
    spans.extend(paths);
    spans.sort_by_key(|s| s.start);
    spans
}

/// What starts at a character.
enum Found {
    Nothing,
    /// A URL that ends here.
    Url(usize),
    /// URL characters past [`MAX_URL`], up to here: no link.
    TooLong(usize),
}

/// What starts at `i`. Linear in what it returns: the scan stops at [`MAX_URL`] and the
/// trim keeps running bracket counts.
fn url_at(text: &[char], i: usize) -> Found {
    // A scheme glued to a word (`xhttp://`) is not one.
    if i.checked_sub(1)
        .and_then(|p| text.get(p))
        .is_some_and(char::is_ascii_alphanumeric)
    {
        return Found::Nothing;
    }
    let rest = text.get(i..).unwrap_or_default();
    let Some(scheme) = SCHEMES.iter().find(|s| {
        s.len() <= rest.len() && s.chars().zip(rest).all(|(a, b)| a.eq_ignore_ascii_case(b))
    }) else {
        return Found::Nothing;
    };
    let body = i + scheme.len();
    let limit = i + MAX_URL;
    let (mut parens, mut squares) = ((0usize, 0usize), (0usize, 0usize));
    let mut end = body;
    while let Some(&c) = text.get(end).filter(|c| url_char(**c)) {
        if end == limit {
            // Still going past the cap: the whole run is skipped.
            let mut skip = end;
            while text.get(skip).is_some_and(|c| url_char(*c)) {
                skip += 1;
            }
            return Found::TooLong(skip);
        }
        match c {
            '(' => parens.0 += 1,
            ')' => parens.1 += 1,
            '[' => squares.0 += 1,
            ']' => squares.1 += 1,
            _ => {}
        }
        end += 1;
    }
    // Trailing punctuation, and a closing bracket without its opening one, are the
    // sentence's, not the URL's.
    while end > body {
        let Some(&c) = text.get(end - 1) else { break };
        match c {
            ')' if parens.0 < parens.1 => parens.1 -= 1,
            ']' if squares.0 < squares.1 => squares.1 -= 1,
            c if ".,:;!?'".contains(c) => {}
            _ => break,
        }
        end -= 1;
    }
    if end > body {
        Found::Url(end)
    } else {
        Found::Nothing
    }
}

/// A character a URL may hold: printable ASCII but `<>"`` ` ``{}|\^`.
fn url_char(c: char) -> bool {
    c.is_ascii_graphic() && !"<>\"`{}|\\^".contains(c)
}

/// A character that ends a word that may be a path.
fn breaks_word(c: char) -> bool {
    c.is_whitespace() || c.is_control() || "\"'`()[]{}<>".contains(c)
}

/// The path candidate of the word `start..end`, if it is one.
fn path_in(text: &[char], start: usize, mut end: usize) -> Option<Span> {
    while end > start && text.get(end - 1).is_some_and(|c| ".,;!?:".contains(*c)) {
        end -= 1;
    }
    let word = text.get(start..end)?;
    let (at, stop) = line_suffix(word).unwrap_or((word.len(), word.len()));
    // A path of more characters than `MAX_PATH` has more bytes too.
    if at > MAX_PATH {
        return None;
    }
    let path: String = word.get(..at)?.iter().collect();
    if path.len() > MAX_PATH || !candidate(&path) {
        return None;
    }
    Some(Span {
        start,
        end: start + stop,
        kind: Kind::Path {
            path,
            suffix: stop - at,
        },
    })
}

/// The first `:line` or `:line:col` of `word` that ends it or is followed by `:` (as in
/// `foo.c:12:5: error` or `src/main.rs:42:fn main`): where it starts and ends. Only the
/// first `MAX_PATH` characters can hold its start.
fn line_suffix(word: &[char]) -> Option<(usize, usize)> {
    let digits = |from: usize| {
        let mut k = from;
        while word.get(k).is_some_and(char::is_ascii_digit) {
            k += 1;
        }
        k
    };
    let ends = |stop: usize| stop == word.len() || word.get(stop) == Some(&':');
    for p in 1..word.len().min(MAX_PATH + 1) {
        if word.get(p) != Some(&':') {
            continue;
        }
        let line = digits(p + 1);
        if line == p + 1 {
            continue;
        }
        let col = if word.get(line) == Some(&':') {
            digits(line + 1)
        } else {
            line
        };
        if col > line + 1 && ends(col) {
            return Some((p, col));
        }
        if ends(line) {
            return Some((p, line));
        }
    }
    None
}

/// `path` looks like a path: it has a `/`, or ends in `.<ext>` (1 to 10 letters or digits,
/// not all digits) after a name that is not all digits. A word of only `/`, `.` and `~`
/// is not one.
fn candidate(path: &str) -> bool {
    if path.chars().all(|c| "/.~".contains(c)) {
        return false;
    }
    if path.contains('/') {
        return true;
    }
    let Some((name, ext)) = path.rsplit_once('.') else {
        return false;
    };
    let digits = |s: &str| s.bytes().all(|b| b.is_ascii_digit());
    !name.is_empty()
        && !digits(name)
        && (1..=10).contains(&ext.len())
        && ext.bytes().all(|b| b.is_ascii_alphanumeric())
        && !digits(ext)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn spans(text: &str) -> Vec<(String, Kind)> {
        let chars: Vec<char> = text.chars().collect();
        detect(&chars)
            .into_iter()
            .map(|s| (chars[s.start..s.end].iter().collect(), s.kind))
            .collect()
    }

    fn url(text: &str) -> (String, Kind) {
        (text.into(), Kind::Url(text.into()))
    }

    fn path(text: &str, path: &str, suffix: usize) -> (String, Kind) {
        (
            text.into(),
            Kind::Path {
                path: path.into(),
                suffix,
            },
        )
    }

    #[test]
    fn every_scheme_is_a_url() {
        for u in [
            "http://a.b/c",
            "https://example.com/x?q=1&r=2#f",
            "ftp://host/file",
            "file:///etc/hosts",
            "mailto:me@example.com",
            "HTTPS://EXAMPLE.COM",
        ] {
            assert_eq!(spans(&format!("see {u} now")), vec![url(u)], "{u}");
        }
        // Not a scheme of the list, glued to a word, or with nothing after it.
        assert!(
            spans("ssh://host gopher://x")
                .iter()
                .all(|(_, k)| !matches!(k, Kind::Url(_)))
        );
        assert_eq!(
            spans("xhttps://a.b"),
            vec![path("xhttps://a.b", "xhttps://a.b", 0)]
        );
        assert!(
            spans("https:// done")
                .iter()
                .all(|(_, k)| !matches!(k, Kind::Url(_)))
        );
    }

    #[test]
    fn trailing_punctuation_stays_out() {
        for end in [".", ",", ":", ";", "!", "?", "'", "...", ").", "!?"] {
            assert_eq!(
                spans(&format!("at https://a.com/x{end} ok")),
                vec![url("https://a.com/x")],
                "{end}"
            );
        }
    }

    #[test]
    fn brackets_are_kept_when_balanced() {
        let wiki = "https://en.wikipedia.org/wiki/Rust_(language)";
        assert_eq!(spans(wiki), vec![url(wiki)]);
        assert_eq!(spans(&format!("({wiki})")), vec![url(wiki)]);
        assert_eq!(spans("(see https://a.com/x)"), vec![url("https://a.com/x")]);
        assert_eq!(spans("[https://a.com/x]"), vec![url("https://a.com/x")]);
        assert_eq!(spans("https://a.com/[1]"), vec![url("https://a.com/[1]")]);
        assert_eq!(spans("https://a.com/x]]"), vec![url("https://a.com/x")]);
    }

    #[test]
    fn quotes_backticks_angles_and_non_ascii_end_a_url() {
        for (text, u) in [
            ("\"https://a.com/x\"", "https://a.com/x"),
            ("`https://a.com/x`", "https://a.com/x"),
            ("<https://a.com/x>", "https://a.com/x"),
            ("https://a.com/x{y}", "https://a.com/x"),
            ("https://a.com/caf\u{e9}", "https://a.com/caf"),
            ("https://a.com/x\u{2014}more", "https://a.com/x"),
            ("https://a.com/x\tz", "https://a.com/x"),
        ] {
            assert_eq!(spans(text).first(), Some(&url(u)), "{text}");
        }
    }

    #[test]
    fn a_url_longer_than_2048_bytes_is_not_one() {
        let long = format!("https://a.com/{}", "x".repeat(MAX_URL));
        assert!(!spans(&long).iter().any(|(_, k)| matches!(k, Kind::Url(_))));
    }

    #[test]
    fn path_forms() {
        for (text, p, suffix) in [
            ("README.md", "README.md", 0),
            ("src/main.rs", "src/main.rs", 0),
            ("src/main.rs:42", "src/main.rs", 3),
            ("src/main.rs:42:7", "src/main.rs", 5),
            ("./x", "./x", 0),
            ("../x", "../x", 0),
            ("/abs/x", "/abs/x", 0),
            ("~/x", "~/x", 0),
            ("~/.zshrc", "~/.zshrc", 0),
            ("and/or", "and/or", 0),
            ("v1.2.tar", "v1.2.tar", 0),
            ("a.TOML:3", "a.TOML", 2),
        ] {
            assert_eq!(spans(text), vec![path(text, p, suffix)], "{text}");
        }
    }

    #[test]
    fn words_are_cut_at_quotes_brackets_and_trailing_punctuation() {
        assert_eq!(
            spans("see README.md and src/main.rs:42, or (lib.rs) `x.toml`!"),
            vec![
                path("README.md", "README.md", 0),
                path("src/main.rs:42", "src/main.rs", 3),
                path("lib.rs", "lib.rs", 0),
                path("x.toml", "x.toml", 0),
            ]
        );
        assert_eq!(spans("'a/b'."), vec![path("a/b", "a/b", 0)]);
    }

    #[test]
    fn words_that_are_not_paths() {
        for text in [
            "3.14",
            "v1.2",
            "1.2.3",
            "word",
            "123.rs",
            ".bashrc",
            "a.toolongextension",
            "a.b-c",
            "/",
            "..",
            "./",
            "~",
            "12:30:00",
        ] {
            assert_eq!(spans(text), vec![], "{text}");
        }
    }

    #[test]
    fn compiler_and_grep_output_links_the_path_and_its_line() {
        for (text, linked, p, suffix) in [
            ("foo.c:12:5:", "foo.c:12:5", "foo.c", 5),
            ("foo.c:12:5: error: oops", "foo.c:12:5", "foo.c", 5),
            ("src/main.rs:42:fn main", "src/main.rs:42", "src/main.rs", 3),
            ("src/main.rs:42: x", "src/main.rs:42", "src/main.rs", 3),
            ("a.rs:7:2x", "a.rs:7", "a.rs", 2),
            ("file.rs:", "file.rs", "file.rs", 0),
        ] {
            assert_eq!(
                spans(text).first(),
                Some(&path(linked, p, suffix)),
                "{text}"
            );
        }
    }

    #[test]
    fn crafted_urls_are_rejected_in_linear_time() {
        // A short URL followed by 30k closing brackets: past the cap, so nothing is linked,
        // not even what the trim would have left.
        let brackets = format!("https://a{}", ")".repeat(30_000));
        assert!(spans(&brackets).is_empty());
        let schemes = "http://".repeat(10_000);
        assert!(spans(&schemes).is_empty());
        // The same under the cap is one URL, trimmed.
        assert_eq!(
            spans(&format!("https://a{}", ")".repeat(100))),
            vec![url("https://a")]
        );
        let few = "http://".repeat(10);
        assert_eq!(spans(&few), vec![url(&few)]);
        // A URL of exactly 2048 bytes is linked; text after a long run still is.
        let exact = format!("https://{}", "x".repeat(MAX_URL - 8));
        assert_eq!(spans(&exact), vec![url(&exact)]);
        let after = format!("{schemes} https://b.com");
        assert_eq!(spans(&after), vec![url("https://b.com")]);
    }

    #[test]
    fn a_path_over_1024_bytes_is_ignored() {
        let at = format!("/{}", "a".repeat(MAX_PATH - 1));
        assert_eq!(spans(&at).len(), 1);
        let over = format!("/{}", "a".repeat(MAX_PATH));
        assert!(spans(&over).is_empty());
        assert!(spans(&format!("{over}:1")).is_empty());
    }

    #[test]
    fn spans_never_overlap_and_a_url_is_not_searched_for_paths() {
        let text = "https://a.com/src/main.rs x/y https://b.org/a.md:3 z.rs";
        let chars: Vec<char> = text.chars().collect();
        let found = detect(&chars);
        assert_eq!(found.len(), 4);
        for pair in found.windows(2) {
            assert!(pair[0].end <= pair[1].start, "{pair:?}");
        }
        assert!(matches!(&found[0].kind, Kind::Url(u) if u == "https://a.com/src/main.rs"));
        assert!(matches!(&found[2].kind, Kind::Url(u) if u == "https://b.org/a.md:3"));
    }

    #[test]
    fn spaces_in_place_of_linked_characters_split_words() {
        // A program linked `main.rs`: the caller passes spaces there.
        assert_eq!(spans("src/       :4"), vec![path("src/", "src/", 0)]);
    }
}
