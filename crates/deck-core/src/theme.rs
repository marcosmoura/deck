//! The colours and border style of deck's own UI (`[theme]` in `config.toml`):
//! colour syntax, role references and the resolved [`Theme`].

use serde::{Deserialize, Serialize};
use toml::{Table, Value};

use crate::config::Warning;
use crate::protocol::Color;

/// The colour roles, in the order of [`Theme::colors`].
pub const ROLES: [&str; 20] = [
    "accent",
    "muted",
    "ok",
    "warning",
    "error",
    "border",
    "border_focused",
    "title",
    "sidebar_fg",
    "sidebar_bg",
    "status_fg",
    "status_bg",
    "selection_fg",
    "selection_bg",
    "overlay_bg",
    "hover",
    "search_match_fg",
    "search_match_bg",
    "search_current_fg",
    "search_current_bg",
];

const ANSI_NAMES: [&str; 16] = [
    "black",
    "red",
    "green",
    "yellow",
    "blue",
    "magenta",
    "cyan",
    "white",
    "bright-black",
    "bright-red",
    "bright-green",
    "bright-yellow",
    "bright-blue",
    "bright-magenta",
    "bright-cyan",
    "bright-white",
];

/// A colour as written in the config; it may name another role.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ThemeColor {
    Default,
    Indexed(u8),
    Rgb(u8, u8, u8),
    /// The name of another role, one of [`ROLES`].
    Role(&'static str),
}

const COLOR_HELP: &str =
    "expected \"default\", a colour name, an integer 0 to 255, \"#rrggbb\" or a role name";
const SHADE_HELP: &str = "expected \"default\", a colour name, an integer 0 to 255 or \"#rrggbb\"";

/// The keys of the filled look's shades, in the order [`Theme::parse`] reads them. They are
/// not roles: they take no role name, and no role may name them.
const SHADES: [&str; 3] = ["panel", "element", "selected"];

/// A shade as written in the config: a colour, never a role name.
fn shade(value: &Value) -> Result<Color, String> {
    match ThemeColor::from_value(value) {
        Ok(ThemeColor::Default) => Ok(Color::Default),
        Ok(ThemeColor::Indexed(n)) => Ok(Color::Indexed(n)),
        Ok(ThemeColor::Rgb(r, g, b)) => Ok(Color::Rgb(r, g, b)),
        Ok(ThemeColor::Role(name)) => Err(format!(
            "`{name}` is a role, and a shade takes no role name; {SHADE_HELP}"
        )),
        Err(message) => Err(match value {
            Value::String(text) if !text.starts_with('#') => {
                format!("unknown colour `{text}`; {SHADE_HELP}")
            }
            Value::String(_) | Value::Integer(_) => message,
            _ => SHADE_HELP.to_string(),
        }),
    }
}

impl ThemeColor {
    /// Parses `"default"`, an ANSI name, `"#rrggbb"` or a role name.
    pub fn parse(text: &str) -> Result<Self, String> {
        if text == "default" {
            return Ok(Self::Default);
        }
        if let Some((index, _)) = (0u8..).zip(ANSI_NAMES).find(|&(_, name)| name == text) {
            return Ok(Self::Indexed(index));
        }
        if let Some(hex) = text.strip_prefix('#') {
            if hex.len() == 6
                && hex.bytes().all(|b| b.is_ascii_hexdigit())
                && let Ok(value) = u32::from_str_radix(hex, 16)
            {
                let [_, r, g, b] = value.to_be_bytes();
                return Ok(Self::Rgb(r, g, b));
            }
            return Err(format!("`{text}` is not a colour of the form #rrggbb"));
        }
        if let Some(role) = ROLES.iter().find(|r| **r == text) {
            return Ok(Self::Role(role));
        }
        Err(format!("unknown colour or role `{text}`; {COLOR_HELP}"))
    }

