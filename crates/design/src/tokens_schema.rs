//! Schema, parser and Rust emitter for `assets/design.tokens` (std only; `build.rs` includes
//! this file, so it must use nothing but `std`).
//!
//! Grammar: `key = value` with an optional trailing `# comment`; blank lines and lines starting
//! with `#` are ignored. A colour is `#rrggbb` or `#rrggbbaa` (unmultiplied); a number is a
//! decimal within the key's schema range.

use std::fmt;

/// What a token key holds.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Kind {
    Color,
    Number { min: f32, max: f32 },
}

const SIZE: Kind = Kind::Number {
    min: 0.0,
    max: 2000.0,
};
const TRACKING: Kind = Kind::Number {
    min: 0.0,
    max: 10.0,
};
/// An opacity, or a fraction of the font size.
const FRACTION: Kind = Kind::Number {
    min: -1.0,
    max: 1.0,
};
/// A hatch pitch of zero would never advance.
const PITCH: Kind = Kind::Number {
    min: 1.0,
    max: 2000.0,
};

/// Every token key, in the order of the plan's token table.
pub const SCHEMA: &[(&str, Kind)] = &[
    ("color.bg", Kind::Color),
    ("color.fg", Kind::Color),
    ("color.dim", Kind::Color),
    ("color.faint", Kind::Color),
    ("color.surface", Kind::Color),
    ("color.rule", Kind::Color),
    ("color.rule_soft", Kind::Color),
    ("color.selected", Kind::Color),
    ("color.hatch", Kind::Color),
    ("color.running", Kind::Color),
    ("color.waiting", Kind::Color),
    ("color.destructive", Kind::Color),
    ("color.danger", Kind::Color),
    ("color.g3", Kind::Color),
    ("color.g5", Kind::Color),
    ("color.hatch_base", Kind::Color),
    ("color.destructive_fg", Kind::Color),
    ("color.destructive_hover", Kind::Color),
    ("color.destructive_pressed", Kind::Color),
    ("color.destructive_pressed_fg", Kind::Color),
    ("color.danger_hover", Kind::Color),
    ("color.primary_hover", Kind::Color),
    ("color.primary_pressed", Kind::Color),
    ("color.secondary_hover", Kind::Color),
    ("color.secondary_pressed", Kind::Color),
    ("color.running_hover", Kind::Color),
    ("color.running_pressed", Kind::Color),
    ("color.waiting_hover", Kind::Color),
    ("color.waiting_pressed", Kind::Color),
    ("color.key_rule", Kind::Color),
    ("color.busy_stripe", Kind::Color),
    ("color.scrim", Kind::Color),
    ("color.drop_zone", Kind::Color),
    ("color.side_capsule", Kind::Color),
    ("color.side_capsule_edge", Kind::Color),
    ("color.side_capsule_light", Kind::Color),
    ("color.side_tile", Kind::Color),
    ("color.side_tile_light", Kind::Color),
    ("font.body_size", SIZE),
    ("font.body_line", SIZE),
    ("font.term_size", SIZE),
    ("font.term_line", SIZE),
    ("font.side_size", SIZE),
    ("font.side_line", SIZE),
    ("font.cap_size", SIZE),
    ("font.cap_tracking", TRACKING),
    ("font.state_size", SIZE),
    ("font.state_tracking", TRACKING),
    ("font.status_size", SIZE),
    ("font.title_size", SIZE),
    ("font.side_title_size", SIZE),
    ("font.side_title_tracking", TRACKING),
    ("hatch.pitch", PITCH),
    ("mark.arm", SIZE),
    ("mark.stroke", SIZE),
    ("plate.height", SIZE),
    ("plate.pad", SIZE),
    ("plate.gap", SIZE),
    ("plate.icon", SIZE),
    ("plate.label_size", SIZE),
    ("plate.tracking", TRACKING),
    ("plate.key_gap", SIZE),
    ("plate.key_pad", SIZE),
    ("plate.key_alpha", FRACTION),
    ("plate.icon_only", SIZE),
    ("plate.icon_only_glyph", SIZE),
    ("plate.sm_height", SIZE),
    ("plate.sm_pad", SIZE),
    ("plate.sm_gap", SIZE),
    ("plate.sm_icon", SIZE),
    ("plate.sm_label_size", SIZE),
    ("plate.sm_icon_only", SIZE),
    ("plate.mark_arm", SIZE),
    ("plate.mark_out", SIZE),
    ("plate.stripe_width", SIZE),
    ("plate.stripe_pitch", PITCH),
    ("badge.height", SIZE),
    ("badge.pad", SIZE),
    ("badge.gap", SIZE),
    ("badge.icon", SIZE),
    ("badge.label_size", SIZE),
    ("badge.tracking", TRACKING),
    ("badge.num_size", SIZE),
    ("badge.text_size", SIZE),
    ("badge.session_size", SIZE),
    ("badge.dot", SIZE),
    ("badge.spacing", SIZE),
    ("icon.baseline", FRACTION),
    ("layout.sidebar_width", SIZE),
    ("layout.title_height", SIZE),
    ("layout.status_height", SIZE),
    ("layout.tab_pad", SIZE),
    ("layout.pane_header_height", SIZE),
    ("layout.pane_pad_x", SIZE),
    ("layout.pane_pad_y", SIZE),
    ("layout.pane_gap", SIZE),
    ("layout.pane_radius", SIZE),
    ("layout.card_margin", SIZE),
    ("layout.card_gap", SIZE),
    ("layout.card_gutter", SIZE),
    ("layout.pane_pad", SIZE),
    ("layout.info_width", SIZE),
    ("layout.info_min_pane_width", SIZE),
    ("layout.side_pad", SIZE),
    ("layout.side_head_height", SIZE),
    ("layout.side_cols_height", SIZE),
    ("layout.side_repo_height", SIZE),
    ("layout.side_row_height", SIZE),
    ("layout.side_row_indent", SIZE),
    ("layout.side_delta_width", SIZE),
    ("layout.side_agent_width", SIZE),
    ("layout.side_square", SIZE),
    ("layout.side_select_bar", SIZE),
    ("layout.side_foot_row_height", SIZE),
    ("layout.status_pad", SIZE),
    ("cursor.blink_ms", SIZE),
    ("radius.xs", SIZE),
    ("radius.sm", SIZE),
    ("radius.md", SIZE),
    ("radius.pane", SIZE),
    ("radius.lg", SIZE),
];

