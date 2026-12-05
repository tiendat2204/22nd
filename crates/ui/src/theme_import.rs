//! Parsers for Ghostty theme files and iTerm `.itermcolors` XML plists.
//!
//! Input comes from the internet, so nothing here panics: malformed entries are skipped,
//! the size is capped, and the plist reader is a small bounded tokenizer.

use std::fmt;

use egui::Color32;

/// Largest theme file accepted.
pub const MAX_BYTES: usize = 1_048_576;

/// Deepest plist nesting that is read; anything deeper is skipped.
const MAX_DEPTH: usize = 8;

/// Colours found in an imported file; every slot may be absent.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct ImportedColors {
    pub background: Option<Color32>,
    pub foreground: Option<Color32>,
    pub cursor: Option<Color32>,
    pub selection: Option<Color32>,
    pub palette: [Option<Color32>; 16],
}

/// Why a file was refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ImportError {
    TooLarge,
    BinaryPlist,
    NotATheme,
    /// The file could not be read (gone, no permission).
    Unreadable,
}

impl fmt::Display for ImportError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::TooLarge => "The file is larger than 1 MB.",
            Self::BinaryPlist => {
                "Binary .itermcolors files are not supported; export the theme as XML."
            }
            Self::NotATheme => "No background colour found: not a Ghostty or iTerm theme.",
            Self::Unreadable => "Couldn't read the file.",
        })
    }
}

impl std::error::Error for ImportError {}

/// Detects the format and parses it. A file without a background is not a theme.
pub fn parse(bytes: &[u8]) -> Result<ImportedColors, ImportError> {
    if bytes.len() > MAX_BYTES {
        return Err(ImportError::TooLarge);
    }
    if bytes.starts_with(b"bplist00") {
        return Err(ImportError::BinaryPlist);
    }
    let text = String::from_utf8_lossy(bytes);
    let text = text.strip_prefix('\u{feff}').unwrap_or(&text);
    let colors = if text.contains("<plist") {
        parse_itermcolors(text)
    } else {
        parse_ghostty(text)
    };
    if colors.background.is_none() {
        return Err(ImportError::NotATheme);
    }
    Ok(colors)
}

/// `#rrggbb` or `rrggbb`, any case.
fn parse_hex(s: &str) -> Option<Color32> {
    let s = s.strip_prefix('#').unwrap_or(s);
    if s.len() != 6 || !s.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let v = u32::from_str_radix(s, 16).ok()?;
    Some(Color32::from_rgb((v >> 16) as u8, (v >> 8) as u8, v as u8))
}

/// The X11 colour names Ghostty takes that themes use in practice (ruling R11): the eight
/// ANSI names, gray / grey and the light- variants X11 has. Rarer X11 names are not read.
const NAMED: [(&str, u32); 16] = [
    ("black", 0x000000),
    ("red", 0xff0000),
    ("green", 0x00ff00),
    ("yellow", 0xffff00),
    ("blue", 0x0000ff),
    ("magenta", 0xff00ff),
    ("cyan", 0x00ffff),
    ("white", 0xffffff),
    ("gray", 0xbebebe),
    ("grey", 0xbebebe),
    ("lightblue", 0xadd8e6),
    ("lightcyan", 0xe0ffff),
    ("lightgreen", 0x90ee90),
    ("lightyellow", 0xffffe0),
    ("lightgray", 0xd3d3d3),
    ("lightgrey", 0xd3d3d3),
];

/// A Ghostty colour value: hex, or a [`NAMED`] colour in any case and spacing (as X11's).
fn parse_color(s: &str) -> Option<Color32> {
    parse_hex(s).or_else(|| {
        let key: String = s
            .chars()
            .filter(|c| !c.is_whitespace())
            .flat_map(char::to_lowercase)
            .collect();
        NAMED
            .iter()
            .find(|(n, _)| *n == key)
            .map(|&(_, v)| Color32::from_rgb((v >> 16) as u8, (v >> 8) as u8, v as u8))
    })
}

