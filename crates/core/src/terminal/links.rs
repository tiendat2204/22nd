//! G3: links in the viewport (Rex's clickable links, MVP). The view underlines the link under
//! the pointer while ⌘ is held and opens it on ⌘-click; a plain click still selects.
//!
//! Detection runs on the shared `Screen` snapshot, one logical line at a time (soft-wrapped
//! rows joined, so a URL across a wrap is one link whose span covers both rows):
//! - only `http://`, `https://`, `file://` and `mailto:` are found (case-insensitive scheme),
//!   at a word start (not right after a letter or digit);
//! - a URL runs over the characters RFC 3986 allows (ASCII letters, digits and
//!   `-._~:/?#[]@!$&'()*+,;=%`); a space, a quote, `<>`, any other character and any non-ASCII
//!   character (CJK, emoji, full-width punctuation) ends it;
//! - trailing `.,;:!?'"` and unbalanced `)` `]` are trimmed, so a sentence's full stop or a
//!   Markdown `[text](url)` closing paren is not part of it, while a Wikipedia-style
//!   `Rust_(programming_language)` keeps its balanced paren;
//! - concealed (SGR 8) cells read as spaces, so hidden text never becomes a link.
//!
//! Wide characters take their two cells; ghostty's spacer head (the cell a wide character did
//! not fit in at a row end) is stepped over, as the double-click word rules do.
//!
//! Which links open without asking: [`open_decision`] (web always; `file` and `mailto` follow
//! `Settings::links_open_apps`).

use twenty2nd_term::Screen;

use super::selection::Point;
use crate::prefs::settings::LinksOpenApps;

/// A link on screen: its first and last cells (viewport points, reading order, inclusive)
/// and its text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Link {
    pub start: Point,
    pub end: Point,
    pub url: String,
}

impl Link {
    /// Viewport cell `p` is one of the link's cells.
    pub fn contains(&self, p: Point) -> bool {
        let key = |p: Point| (p.1, p.0);
        key(self.start) <= key(p) && key(p) <= key(self.end)
    }
}

/// The schemes found, by how they open.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Scheme {
    /// `http`, `https`: the browser.
    Web,
    /// `file`, `mailto`: another app (Finder's default for the file, the mail client).
    App,
}

/// What a ⌘-click on a link does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LinkOpen {
    Open,
    /// The dialog band asks first.
    Ask,
    /// `links_open_apps` is Never: nothing opens (the view says why).
    Refuse,
}

/// The schemes found: their prefix (lower case) and kind.
const SCHEMES: [(&str, Scheme); 4] = [
    ("https://", Scheme::Web),
    ("http://", Scheme::Web),
    ("file://", Scheme::App),
    ("mailto:", Scheme::App),
];

/// Characters a URL runs over besides ASCII letters and digits (RFC 3986's unreserved,
/// reserved and `%`).
const URL_CHARS: &str = "-._~:/?#[]@!$&'()*+,;=%";

/// Trailing characters that end a sentence or quote rather than the URL.
const TRAILING: &str = ".,;:!?'\"";

fn url_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || URL_CHARS.contains(c)
}

/// The scheme `text` starts with (case-insensitive) and its prefix length.
fn scheme_prefix(text: &[char]) -> Option<(usize, Scheme)> {
    SCHEMES.iter().find_map(|&(prefix, kind)| {
        let n = prefix.len();
        (text.len() >= n
            && text[..n]
                .iter()
                .zip(prefix.chars())
                .all(|(c, p)| c.to_ascii_lowercase() == p))
        .then_some((n, kind))
    })
}

/// The kind of `url`'s scheme; `None` for one this module does not find.
pub fn scheme(url: &str) -> Option<Scheme> {
    let chars: Vec<char> = url.chars().collect();
    scheme_prefix(&chars).map(|(_, kind)| kind)
}