/// A parsed token value. Colours are unmultiplied RGBA.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Value {
    Color([u8; 4]),
    Number(f32),
}

/// Why a tokens file was rejected.
#[derive(Debug, Clone, PartialEq)]
pub enum TokenError {
    Syntax {
        line: usize,
    },
    UnknownKey {
        line: usize,
        key: String,
    },
    Duplicate {
        line: usize,
        key: String,
    },
    Missing(String),
    BadValue {
        line: usize,
        key: String,
        value: String,
    },
}

impl fmt::Display for TokenError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Syntax { line } => write!(f, "line {line}: expected `key = value`"),
            Self::UnknownKey { line, key } => write!(f, "line {line}: unknown key `{key}`"),
            Self::Duplicate { line, key } => write!(f, "line {line}: duplicate key `{key}`"),
            Self::Missing(key) => write!(f, "missing key `{key}`"),
            Self::BadValue { line, key, value } => {
                write!(f, "line {line}: bad value `{value}` for `{key}`")
            }
        }
    }
}

impl std::error::Error for TokenError {}

/// `#rrggbb` or `#rrggbbaa` (alpha defaults to opaque).
fn parse_color(value: &str) -> Option<[u8; 4]> {
    let hex = value.strip_prefix('#')?;
    if !matches!(hex.len(), 6 | 8) || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let byte = |i: usize| u8::from_str_radix(&hex[i..i + 2], 16).ok();
    let alpha = if hex.len() == 8 { byte(6)? } else { 0xff };
    Some([byte(0)?, byte(2)?, byte(4)?, alpha])
}