    /// Parses a TOML string or integer.
    pub fn from_value(value: &Value) -> Result<Self, String> {
        match value {
            Value::String(s) => Self::parse(s),
            Value::Integer(n) => u8::try_from(*n)
                .map(Self::Indexed)
                .map_err(|_| format!("{n} is outside the palette, 0 to 255")),
            _ => Err(COLOR_HELP.to_string()),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum BorderStyle {
    Rounded,
    Plain,
    Thick,
    Double,
}

impl BorderStyle {
    fn parse(text: &str) -> Option<Self> {
        match text {
            "rounded" => Some(Self::Rounded),
            "plain" => Some(Self::Plain),
            "thick" => Some(Self::Thick),
            "double" => Some(Self::Double),
            _ => None,
        }
    }
}

/// How deck's surfaces are drawn (`[theme] look`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum Look {
    /// Shaded surfaces where the outer terminal can show them, lines where it cannot.
    #[default]
    Auto,
    /// Lines, whatever the outer terminal can show.
    Bordered,
}

impl Look {
    fn parse(text: &str) -> Option<Self> {
        match text {
            "auto" => Some(Self::Auto),
            "bordered" => Some(Self::Bordered),
            _ => None,
        }
    }
}

/// A `[theme]` value that cannot be used; `key` is its full name, e.g. `theme.accent`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ThemeError {
    pub key: String,
    pub message: String,
}

fn bad(key: impl Into<String>, message: impl Into<String>) -> ThemeError {
    ThemeError {
        key: key.into(),
        message: message.into(),
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Theme {
    pub accent: Color,
    pub muted: Color,
    pub ok: Color,
    pub warning: Color,
    pub error: Color,
    pub border: Color,
    pub border_focused: Color,
    pub title: Color,
    pub sidebar_fg: Color,
    pub sidebar_bg: Color,
    pub status_fg: Color,
    pub status_bg: Color,
    pub selection_fg: Color,
    pub selection_bg: Color,
    pub overlay_bg: Color,
    pub hover: Color,
    pub search_match_fg: Color,
    pub search_match_bg: Color,
    pub search_current_fg: Color,
    pub search_current_bg: Color,
    pub border_style: BorderStyle,
    /// Whether the config sets `muted` to something other than its default. Left out, or
    /// written as the default (`"bright-black"` or `8`, as in the default config deck printed
    /// before the filled look), `muted` holds bright black and the filled look draws muted
    /// text in a grey it computes instead.
    pub muted_set: bool,
    pub look: Look,
    /// The filled look's shades; `None` is mixed from the outer terminal's colours.
    pub panel: Option<Color>,
    pub element: Option<Color>,
    pub selected: Option<Color>,
}

/// The default of each role, in the order of [`ROLES`].
const DEFAULTS: [ThemeColor; 20] = [
    ThemeColor::Indexed(4),
    ThemeColor::Indexed(8),
    ThemeColor::Indexed(2),
    ThemeColor::Indexed(3),
    ThemeColor::Indexed(1),
    ThemeColor::Indexed(8),
    ThemeColor::Role("accent"),
    ThemeColor::Default,
    ThemeColor::Default,
    ThemeColor::Default,
    ThemeColor::Default,
    ThemeColor::Default,
    ThemeColor::Default,
    ThemeColor::Default,
    ThemeColor::Default,
    ThemeColor::Indexed(8),
    ThemeColor::Indexed(0),
    ThemeColor::Indexed(3),
    ThemeColor::Indexed(0),
    ThemeColor::Indexed(11),
];

/// Follows role references until a colour; a loop is an error naming the keys in it.
fn resolve(raw: &[ThemeColor; 20]) -> Result<[Color; 20], ThemeError> {
    let mut out = [Color::Default; 20];
    let roles = ROLES.iter().copied().zip(raw.iter().copied());
    for ((start, mut current), slot) in roles.clone().zip(&mut out) {
        let mut chain = vec![start];
        *slot = loop {
            match current {
                ThemeColor::Default => break Color::Default,
                ThemeColor::Indexed(n) => break Color::Indexed(n),
                ThemeColor::Rgb(r, g, b) => break Color::Rgb(r, g, b),
                ThemeColor::Role(name) => {
                    if chain.contains(&name) {
                        chain.push(name);
                        return Err(bad(
                            format!("theme.{name}"),
                            format!("colour roles refer to each other: {}", chain.join(" -> ")),
                        ));
                    }
                    let Some((_, next)) = roles.clone().find(|&(role, _)| role == name) else {
                        return Err(bad(
                            format!("theme.{start}"),
                            format!("unknown role `{name}`"),
                        ));
                    };
                    chain.push(name);
                    current = next;
                }
            }
        };
    }
    Ok(out)
}

impl Theme {
    fn from_parts(c: [Color; 20], border_style: BorderStyle) -> Self {
        let [
            accent,
            muted,
            ok,
            warning,
            error,
            border,
            border_focused,
            title,
            sidebar_fg,
            sidebar_bg,
            status_fg,
            status_bg,
            selection_fg,
            selection_bg,
            overlay_bg,
            hover,
            search_match_fg,
            search_match_bg,
            search_current_fg,
            search_current_bg,
        ] = c;
        Self {
            accent,
            muted,
            ok,
            warning,
            error,
            border,
            border_focused,
            title,
            sidebar_fg,
            sidebar_bg,
            status_fg,
            status_bg,
            selection_fg,
            selection_bg,
            overlay_bg,
            hover,
            search_match_fg,
            search_match_bg,
            search_current_fg,
            search_current_bg,
            border_style,
            muted_set: false,
            look: Look::Auto,
            panel: None,
            element: None,
            selected: None,
        }
    }

    /// Reads the `[theme]` table. Unknown keys are added to `warnings`.
    pub fn parse(table: &Table, warnings: &mut Vec<Warning>) -> Result<Self, ThemeError> {
        let mut raw = DEFAULTS;
        let mut border_style = BorderStyle::Rounded;
        let mut look = Look::Auto;
        let mut shades = [None; 3];
        for (key, value) in table {
            let path = format!("theme.{key}");
            if let Some((_, slot)) = ROLES
                .into_iter()
                .zip(&mut raw)
                .find(|(role, _)| role == key)
            {
                *slot = ThemeColor::from_value(value).map_err(|m| bad(&path, m))?;
                continue;
            }
            if let Some((_, slot)) = SHADES
                .into_iter()
                .zip(&mut shades)
                .find(|(name, _)| name == key)
            {
                *slot = Some(shade(value).map_err(|m| bad(&path, m))?);
                continue;
            }
            match key.as_str() {
                "look" => {
                    look = value
                        .as_str()
                        .and_then(Look::parse)
                        .ok_or_else(|| bad(&path, "expected \"auto\" or \"bordered\""))?;
                }
                "border_style" => {
                    border_style =
                        value.as_str().and_then(BorderStyle::parse).ok_or_else(|| {
                            bad(
                                &path,
                                "expected \"rounded\", \"plain\", \"thick\" or \"double\"",
                            )
                        })?;
                }
                "icons" | "icon_images" | "glyphs" | "icon_glyphs" | "icon_colors" => {
                    warnings.push(Warning {
                        key: path.clone(),
                        message: format!("{path} was removed: deck ships its own icons"),
                    });
                }
                _ => warnings.push(Warning::unknown_key(&path)),
            }
        }
        let [panel, element, selected] = shades;
        // As written, not as resolved: a role name counts as set, the default does not.
        let muted_set = ROLES
            .into_iter()
            .zip(raw.iter().zip(&DEFAULTS))
            .any(|(role, (written, default))| role == "muted" && written != default);
        Ok(Self {
            muted_set,
            look,
            panel,
            element,
            selected,
            ..Self::from_parts(resolve(&raw)?, border_style)
        })
    }
}

impl Default for Theme {
    #[expect(
        clippy::expect_used,
        reason = "the built-in roles are verified by the default theme tests"
    )]
    fn default() -> Self {
        let colors = resolve(&DEFAULTS).expect("the default roles do not loop");
        Self::from_parts(colors, BorderStyle::Rounded)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_follow_the_role_table() {
        let t = Theme::default();
        assert_eq!(t.accent, Color::Indexed(4));
        assert_eq!(t.border_focused, t.accent);
        assert_eq!(t.muted, Color::Indexed(8));
        assert_eq!(t.border, Color::Indexed(8));
        assert_eq!(
            (t.ok, t.warning, t.error),
            (Color::Indexed(2), Color::Indexed(3), Color::Indexed(1))
        );
        assert_eq!(t.status_bg, Color::Default);
        assert_eq!(t.border_style, BorderStyle::Rounded);
    }

    fn parse(text: &str) -> Result<Theme, ThemeError> {
        let table: Table = text.parse().unwrap();
        Theme::parse(&table, &mut Vec::new())
    }

    #[test]
    fn every_colour_form_parses() {
        let t = parse(
            r##"
            accent = "#CBA6F7"
            muted = 0
            ok = 255
            warning = "default"
            error = "bright-white"
            border = "black"
            border_focused = "muted"
            title = "bright-black"
            "##,
        )
        .unwrap();
        assert_eq!(t.accent, Color::Rgb(0xcb, 0xa6, 0xf7));
        assert_eq!(t.muted, Color::Indexed(0));
        assert_eq!(t.ok, Color::Indexed(255));
        assert_eq!(t.warning, Color::Default);
        assert_eq!(t.error, Color::Indexed(15));
        assert_eq!(t.border, Color::Indexed(0));
        assert_eq!(t.border_focused, Color::Indexed(0));
        assert_eq!(t.title, Color::Indexed(8));
        for (i, name) in ANSI_NAMES.iter().enumerate() {
            let t = parse(&format!("accent = \"{name}\"")).unwrap();
            assert_eq!(t.accent, Color::Indexed(u8::try_from(i).unwrap()), "{name}");
        }
    }

    #[test]
    fn search_roles_default_to_black_on_yellow_and_take_a_role() {
        let t = parse("").unwrap();
        assert_eq!(
            (t.search_match_fg, t.search_match_bg),
            (Color::Indexed(0), Color::Indexed(3))
        );
        assert_eq!(
            (t.search_current_fg, t.search_current_bg),
            (Color::Indexed(0), Color::Indexed(11))
        );
        let t = parse("accent = 5\nsearch_match_bg = \"accent\"").unwrap();
        assert_eq!(t.search_match_bg, Color::Indexed(5));
    }

    #[test]
    fn hover_defaults_to_bright_black_and_takes_a_role() {
        assert_eq!(parse("").unwrap().hover, Color::Indexed(8));
        assert_eq!(
            parse("hover = \"#102030\"").unwrap().hover,
            Color::Rgb(16, 32, 48)
        );
        let t = parse("accent = 5\nhover = \"accent\"").unwrap();
        assert_eq!(t.hover, Color::Indexed(5));
    }

    #[test]
    fn each_removed_icon_key_warns_once_and_changes_nothing() {
        for (text, key) in [
            ("icons = \"nerd\"", "theme.icons"),
            ("icon_images = \"off\"", "theme.icon_images"),
            ("icons = 1", "theme.icons"),
            (
                "[glyphs]\nexpanded = \"a\"\ncollapsed = \"b\"\nidle = \"日\"",
                "theme.glyphs",
            ),
            ("[icon_glyphs]\nclaude = \"C\"", "theme.icon_glyphs"),
            ("[icon_colors]\nclaude = \"none\"", "theme.icon_colors"),
        ] {
            let table: Table = text.parse().unwrap();
            let mut warnings = Vec::new();
            let t = Theme::parse(&table, &mut warnings).unwrap();
            assert_eq!(t, Theme::default(), "{text}");
            assert_eq!(warnings.len(), 1, "{text}: {warnings:?}");
            assert_eq!(warnings[0].key, key);
            assert_eq!(
                warnings[0].message,
                format!("{key} was removed: deck ships its own icons")
            );
        }
    }

    #[test]
    fn the_default_follows_the_accent() {
        let t = parse("accent = \"#102030\"").unwrap();
        assert_eq!(t.border_focused, Color::Rgb(0x10, 0x20, 0x30));
    }

    #[test]
    fn bad_colours_and_references_name_the_key() {
        for (text, key) in [
            ("accent = 256", "theme.accent"),
            ("accent = -1", "theme.accent"),
            ("muted = \"#ggg\"", "theme.muted"),
            ("muted = \"#12345\"", "theme.muted"),
            ("ok = \"purple\"", "theme.ok"),
            ("ok = \"nonrole\"", "theme.ok"),
            ("error = 1.5", "theme.error"),
            ("accent = \"muted\"\nmuted = \"accent\"", "theme.accent"),
            ("title = \"title\"", "theme.title"),
            ("border_style = \"dotted\"", "theme.border_style"),
            ("border_style = 1", "theme.border_style"),
        ] {
            let err = parse(text).unwrap_err();
            assert_eq!(err.key, key, "{text}: {}", err.message);
        }
        let err = parse("accent = \"muted\"\nmuted = \"accent\"").unwrap_err();
        assert!(
            err.message.contains("accent -> muted -> accent"),
            "{}",
            err.message
        );
    }

    #[test]
    fn the_look_parses_and_a_bad_one_names_its_key() {
        assert_eq!(Theme::default().look, Look::Auto);
        assert_eq!(parse("").unwrap().look, Look::Auto);
        assert_eq!(parse("look = \"auto\"").unwrap().look, Look::Auto);
        assert_eq!(parse("look = \"bordered\"").unwrap().look, Look::Bordered);
        for text in ["look = \"filled\"", "look = \"Auto\"", "look = 1"] {
            let err = parse(text).unwrap_err();
            assert_eq!(err.key, "theme.look", "{text}");
            assert_eq!(err.message, "expected \"auto\" or \"bordered\"");
        }
    }

    #[test]
    fn the_shades_are_unset_by_default_and_take_every_colour_form() {
        let t = Theme::default();
        assert_eq!((t.panel, t.element, t.selected), (None, None, None));
        let t = parse(
            r##"
            panel = "#252536"
            element = 236
            selected = "bright-black"
            "##,
        )
        .unwrap();
        assert_eq!(t.panel, Some(Color::Rgb(0x25, 0x25, 0x36)));
        assert_eq!(t.element, Some(Color::Indexed(236)));
        assert_eq!(t.selected, Some(Color::Indexed(8)));
        // One alone leaves the others mixed; `default` is the terminal's own background.
        let t = parse("element = \"default\"").unwrap();
        assert_eq!(
            (t.panel, t.element, t.selected),
            (None, Some(Color::Default), None)
        );
        // The roles are untouched by them.
        assert_eq!(Theme { element: None, ..t }, Theme::default());
    }

    #[test]
    fn a_shade_takes_no_role_name_and_no_role_names_a_shade() {
        for shade in SHADES {
            // A role name given to a shade.
            let err = parse(&format!("{shade} = \"accent\"")).unwrap_err();
            assert_eq!(err.key, format!("theme.{shade}"));
            assert!(
                err.message.contains("`accent` is a role"),
                "{}",
                err.message
            );
            // The other bad values name the key too.
            for value in ["\"purple\"", "\"#12345\"", "256", "1.5", "\"panel\""] {
                let err = parse(&format!("{shade} = {value}")).unwrap_err();
                assert_eq!(err.key, format!("theme.{shade}"), "{value}");
                assert!(!err.message.contains("or a role name"), "{}", err.message);
            }
            // A role naming a shade: the shade is not a role.
            let err = parse(&format!("accent = \"{shade}\"")).unwrap_err();
            assert_eq!(err.key, "theme.accent");
            assert!(err.message.contains("unknown colour or role"));
            assert!(!ROLES.contains(&shade));
        }
    }

    #[test]
    fn muted_records_whether_the_config_set_it() {
        assert!(!Theme::default().muted_set);
        let unset = parse("accent = 5").unwrap();
        assert!(!unset.muted_set);
        assert_eq!(unset.muted, Color::Indexed(8));
        let set = parse("muted = \"#808080\"").unwrap();
        assert!(set.muted_set);
        assert_eq!(set.muted, Color::Rgb(0x80, 0x80, 0x80));
        // Written as its default, in either form, it counts as unset: the default config
        // deck printed before the filled look has that line.
        for default in ["muted = \"bright-black\"", "muted = 8"] {
            let t = parse(default).unwrap();
            assert!(!t.muted_set, "{default}");
            assert_eq!(t, Theme::default(), "{default}");
        }
        // Anything else is set: another name or index, a colour (also bright black's own
        // xterm value, the way to force it) and a role name, whatever it resolves to.
        for set in [
            "muted = \"white\"",
            "muted = 7",
            "muted = 244",
            "muted = \"default\"",
            "muted = \"#7f7f7f\"",
            "muted = \"accent\"",
            "muted = \"border\"",
        ] {
            assert!(parse(set).unwrap().muted_set, "{set}");
        }
        assert_eq!(
            parse("muted = \"border\"").unwrap().muted,
            Color::Indexed(8)
        );
        // A role that names `muted` resolves as before, set or not.
        assert_eq!(parse("title = \"muted\"").unwrap().title, Color::Indexed(8));
        let t = parse("muted = 3\ntitle = \"muted\"").unwrap();
        assert_eq!(t.title, Color::Indexed(3));
    }

    #[test]
    fn a_theme_survives_the_wire_with_and_without_the_new_values() {
        let plain = Theme::default();
        let full = parse(
            r##"
            look = "bordered"
            muted = "#808080"
            panel = "#252536"
            element = 236
            selected = "default"
            "##,
        )
        .unwrap();
        assert_ne!(plain, full);
        for theme in [plain, full] {
            let bytes = postcard::to_stdvec(&theme).unwrap();
            assert_eq!(postcard::from_bytes::<Theme>(&bytes).unwrap(), theme);
            // Inside a config, as the daemon sends it.
            let config = crate::config::Config {
                theme: theme.clone(),
                ..crate::config::Config::default()
            };
            let msg = crate::protocol::ServerMsg::Config(Box::new(config));
            let framed = crate::protocol::encode(&msg).unwrap();
            let bytes = postcard::to_stdvec(&msg).unwrap();
            assert!(framed.ends_with(&bytes));
            assert_eq!(
                postcard::from_bytes::<crate::protocol::ServerMsg>(&bytes).unwrap(),
                msg
            );
        }
        // The new fields are on the wire: a theme without them is shorter.
        let short = postcard::to_stdvec(&Theme::default()).unwrap();
        assert!(postcard::from_bytes::<Theme>(&short[..short.len() - 5]).is_err());
    }

    #[test]
    fn border_styles_parse() {
        for (text, style) in [
            ("rounded", BorderStyle::Rounded),
            ("plain", BorderStyle::Plain),
            ("thick", BorderStyle::Thick),
            ("double", BorderStyle::Double),
        ] {
            let t = parse(&format!("border_style = \"{text}\"")).unwrap();
            assert_eq!(t.border_style, style);
        }
    }

    #[test]
    fn unknown_keys_warn_and_empty_is_the_default() {
        let table: Table = "colour = 1\nother = 2".parse().unwrap();
        let mut warnings = Vec::new();
        let t = Theme::parse(&table, &mut warnings).unwrap();
        assert_eq!(t, Theme::default());
        assert_eq!(warnings.len(), 2, "{warnings:?}");
        assert_eq!(parse("").unwrap(), Theme::default());
    }
}
