//! A small reader of JSONC, the JSON with comments and trailing commas that OpenCode's
//! `cli.json` is written in: `//` and `/* */` comments outside strings and a comma before an
//! object's or an array's end are removed, then `serde_json` parses the rest. Pure.

use serde_json::Value;

/// `text` without its comments. A line comment ends before its newline, which is kept; a
/// block comment becomes one space, so the words around it stay apart; one that never ends
/// is left as its `/*`, which no JSON parser takes. A string is copied as it is, escapes
/// included.
fn without_comments(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    let mut in_string = false;
    while let Some(c) = chars.next() {
        if in_string {
            out.push(c);
            match c {
                // The escaped character is not the string's end.
                '\\' => out.extend(chars.next()),
                '"' => in_string = false,
                _ => {}
            }
            continue;
        }
        match (c, chars.peek().copied()) {
            ('"', _) => {
                in_string = true;
                out.push(c);
            }
            ('/', Some('/')) => while chars.next_if(|next| *next != '\n').is_some() {},
            ('/', Some('*')) => {
                chars.next();
                let (mut star, mut closed) = (false, false);
                for next in chars.by_ref() {
                    if star && next == '/' {
                        closed = true;
                        break;
                    }
                    star = next == '*';
                }
                out.push_str(if closed { " " } else { "/*" });
            }
            _ => out.push(c),
        }
    }
    out
}

/// `text` (without comments) without the commas that only white space separates from a `}`
/// or a `]`, when a value stands before them: a comma right after a `{`, a `[` or another
/// comma is kept, and the parser refuses it. A comma inside a string is kept.
fn without_trailing_commas(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut in_string = false;
    let mut escaped = false;
    // The last character copied that is not white space.
    let mut last = None;
    for (at, c) in text.char_indices() {
        if in_string {
            out.push(c);
            if escaped {
                escaped = false;
            } else if c == '\\' {
                escaped = true;
            } else if c == '"' {
                in_string = false;
            }
            continue;
        }
        if c == ',' && !matches!(last, None | Some('{' | '[' | ',')) {
            let rest = text.get(at + 1..).unwrap_or_default();
            if matches!(rest.trim_start().chars().next(), Some('}' | ']')) {
                continue;
            }
        }
        in_string = c == '"';
        if !c.is_whitespace() {
            last = Some(c);
        }
        out.push(c);
    }
    out
}

/// `text` as plain JSON: its comments and trailing commas removed. Nothing is checked: what
/// is not JSONC comes out as something `serde_json` refuses.
pub fn strip(text: &str) -> String {
    without_trailing_commas(&without_comments(text))
}

/// Parses a JSONC text.
pub fn parse(text: &str) -> Result<Value, serde_json::Error> {
    serde_json::from_str(&strip(text))
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn line_and_block_comments_are_removed() {
        let text = r#"// The CLI's settings.
{
  /* How the session
     view looks. */
  "session": { // one object
    "sidebar": "hide" /* not "auto" */
  },
  "theme": "system" // the default
}
// The end."#;
        assert_eq!(
            parse(text).ok(),
            Some(json!({"session": {"sidebar": "hide"}, "theme": "system"}))
        );
        // A block comment keeps the words around it apart, and may end with stars.
        assert_eq!(
            parse("[1/**/,2/***/,/* * / */3]").ok(),
            Some(json!([1, 2, 3]))
        );
        assert_eq!(strip("tr/* */ue"), "tr ue");
        assert!(parse("tr/* */ue").is_err());
        // A line comment ends at its newline, which stays.
        assert_eq!(strip("1 // one\n2"), "1 \n2");
        assert_eq!(strip("1 // one\r\n2"), "1 \n2");
        // One slash is no comment.
        assert_eq!(strip("1 / 2"), "1 / 2");
    }

    #[test]
    fn what_looks_like_a_comment_inside_a_string_is_kept() {
        let text = r#"{
  "url": "https://opencode.ai/v2/cli.json", // the schema
  "block": "a /* b */ c",
  "quote": "say \"hi\" // not a comment",
  "slash": "ends with a backslash \\", "after": "// kept"
}"#;
        assert_eq!(
            parse(text).ok(),
            Some(json!({
                "url": "https://opencode.ai/v2/cli.json",
                "block": "a /* b */ c",
                "quote": "say \"hi\" // not a comment",
                "slash": "ends with a backslash \\",
                "after": "// kept",
            }))
        );
    }

    #[test]
    fn trailing_commas_are_removed_and_other_commas_kept() {
        let text = r#"{
  "list": [1, 2, 3, ],
  "nested": { "a": [ { "b": 1, }, ], },
  "text": "a, ] b ,}",
  "last": true, // with a comment after it
}"#;
        assert_eq!(
            parse(text).ok(),
            Some(json!({
                "list": [1, 2, 3],
                "nested": {"a": [{"b": 1}]},
                "text": "a, ] b ,}",
                "last": true,
            }))
        );
        // A comment between the comma and the end does not hide it.
        assert_eq!(parse("[1, /* none */ ]").ok(), Some(json!([1])));
        assert_eq!(parse("{\"a\": 1, // none\n}").ok(), Some(json!({"a": 1})));
        // A string that ends in an escaped quote does not end early.
        assert_eq!(
            parse(r#"["a\\", "b\",]", ]"#).ok(),
            Some(json!(["a\\", "b\",]"]))
        );
    }

    #[test]
    fn the_sidebar_setting_of_a_cli_json_is_read() {
        let sidebar = |text: &str| {
            parse(text)
                .ok()?
                .pointer("/session/sidebar")?
                .as_str()
                .map(str::to_string)
        };
        let text = r#"{
  "$schema": "https://opencode.ai/v2/cli.json",
  // Deck draws its own column.
  "session": {
    "sidebar": "hide", /* or "auto" */
  },
}"#;
        assert_eq!(sidebar(text).as_deref(), Some("hide"));
        assert_eq!(
            sidebar(r#"{"session": {"sidebar": "auto"}}"#).as_deref(),
            Some("auto")
        );
        assert_eq!(sidebar(r#"{"session": {}}"#), None);
        assert_eq!(sidebar("{}"), None);
    }

    #[test]
    fn what_is_not_jsonc_is_refused() {
        for text in [
            "",
            "   ",
            "// only a comment",
            "{",
            "{\"a\": 1,, }",
            "{\"a\" 1}",
            "{\"a\": 1} /* never ends",
            "{\"a\": \"never ends}",
            "{,}",
            "[,]",
            "{'a': 1}",
        ] {
            assert!(parse(text).is_err(), "{text}");
        }
        // Plain JSON is JSONC.
        assert_eq!(parse(" {\"a\": [1, 2]} ").ok(), Some(json!({"a": [1, 2]})));
    }
}