fn parse_value(kind: Kind, value: &str) -> Option<Value> {
    match kind {
        Kind::Color => parse_color(value).map(Value::Color),
        Kind::Number { min, max } => value
            .parse::<f32>()
            .ok()
            .filter(|n| n.is_finite() && (min..=max).contains(n))
            .map(Value::Number),
    }
}

/// Parse a tokens file; the result lists every schema key in schema order.
pub fn parse(src: &str) -> Result<Vec<(&'static str, Value)>, TokenError> {
    let mut found: Vec<Option<Value>> = vec![None; SCHEMA.len()];
    for (index, raw) in src.lines().enumerate() {
        let line = index + 1;
        let text = raw.trim();
        if text.is_empty() || text.starts_with('#') {
            continue;
        }
        let (key, rest) = text.split_once('=').ok_or(TokenError::Syntax { line })?;
        let key = key.trim();
        let mut words = rest.split_whitespace();
        let value = words.next().ok_or(TokenError::Syntax { line })?;
        if key.is_empty() || words.next().is_some_and(|w| !w.starts_with('#')) {
            return Err(TokenError::Syntax { line });
        }
        let slot =
            SCHEMA
                .iter()
                .position(|(k, _)| *k == key)
                .ok_or_else(|| TokenError::UnknownKey {
                    line,
                    key: key.to_owned(),
                })?;
        if found[slot].is_some() {
            return Err(TokenError::Duplicate {
                line,
                key: key.to_owned(),
            });
        }
        let parsed = parse_value(SCHEMA[slot].1, value).ok_or_else(|| TokenError::BadValue {
            line,
            key: key.to_owned(),
            value: value.to_owned(),
        })?;
        found[slot] = Some(parsed);
    }
    SCHEMA
        .iter()
        .zip(found)
        .map(|((key, _), value)| {
            value
                .map(|v| (*key, v))
                .ok_or(TokenError::Missing((*key).to_owned()))
        })
        .collect()
}

/// `"color.rule_soft"` -> `"COLOR_RULE_SOFT"`.
pub fn const_name(key: &str) -> String {
    key.replace('.', "_").to_ascii_uppercase()
}