/// Reads a Ghostty theme file. Bad entries are skipped; later lines win.
pub fn parse_ghostty(text: &str) -> ImportedColors {
    let mut c = ImportedColors::default();
    for line in text.lines() {
        let line = line.trim().trim_start_matches('\u{feff}');
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        let (key, value) = (key.trim(), value.trim());
        let mut value = value;
        let slot = match key {
            "background" => &mut c.background,
            "foreground" => &mut c.foreground,
            "cursor-color" => &mut c.cursor,
            "selection-background" => &mut c.selection,
            "palette" => {
                let Some((n, color)) = value.split_once('=') else {
                    continue;
                };
                let n = n.trim();
                if n.is_empty() || !n.bytes().all(|b| b.is_ascii_digit()) {
                    continue;
                }
                value = color.trim();
                match n.parse::<usize>() {
                    Ok(i) if i < 16 => &mut c.palette[i],
                    _ => continue,
                }
            }
            _ => continue,
        };
        if let Some(color) = parse_color(value) {
            *slot = Some(color);
        }
    }
    c
}

#[derive(Debug, PartialEq)]
enum Tok {
    Open(String),
    Close(String),
    Empty(String),
    Text(String),
}

/// Splits XML into tags and text, dropping comments, processing instructions and doctype.
fn tokenize(text: &str) -> Vec<Tok> {
    let mut out = Vec::new();
    let mut rest = text;
    while !rest.is_empty() {
        let Some(lt) = rest.find('<') else {
            push_text(&mut out, rest);
            break;
        };
        push_text(&mut out, &rest[..lt]);
        rest = &rest[lt..];
        if let Some(r) = rest.strip_prefix("<!--") {
            match r.find("-->") {
                Some(end) => rest = &r[end + 3..],
                None => break,
            }
            continue;
        }
        let Some(gt) = rest.find('>') else { break };
        let inner = &rest[1..gt];
        rest = &rest[gt + 1..];
        if inner.starts_with('?') || inner.starts_with('!') {
            continue;
        }
        if let Some(name) = inner.strip_prefix('/') {
            out.push(Tok::Close(tag_name(name)));
        } else if let Some(name) = inner.strip_suffix('/') {
            out.push(Tok::Empty(tag_name(name)));
        } else {
            out.push(Tok::Open(tag_name(inner)));
        }
    }
    out
}

fn push_text(out: &mut Vec<Tok>, s: &str) {
    let s = s.trim();
    if !s.is_empty() {
        out.push(Tok::Text(s.to_string()));
    }
}

fn tag_name(s: &str) -> String {
    s.split_whitespace().next().unwrap_or("").to_string()
}

#[derive(Debug)]
enum Value {
    Dict(Vec<(String, Value)>),
    Scalar(String, String),
    Other,
}

/// Skips to the close tag matching an already-consumed open tag.
fn skip_to_close(toks: &[Tok], i: &mut usize) {
    let mut depth = 1usize;
    while *i < toks.len() {
        match &toks[*i] {
            Tok::Open(_) => depth += 1,
            Tok::Close(_) => depth -= 1,
            _ => {}
        }
        *i += 1;
        if depth == 0 {
            return;
        }
    }
}

fn parse_value(toks: &[Tok], i: &mut usize, depth: usize) -> Value {
    match toks.get(*i) {
        Some(Tok::Open(name)) => {
            *i += 1;
            if name == "dict" && depth < MAX_DEPTH {
                return Value::Dict(parse_dict(toks, i, depth + 1));
            }
            if matches!(name.as_str(), "real" | "integer" | "string") {
                let text = match toks.get(*i) {
                    Some(Tok::Text(t)) => {
                        *i += 1;
                        t.clone()
                    }
                    _ => String::new(),
                };
                if matches!(toks.get(*i), Some(Tok::Close(_))) {
                    *i += 1;
                    return Value::Scalar(name.clone(), text);
                }
            }
            skip_to_close(toks, i);
            Value::Other
        }
        Some(_) => {
            *i += 1;
            Value::Other
        }
        None => Value::Other,
    }
}