/// Whether a ⌘-click on `url` opens it, asks first or does nothing: web links always open;
/// `file` and `mailto` links follow `policy` (Rex's "Links that open apps"); anything else
/// never opens.
pub fn open_decision(url: &str, policy: LinksOpenApps) -> LinkOpen {
    match (scheme(url), policy) {
        (Some(Scheme::Web), _) | (Some(Scheme::App), LinksOpenApps::Always) => LinkOpen::Open,
        (Some(Scheme::App), LinksOpenApps::Ask) => LinkOpen::Ask,
        (Some(Scheme::App), LinksOpenApps::Never) | (None, _) => LinkOpen::Refuse,
    }
}

/// One character of a logical line and the linear cells (`row * cols + col`) it covers.
struct Glyph {
    ch: char,
    first: usize,
    last: usize,
}

fn wraps(screen: &Screen, row: usize) -> bool {
    screen.wrapped.get(row).copied().unwrap_or(false)
}

/// The characters of the logical line of rows `first..=last`: a wide character covers its
/// spacer, a spacer head is skipped, a concealed cell reads as a space.
fn glyphs(screen: &Screen, first: usize, last: usize) -> Vec<Glyph> {
    let cols = screen.size.cols as usize;
    let mut out: Vec<Glyph> = Vec::new();
    for i in first * cols..(last + 1) * cols {
        let cell = &screen.cells[i];
        if cell.wide_spacer {
            // A wide character's right half: part of the character before it.
            if !i.is_multiple_of(cols) && screen.cells[i - 1].wide {
                if let Some(g) = out.last_mut() {
                    g.last = i;
                }
            }
            continue;
        }
        let ch = if cell.hidden { ' ' } else { cell.ch };
        out.push(Glyph {
            ch,
            first: i,
            last: i,
        });
    }
    out
}

/// The links in one logical line's characters, as `(first glyph, last glyph)` ranges.
fn find_urls(text: &[char]) -> Vec<(usize, usize)> {
    let mut out = Vec::new();
    let mut i = 0;
    while i < text.len() {
        let at_word_start = i == 0 || !text[i - 1].is_ascii_alphanumeric();
        let Some((prefix, _)) = scheme_prefix(&text[i..]).filter(|_| at_word_start) else {
            i += 1;
            continue;
        };
        let mut end = i + prefix;
        while end < text.len() && url_char(text[end]) {
            end += 1;
        }
        // Trim what ends a sentence or a bracket the URL did not open. The brackets are
        // counted once and the counts follow the trim, so this stays linear.
        let count = |c: char| text[i..end].iter().filter(|&&x| x == c).count();
        let mut parens = (count('('), count(')'));
        let mut brackets = (count('['), count(']'));
        while end > i + prefix {
            let trim = match text[end - 1] {
                ')' if parens.1 > parens.0 => {
                    parens.1 -= 1;
                    true
                }
                ']' if brackets.1 > brackets.0 => {
                    brackets.1 -= 1;
                    true
                }
                c => TRAILING.contains(c),
            };
            if !trim {
                break;
            }
            end -= 1;
        }
        if end > i + prefix {
            out.push((i, end - 1));
            i = end;
        } else {
            i += prefix;
        }
    }
    out
}

/// The links in the logical line of rows `first..=last`.
fn line_links(screen: &Screen, first: usize, last: usize) -> Vec<Link> {
    let cols = screen.size.cols as usize;
    let point = |i: usize| ((i % cols) as u16, (i / cols) as u16);
    let glyphs = glyphs(screen, first, last);
    let text: Vec<char> = glyphs.iter().map(|g| g.ch).collect();
    find_urls(&text)
        .into_iter()
        .map(|(a, b)| Link {
            start: point(glyphs[a].first),
            end: point(glyphs[b].last),
            url: text[a..=b].iter().collect(),
        })
        .collect()
}