/// Rust source with one `pub const` per token: colours as premultiplied [`crate::Rgba`],
/// numbers as `f32`.
pub fn emit_rust(tokens: &[(&'static str, Value)]) -> String {
    let mut out = String::from("// @generated by build.rs from assets/design.tokens\n");
    for (key, value) in tokens {
        let name = const_name(key);
        let line = match value {
            Value::Color([r, g, b, a]) => {
                let pre = |c: u8| (u32::from(c) * u32::from(*a) + 127) / 255;
                format!(
                    "pub const {name}: crate::Rgba = crate::Rgba::from_rgba_premultiplied({}, {}, {}, {a});",
                    pre(*r),
                    pre(*g),
                    pre(*b)
                )
            }
            Value::Number(n) => format!("pub const {name}: f32 = {n:?};"),
        };
        out.push_str(&format!("/// `{key}`\n{line}\n"));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const SHIPPED: &str = include_str!("../assets/design.tokens");

    fn get(tokens: &[(&'static str, Value)], key: &str) -> Value {
        tokens.iter().find(|(k, _)| *k == key).unwrap().1
    }

    /// The shipped file with the line for `key` replaced (or dropped when `with` is `None`).
    fn shipped_with(key: &str, with: Option<&str>) -> String {
        SHIPPED
            .lines()
            .filter_map(|line| {
                let is_key = line.split('=').next().map(str::trim) == Some(key);
                match (is_key, with) {
                    (false, _) => Some(line.to_owned()),
                    (true, Some(new)) => Some(new.to_owned()),
                    (true, None) => None,
                }
            })
            .collect::<Vec<_>>()
            .join("\n")
    }

    #[test]
    fn parses_shipped_file() {
        let tokens = parse(SHIPPED).unwrap();
        assert_eq!(tokens.len(), SCHEMA.len());
        assert!(tokens.iter().zip(SCHEMA).all(|((k, _), (s, _))| k == s));
        assert_eq!(
            get(&tokens, "color.selected"),
            Value::Color([0x14, 0x14, 0x16, 0xff])
        );
        assert_eq!(get(&tokens, "layout.sidebar_width"), Value::Number(300.0));
    }

    #[test]
    fn component_tokens_parse() {
        let tokens = parse(SHIPPED).unwrap();
        assert_eq!(
            get(&tokens, "color.danger"),
            Value::Color([0xf8, 0x71, 0x71, 0xff])
        );
        // Key-plate rule: bg at 22 % ink.
        assert_eq!(
            get(&tokens, "color.key_rule"),
            Value::Color([0x09, 0x09, 0x0b, 0x38])
        );
        assert_eq!(
            get(&tokens, "color.scrim"),
            Value::Color([0x09, 0x09, 0x0b, 0x96])
        );
        assert_eq!(
            get(&tokens, "color.drop_zone"),
            Value::Color([0xfa, 0xfa, 0xfa, 0x14])
        );
        assert_eq!(get(&tokens, "plate.height"), Value::Number(26.0));
        assert_eq!(get(&tokens, "badge.height"), Value::Number(18.0));
        assert_eq!(get(&tokens, "icon.baseline"), Value::Number(0.08));
    }

    #[test]
    fn fraction_out_of_range_rejected() {
        let src = shipped_with("plate.key_alpha", Some("plate.key_alpha = 1.5"));
        assert!(matches!(
            parse(&src),
            Err(TokenError::BadValue { key, .. }) if key == "plate.key_alpha"
        ));
    }

    #[test]
    fn comments_and_blank_lines_ignored() {
        let src = format!(
            "# header\n\n   \n{}\n# trailer",
            shipped_with("color.bg", Some("color.bg = #09090b   # trailing"))
        );
        let tokens = parse(&src).unwrap();
        assert_eq!(get(&tokens, "color.bg"), Value::Color([9, 9, 11, 255]));
    }

    #[test]
    fn unknown_key_reports_line() {
        let src = format!("# one\n\ncolor.nope = #000000\n{SHIPPED}");
        match parse(&src) {
            Err(TokenError::UnknownKey { line: 3, key }) => assert_eq!(key, "color.nope"),
            other => panic!("{other:?}"),
        }
        assert!(parse(&src).unwrap_err().to_string().contains("line 3"));
    }

    #[test]
    fn duplicate_key_rejected() {
        let src = format!("{SHIPPED}\ncolor.fg = #ffffff");
        assert!(matches!(
            parse(&src),
            Err(TokenError::Duplicate { key, .. }) if key == "color.fg"
        ));
    }

    #[test]
    fn missing_key_rejected() {
        let src = shipped_with("mark.arm", None);
        assert_eq!(parse(&src), Err(TokenError::Missing("mark.arm".into())));
    }

    #[test]
    fn bad_color_rejected() {
        for bad in ["#12345", "#gg0000"] {
            let src = shipped_with("color.bg", Some(&format!("color.bg = {bad}")));
            assert!(
                matches!(parse(&src), Err(TokenError::BadValue { ref key, ref value, .. }) if key == "color.bg" && value == bad),
                "{bad}"
            );
        }
    }

    #[test]
    fn number_out_of_range_rejected() {
        let src = shipped_with("layout.sidebar_width", Some("layout.sidebar_width = -1"));
        assert!(matches!(
            parse(&src),
            Err(TokenError::BadValue { key, .. }) if key == "layout.sidebar_width"
        ));
    }

    #[test]
    fn const_name_rules() {
        assert_eq!(const_name("color.rule_soft"), "COLOR_RULE_SOFT");
        assert_eq!(const_name("layout.sidebar_width"), "LAYOUT_SIDEBAR_WIDTH");
        assert_eq!(const_name("hatch.pitch"), "HATCH_PITCH");
    }

    #[test]
    fn emit_premultiplies_alpha() {
        let src = shipped_with("color.hatch", Some("color.hatch = #fafafa12"));
        let out = emit_rust(&parse(&src).unwrap());
        assert!(
            out.contains("from_rgba_premultiplied(18, 18, 18, 18)"),
            "{out}"
        );
        assert!(out.contains("pub const LAYOUT_SIDEBAR_WIDTH: f32 = 300.0;"));
    }
}