/// Reads key/value pairs until the matching `</dict>` (the open tag is consumed).
fn parse_dict(toks: &[Tok], i: &mut usize, depth: usize) -> Vec<(String, Value)> {
    let mut entries = Vec::new();
    while let Some(tok) = toks.get(*i) {
        match tok {
            Tok::Close(_) => {
                *i += 1;
                break;
            }
            Tok::Open(name) if name == "key" => {
                *i += 1;
                let key = match toks.get(*i) {
                    Some(Tok::Text(t)) => {
                        *i += 1;
                        t.clone()
                    }
                    _ => String::new(),
                };
                if matches!(toks.get(*i), Some(Tok::Close(_))) {
                    *i += 1;
                }
                let value = parse_value(toks, i, depth);
                entries.push((key, value));
            }
            _ => *i += 1,
        }
    }
    entries
}

fn component(entries: &[(String, Value)], key: &str) -> Option<u8> {
    let (_, Value::Scalar(tag, text)) = entries.iter().find(|(k, _)| k == key)? else {
        return None;
    };
    if tag == "string" {
        return None;
    }
    let v: f64 = text.parse().ok()?;
    if !v.is_finite() {
        return None;
    }
    Some((v.clamp(0.0, 1.0) * 255.0).round() as u8)
}

fn color_of(entries: &[(String, Value)], name: &str) -> Option<Color32> {
    let dark = format!("{name} (Dark)");
    let find = |n: &str| {
        entries.iter().find_map(|(k, v)| match v {
            Value::Dict(d) if k == n => Some(d),
            _ => None,
        })
    };
    let inner = find(name).or_else(|| find(&dark))?;
    Some(Color32::from_rgb(
        component(inner, "Red Component")?,
        component(inner, "Green Component")?,
        component(inner, "Blue Component")?,
    ))
}

/// Reads an XML `.itermcolors` plist. Values are taken as sRGB.
pub fn parse_itermcolors(text: &str) -> ImportedColors {
    let toks = tokenize(text);
    let mut c = ImportedColors::default();
    let Some(start) = toks
        .iter()
        .position(|t| matches!(t, Tok::Open(n) if n == "dict"))
    else {
        return c;
    };
    let mut i = start + 1;
    let top = parse_dict(&toks, &mut i, 1);
    c.background = color_of(&top, "Background Color");
    c.foreground = color_of(&top, "Foreground Color");
    c.cursor = color_of(&top, "Cursor Color");
    c.selection = color_of(&top, "Selection Color");
    for (n, slot) in c.palette.iter_mut().enumerate() {
        *slot = color_of(&top, &format!("Ansi {n} Color"));
    }
    c
}

fn hex(c: Color32) -> String {
    format!("#{:02x}{:02x}{:02x}", c.r(), c.g(), c.b())
}

/// The stored form: a `# name = <name>` line, then Ghostty keys.
pub fn to_ghostty(name: &str, c: &ImportedColors) -> String {
    let name: String = name
        .chars()
        .map(|ch| if ch == '\n' || ch == '\r' { ' ' } else { ch })
        .collect();
    let mut s = format!("# name = {}\n", name.trim());
    for (key, v) in [
        ("background", c.background),
        ("foreground", c.foreground),
        ("cursor-color", c.cursor),
        ("selection-background", c.selection),
    ] {
        if let Some(v) = v {
            s.push_str(&format!("{key} = {}\n", hex(v)));
        }
    }
    for (n, v) in c.palette.iter().enumerate() {
        if let Some(v) = v {
            s.push_str(&format!("palette = {n}={}\n", hex(*v)));
        }
    }
    s
}

/// The name written by [`to_ghostty`], from the first line.
pub fn stored_name(text: &str) -> Option<String> {
    let first = text
        .strip_prefix('\u{feff}')
        .unwrap_or(text)
        .lines()
        .next()?;
    let name = first.trim().strip_prefix("# name =")?.trim();
    (!name.is_empty()).then(|| name.to_string())
}