/// The screen's grid is whole (its cells fill `size`).
fn whole(screen: &Screen) -> bool {
    let cols = screen.size.cols as usize;
    cols > 0 && screen.cells.len() == cols * screen.size.rows as usize
}

/// Every link on `screen`, in reading order. A logical line that started above the
/// viewport is read from row 0.
pub fn links_in(screen: &Screen) -> Vec<Link> {
    if !whole(screen) {
        return Vec::new();
    }
    let rows = screen.size.rows as usize;
    let mut out = Vec::new();
    let mut first = 0;
    while first < rows {
        let mut last = first;
        while last + 1 < rows && wraps(screen, last) {
            last += 1;
        }
        out.extend(line_links(screen, first, last));
        first = last + 1;
    }
    out
}

/// The link covering viewport cell `p`, if any (only `p`'s logical line is read).
pub fn link_at(screen: &Screen, p: Point) -> Option<Link> {
    if !whole(screen) || p.0 >= screen.size.cols || p.1 >= screen.size.rows {
        return None;
    }
    let rows = screen.size.rows as usize;
    let mut first = p.1 as usize;
    while first > 0 && wraps(screen, first - 1) {
        first -= 1;
    }
    let mut last = p.1 as usize;
    while last + 1 < rows && wraps(screen, last) {
        last += 1;
    }
    line_links(screen, first, last)
        .into_iter()
        .find(|l| l.contains(p))
}

/// The warning a ⌘-click on a `file://` or `mailto:` link shows while `links_open_apps` is
/// Never (the link is not named: it could be anything).
pub const REFUSED_NOTICE: &str =
    "Did not open the link: Links that open apps is set to Never (Settings > Terminal).";

/// Bytes of `s` with each `%XX` escape decoded (a `%` not followed by two hex digits is kept).
fn percent_decode(s: &str) -> Vec<u8> {
    let b = s.as_bytes();
    let hex = |c: u8| (c as char).to_digit(16);
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' && i + 2 < b.len() {
            if let (Some(h), Some(l)) = (hex(b[i + 1]), hex(b[i + 2])) {
                out.push((h * 16 + l) as u8);
                i += 3;
                continue;
            }
        }
        out.push(b[i]);
        i += 1;
    }
    out
}

/// What a `file://` link opens: its host (empty or `localhost` for this Mac) and its path
/// percent-decoded, as NSWorkspace reads it. Control characters show as U+FFFD, so the band
/// is never given a line break. `None` for any other scheme.
pub fn file_target(url: &str) -> Option<(String, String)> {
    let rest = url
        .get(..7)
        .filter(|p| p.eq_ignore_ascii_case("file://"))
        .map(|_| &url[7..])?;
    let (host, path) = rest.split_at(rest.find('/').unwrap_or(rest.len()));
    // A query or fragment is not part of the file NSWorkspace opens (Codex R2#2).
    let path = &path[..path.find(['?', '#']).unwrap_or(path.len())];
    let decoded: String = String::from_utf8_lossy(&percent_decode(path))
        .chars()
        .map(|c| if c.is_control() { '\u{FFFD}' } else { c })
        .collect();
    Some((host.to_owned(), decoded))
}

/// File types that run code when opened (an app, a script Terminal runs).
const RUNS_CODE: [&str; 5] = [".app", ".command", ".terminal", ".tool", ".sh"];

/// The Ask band's line for `url` (a `file://` or `mailto:` link). A file link names the
/// decoded path it opens (`setup%2Ecommand` shows as `setup.command`), then the exact link
/// when that reads differently (escapes, a host), and warns when the target runs code.
pub fn ask_message(url: &str) -> String {
    let Some((host, path)) = file_target(url) else {
        return format!("Open {url} in your mail app?");
    };
    let shown = if path.is_empty() { "/" } else { path.as_str() };
    let mut out = format!("Open {shown} in its app?");
    let raw_path = &url[7 + host.len()..];
    let local = host.is_empty() || host.eq_ignore_ascii_case("localhost");
    if !local || raw_path != shown {
        out.push_str(" Link: ");
        out.push_str(url);
    }
    let lower = shown.trim_end_matches('/').to_ascii_lowercase();
    if RUNS_CODE.iter().any(|ext| lower.ends_with(ext)) {
        out.push_str(" It may run code.");
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::terminal::fixtures::plain;
    use twenty2nd_term::{Cell, Size};

    /// A screen of `cols` x `rows.len()` holding `rows`, padded with spaces. `中`, `文`, `字`
    /// and `😀` take two cells.
    fn screen(cols: u16, rows: &[&str]) -> Screen {
        let mut cells = Vec::new();
        for text in rows {
            let mut row: Vec<Cell> = Vec::new();
            for ch in text.chars() {
                if matches!(ch, '中' | '文' | '字' | '😀') {
                    row.push(Cell {
                        wide: true,
                        ..plain(ch)
                    });
                    row.push(Cell {
                        wide_spacer: true,
                        ..plain(' ')
                    });
                } else {
                    row.push(plain(ch));
                }
            }
            assert!(row.len() <= cols as usize, "{text:?} is wider than {cols}");
            row.resize(cols as usize, plain(' '));
            cells.extend(row);
        }
        Screen {
            size: Size {
                cols,
                rows: rows.len() as u16,
            },
            cells,
            wrapped: vec![false; rows.len()],
            cursor: (0, 0),
            cursor_visible: true,
            app_cursor: false,
            alt_screen: false,
            bracketed_paste: false,
            display_offset: 0,
        }
    }

    fn urls(s: &Screen) -> Vec<String> {
        links_in(s).into_iter().map(|l| l.url).collect()
    }

    /// The URL found in a one-row screen holding `text`.
    fn one(text: &str) -> Vec<String> {
        urls(&screen(text.chars().count().max(1) as u16 + 2, &[text]))
    }

    #[test]
    fn finds_each_scheme_with_its_cells() {
        let s = screen(40, &["see https://example.com/a?b=1 now"]);
        assert_eq!(
            links_in(&s),
            [Link {
                start: (4, 0),
                end: (28, 0),
                url: "https://example.com/a?b=1".to_owned(),
            }]
        );
        assert_eq!(one("http://localhost:3000/x"), ["http://localhost:3000/x"]);
        assert_eq!(one("file:///Users/me/a.txt"), ["file:///Users/me/a.txt"]);
        assert_eq!(one("mailto:me@example.com"), ["mailto:me@example.com"]);
        // The scheme is case-insensitive; the text is kept as printed.
        assert_eq!(one("HTTPS://Example.com/A"), ["HTTPS://Example.com/A"]);
    }

    #[test]
    fn finds_nothing_without_a_known_scheme() {
        assert!(one("").is_empty());
        assert!(one("no links here, just text.").is_empty());
        assert!(one("ftp://example.com ssh://host").is_empty());
        assert!(one("example.com www.example.com").is_empty());
        // A scheme with nothing after it.
        assert!(one("https:// and http:// and mailto: and file://").is_empty());
        // Not at a word start.
        assert!(one("xhttps://example.com").is_empty());
        assert!(links_in(&screen(10, &["", ""])).is_empty());
    }

    #[test]
    fn finds_several_on_a_line_and_on_several_lines() {
        let s = screen(
            60,
            &[
                "a https://one.io b http://two.io/x c",
                "",
                "(file:///tmp/x) <mailto:a@b.c>",
            ],
        );
        assert_eq!(
            urls(&s),
            [
                "https://one.io",
                "http://two.io/x",
                "file:///tmp/x",
                "mailto:a@b.c"
            ]
        );
        let links = links_in(&s);
        assert_eq!((links[1].start, links[1].end), ((19, 0), (33, 0)));
        assert_eq!((links[2].start, links[2].end), ((1, 2), (13, 2)));
    }

    #[test]
    fn trims_trailing_punctuation() {
        for (text, want) in [
            ("Go to https://x.io.", "https://x.io"),
            ("https://x.io/a, then", "https://x.io/a"),
            ("https://x.io/a; b", "https://x.io/a"),
            ("at https://x.io:", "https://x.io"),
            ("really https://x.io/a!", "https://x.io/a"),
            ("is it https://x.io/a?", "https://x.io/a"),
            ("'https://x.io/a'", "https://x.io/a"),
            ("\"https://x.io/a\"", "https://x.io/a"),
            ("https://x.io/a.,;:!?'\"", "https://x.io/a"),
            // Inside the URL they stay.
            ("https://x.io/a.b?c=1;d=2!e", "https://x.io/a.b?c=1;d=2!e"),
            ("https://x.io:8080/a", "https://x.io:8080/a"),
        ] {
            assert_eq!(one(text), [want], "{text}");
        }
    }

    #[test]
    fn keeps_balanced_parens_and_brackets_only() {
        for (text, want) in [
            (
                "https://en.wikipedia.org/wiki/Rust_(programming_language)",
                "https://en.wikipedia.org/wiki/Rust_(programming_language)",
            ),
            (
                "(see https://en.wikipedia.org/wiki/Rust_(programming_language))",
                "https://en.wikipedia.org/wiki/Rust_(programming_language)",
            ),
            (
                "(https://en.wikipedia.org/wiki/Rust_(programming_language)).",
                "https://en.wikipedia.org/wiki/Rust_(programming_language)",
            ),
            ("[docs](https://x.io/a)", "https://x.io/a"),
            ("(https://x.io/a)", "https://x.io/a"),
            ("[https://x.io/a]", "https://x.io/a"),
            ("https://x.io/a[0]", "https://x.io/a[0]"),
            ("(at https://x.io/a).", "https://x.io/a"),
        ] {
            assert_eq!(one(text), [want], "{text}");
        }
    }

    #[test]
    fn stops_at_spaces_quotes_angles_and_non_ascii() {
        for (text, want) in [
            ("<https://x.io/a>", "https://x.io/a"),
            ("href=\"https://x.io/a\">", "https://x.io/a"),
            ("`https://x.io/a`", "https://x.io/a"),
            ("https://x.io/a|b", "https://x.io/a"),
            ("https://x.io/a{b}", "https://x.io/a"),
            ("https://x.io/a\\b", "https://x.io/a"),
            ("https://x.io/aé", "https://x.io/a"),
        ] {
            assert_eq!(one(text), [want], "{text}");
        }
    }

    #[test]
    fn joins_soft_wrapped_rows() {
        let mut s = screen(10, &["$ https://", "example.co", "m/a b", "next"]);
        s.wrapped = vec![true, true, false, false];
        let want = Link {
            start: (2, 0),
            end: (2, 2),
            url: "https://example.com/a".to_owned(),
        };
        assert_eq!(links_in(&s), std::slice::from_ref(&want));
        // Any of its cells, on any row, finds it.
        for p in [(2, 0), (9, 0), (0, 1), (9, 1), (0, 2), (2, 2)] {
            assert_eq!(link_at(&s, p), Some(want.clone()), "{p:?}");
        }
        for p in [(1, 0), (3, 2), (4, 2), (0, 3)] {
            assert_eq!(link_at(&s, p), None, "{p:?}");
        }
        // A hard line end stops it, even mid-URL.
        let mut s = screen(10, &["https://ex", "ample.com"]);
        s.wrapped = vec![false, false];
        assert_eq!(urls(&s), ["https://ex"]);
        // A wrap right after the URL ends it at the space on the next row; trimming works
        // across the wrap too.
        let mut s = screen(10, &["x https://", "a.io/b. ok"]);
        s.wrapped = vec![true, false];
        assert_eq!(
            links_in(&s),
            [Link {
                start: (2, 0),
                end: (5, 1),
                url: "https://a.io/b".to_owned(),
            }]
        );
    }

    #[test]
    fn counts_wide_characters_as_two_cells() {
        // 中文 takes cells 0..4; the URL starts at cell 5.
        let s = screen(30, &["中文 https://x.io/a 字"]);
        assert_eq!(
            links_in(&s),
            [Link {
                start: (5, 0),
                end: (18, 0),
                url: "https://x.io/a".to_owned(),
            }]
        );
        // A wide character right after the URL ends it.
        let s = screen(30, &["😀https://x.io/a中文"]);
        assert_eq!(
            links_in(&s),
            [Link {
                start: (2, 0),
                end: (15, 0),
                url: "https://x.io/a".to_owned(),
            }]
        );
        assert_eq!(link_at(&s, (16, 0)), None);
        assert_eq!(link_at(&s, (1, 0)), None);
    }

    #[test]
    fn steps_over_a_spacer_head_at_a_wrap() {
        // ghostty marks the cell a wide character did not fit in (SPACER_HEAD) as a spacer:
        // the line goes on with the wide character on the next row.
        let mut s = screen(10, &["https://x", "中 b"]);
        s.cells[9].wide_spacer = true;
        s.wrapped = vec![true, false];
        assert_eq!(urls(&s), ["https://x"]);
        let mut s = screen(10, &["a https:/", "/x.io b"]);
        s.cells[9].wide_spacer = true;
        s.wrapped = vec![true, false];
        assert_eq!(
            links_in(&s),
            [Link {
                start: (2, 0),
                end: (4, 1),
                url: "https://x.io".to_owned(),
            }]
        );
    }

    #[test]
    fn hidden_cells_never_link() {
        let mut s = screen(30, &["https://x.io/secret"]);
        for c in &mut s.cells[13..19] {
            c.hidden = true;
        }
        assert_eq!(urls(&s), ["https://x.io/"]);
    }

    #[test]
    fn link_at_and_contains() {
        let s = screen(40, &["a https://x.io b", "https://y.io"]);
        let l = link_at(&s, (5, 0)).expect("on the link");
        assert_eq!(l.url, "https://x.io");
        assert!(l.contains((2, 0)) && l.contains((13, 0)));
        assert!(!l.contains((1, 0)) && !l.contains((14, 0)) && !l.contains((5, 1)));
        assert_eq!(
            link_at(&s, (0, 1)).map(|l| l.url),
            Some("https://y.io".into())
        );
        assert_eq!(link_at(&s, (14, 0)), None);
        // Outside the grid.
        assert_eq!(link_at(&s, (40, 0)), None);
        assert_eq!(link_at(&s, (0, 2)), None);
    }

    #[test]
    fn web_links_always_open_and_app_links_follow_the_setting() {
        use LinksOpenApps as P;
        for url in ["https://x.io", "http://x.io", "HTTPS://X.IO"] {
            assert_eq!(scheme(url), Some(Scheme::Web), "{url}");
            for p in [P::Ask, P::Always, P::Never] {
                assert_eq!(open_decision(url, p), LinkOpen::Open, "{url} {p:?}");
            }
        }
        for url in ["file:///tmp/a", "mailto:a@b.c", "FILE:///x", "MailTo:a@b.c"] {
            assert_eq!(scheme(url), Some(Scheme::App), "{url}");
            assert_eq!(open_decision(url, P::Ask), LinkOpen::Ask, "{url}");
            assert_eq!(open_decision(url, P::Always), LinkOpen::Open, "{url}");
            assert_eq!(open_decision(url, P::Never), LinkOpen::Refuse, "{url}");
        }
        // Anything else never opens (the detector does not find it anyway).
        for url in ["ftp://x", "javascript:alert(1)", "", "x"] {
            assert_eq!(scheme(url), None, "{url}");
            assert_eq!(open_decision(url, P::Always), LinkOpen::Refuse, "{url}");
        }
    }

    /// Review M3: the band names what NSWorkspace opens (the percent-decoded path), keeps the
    /// exact link when it reads differently, and warns about targets that run code.
    #[test]
    fn ask_message_shows_the_decoded_file_path() {
        assert_eq!(
            ask_message("file:///Users/me/repo/setup%2Ecommand"),
            "Open /Users/me/repo/setup.command in its app? \
             Link: file:///Users/me/repo/setup%2Ecommand It may run code."
        );
        assert_eq!(
            ask_message("file:///Users/me/My%20Notes/a%C3%A9.txt"),
            "Open /Users/me/My Notes/aé.txt in its app? \
             Link: file:///Users/me/My%20Notes/a%C3%A9.txt"
        );
        assert_eq!(
            ask_message("file:///Applications/Calculator.app/"),
            "Open /Applications/Calculator.app/ in its app? It may run code."
        );
        // A host other than this Mac: the link is shown too.
        assert_eq!(
            ask_message("file://server/share/a"),
            "Open /share/a in its app? Link: file://server/share/a"
        );
        // A decoded control character never reaches the band as a line break.
        assert_eq!(
            ask_message("file:///tmp/a%0Ab"),
            "Open /tmp/a\u{FFFD}b in its app? Link: file:///tmp/a%0Ab"
        );
        // A query or fragment is not part of the path NSWorkspace opens (Codex R2#2): the
        // band names the path and still warns, and shows the exact link.
        assert_eq!(
            ask_message("file:///tmp/setup.command#notes.txt"),
            "Open /tmp/setup.command in its app? \
             Link: file:///tmp/setup.command#notes.txt It may run code."
        );
        assert_eq!(
            file_target("file:///tmp/a%23b.sh?x=1.txt"),
            Some((String::new(), "/tmp/a#b.sh".into()))
        );
        // Bad escapes stay as written.
        assert_eq!(
            file_target("file:///a%zz%4"),
            Some((String::new(), "/a%zz%4".into()))
        );
        assert_eq!(file_target("file://"), Some((String::new(), String::new())));
        assert_eq!(file_target("mailto:a@b.c"), None);
        assert_eq!(file_target("https://x.io/a%20b"), None);
    }

    /// Review M6: a URL followed by a long run of closing parens is trimmed in linear time.
    #[test]
    fn trimming_a_long_run_of_parens_is_linear() {
        let chars: Vec<char> = format!("https://x.io/a{}", ")".repeat(50_000))
            .chars()
            .collect();
        let started = std::time::Instant::now();
        assert_eq!(find_urls(&chars), [(0, 13)]);
        assert!(
            started.elapsed() < std::time::Duration::from_secs(2),
            "took {:?}",
            started.elapsed()
        );
        // Balanced runs are still kept, the extra closers trimmed.
        let chars: Vec<char> = format!("https://x.io/{}{}", "(".repeat(50), ")".repeat(60))
            .chars()
            .collect();
        assert_eq!(find_urls(&chars), [(0, 12 + 100)]);
    }

    #[test]
    fn refused_notice_names_the_setting() {
        assert!(REFUSED_NOTICE.contains(crate::settings_nav::LINKS_OPEN_APPS));
        assert!(REFUSED_NOTICE.contains("Terminal"));
    }

    #[test]
    fn ask_message_names_the_url_and_the_app_kind() {
        assert_eq!(
            ask_message("file:///Users/me/a.txt"),
            "Open /Users/me/a.txt in its app?"
        );
        assert_eq!(
            ask_message("FILE://localhost/tmp/a"),
            "Open /tmp/a in its app?"
        );
        assert_eq!(
            ask_message("mailto:me@example.com"),
            "Open mailto:me@example.com in your mail app?"
        );
    }
}
