//! UX1: every rounded corner in the app comes from the radius scale (`kit::radius`): no
//! literal radius in `src`. A radius argument (`rounded*(…)`, `corner_radii(…)`,
//! `corner_radii: …`, `corner_radii = …`, the second argument of `quad(…)`) names a `RADIUS_*`
//! token, `around(…)` of one, or a constant this file defines from them; a pill is
//! `rounded_full`, a square corner `rounded_none` or no call. gpui's preset radii
//! (`rounded_sm()`, `rounded_md()`, …) are off the scale. A painted dot of its own radius says
//! `radius: pill` on the line above.

use std::path::Path;

fn sources(dir: &Path, out: &mut Vec<(String, String)>) {
    for e in std::fs::read_dir(dir).expect("read src") {
        let p = e.expect("entry").path();
        if p.is_dir() {
            sources(&p, out);
        } else if p.extension().is_some_and(|x| x == "rs") {
            let text = std::fs::read_to_string(&p).expect("read file");
            out.push((p.display().to_string(), text));
        }
    }
}

/// `text` without `//` comments (whole-line and trailing); line breaks are kept, so offsets
/// still map to lines.
fn strip_comments(text: &str) -> String {
    text.lines()
        .map(|l| match l.find("//") {
            Some(i) => &l[..i],
            None => l,
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// The text from `open` (just after a `(`) to its matching `)`.
fn balanced(s: &str) -> &str {
    let mut depth = 0usize;
    for (i, c) in s.char_indices() {
        match c {
            '(' | '[' | '{' => depth += 1,
            ')' | ']' | '}' if depth == 0 => return &s[..i],
            ')' | ']' | '}' => depth -= 1,
            _ => {}
        }
    }
    s
}

/// The argument up to the next `,` / `;` / `)` at depth 0 (a field or assignment value).
fn value(s: &str) -> &str {
    let mut depth = 0usize;
    for (i, c) in s.char_indices() {
        match c {
            '(' | '[' | '{' => depth += 1,
            ')' | ']' | '}' if depth == 0 => return &s[..i],
            ')' | ']' | '}' => depth -= 1,
            ',' | ';' if depth == 0 => return &s[..i],
            _ => {}
        }
    }
    s
}

/// The `n`th top-level argument of an argument list.
fn nth_arg(args: &str, n: usize) -> &str {
    let mut rest = args;
    for _ in 0..n {
        let v = value(rest);
        rest = rest.get(v.len() + 1..).unwrap_or("");
    }
    value(rest)
}

/// Every radius argument in `text` with its byte offset; `preset` collects preset-radius calls.
fn radius_args(text: &str) -> (Vec<(usize, String)>, Vec<usize>) {
    let mut args = Vec::new();
    let mut presets = Vec::new();
    let calls = [
        ".rounded(",
        ".rounded_t(",
        ".rounded_b(",
        ".rounded_l(",
        ".rounded_r(",
        ".rounded_tl(",
        ".rounded_tr(",
        ".rounded_bl(",
        ".rounded_br(",
        "corner_radii(",
    ];
    for key in calls {
        for (i, _) in text.match_indices(key) {
            args.push((i, balanced(&text[i + key.len()..]).to_owned()));
        }
    }
    for key in ["corner_radii:", "corner_radii ="] {
        for (i, _) in text.match_indices(key) {
            args.push((i, value(&text[i + key.len()..]).to_owned()));
        }
    }
    for (i, _) in text.match_indices("quad(") {
        // `quad(bounds, corner_radii, …)`, not `paint_quad(` / `fill(` helpers' own names.
        let before = text[..i].chars().last();
        if before.is_some_and(|c| c.is_alphanumeric() || c == '_') {
            continue;
        }
        let list = balanced(&text[i + "quad(".len()..]);
        args.push((i, nth_arg(list, 1).to_owned()));
    }
    for preset in ["sm", "md", "lg", "xl", "xs", "2xl", "3xl"] {
        for (i, _) in text.match_indices(&format!(".rounded_{preset}()")) {
            presets.push(i);
        }
    }
    (args, presets)
}

/// A constant this file defines from the scale (`const X: f32 = RADIUS_SM;`, `around(..)`).
fn scale_consts(text: &str) -> Vec<String> {
    text.lines()
        .filter_map(|l| {
            let l = l.trim();
            let l = l.strip_prefix("pub ").unwrap_or(l);
            let rest = l.strip_prefix("const ")?;
            let (name, value) = rest.split_once(':')?;
            (value.contains("RADIUS_") || value.contains("around(")).then(|| name.trim().to_owned())
        })
        .collect()
}

/// `word` appears in `s` as a whole identifier.
fn has_word(s: &str, word: &str) -> bool {
    let ident = |c: char| c.is_alphanumeric() || c == '_';
    s.match_indices(word).any(|(i, _)| {
        let before = s[..i].chars().last();
        let after = s[i + word.len()..].chars().next();
        !before.is_some_and(ident) && !after.is_some_and(ident)
    })
}

fn on_scale(arg: &str, local: &[String]) -> bool {
    // A square corner (`px(0.)`) is not a radius.
    let square = matches!(
        arg.trim().replace(char::is_whitespace, "").as_str(),
        "px(0.)" | "px(0.0)" | "0." | "0.0"
    );
    square
        || [
            "RADIUS_XS",
            "RADIUS_SM",
            "RADIUS_MD",
            "RADIUS_PANE",
            "RADIUS_LG",
        ]
        .iter()
        .any(|t| has_word(arg, t))
        || arg.contains("around(")
        || local.iter().any(|c| has_word(arg, c))
}

#[test]
fn every_radius_comes_from_the_scale() {
    let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut files = Vec::new();
    sources(&src, &mut files);
    let mut stray = Vec::new();
    for (path, raw) in &files {
        let local = scale_consts(raw);
        let lines: Vec<&str> = raw.lines().collect();
        let text = strip_comments(raw);
        let line_of = |at: usize| text[..at].matches('\n').count();
        let (args, presets) = radius_args(&text);
        for (at, arg) in args {
            let n = line_of(at);
            if n > 0 && lines[n - 1].contains("radius: pill") {
                continue;
            }
            if !on_scale(&arg, &local) {
                stray.push(format!("{path}:{}: {}", n + 1, lines[n].trim()));
            }
        }
        for at in presets {
            let n = line_of(at);
            stray.push(format!("{path}:{}: preset {}", n + 1, lines[n].trim()));
        }
    }
    assert!(
        stray.is_empty(),
        "radii off the scale:\n{}",
        stray.join("\n")
    );
}

/// The scanner itself: what it accepts and what it rejects.
#[test]
fn the_scan_tells_scale_from_literals() {
    let local = scale_consts("const RADIUS: f32 = RADIUS_SM;\n");
    let check = |src: &str| -> Vec<bool> {
        let (args, presets) = radius_args(&strip_comments(src));
        args.iter()
            .map(|(_, a)| on_scale(a, &local))
            .chain(presets.iter().map(|_| false))
            .collect()
    };
    assert_eq!(check("d.rounded(px(RADIUS_SM)).p(px(4.))"), [true]);
    assert_eq!(check("d.rounded(px(6.)) // RADIUS_SM"), [false]);
    assert_eq!(check("d.rounded(px(RADIUS))"), [true]);
    assert_eq!(check("d.rounded(px(CAP_RADIUS))"), [false]);
    assert_eq!(check("d.rounded_tl(px(3.))"), [false]);
    assert_eq!(check("d.rounded_md()"), [false]);
    assert_eq!(check("q.corner_radii = Corners::all(px(2.));"), [false]);
    assert_eq!(check("quad(b, px(4.), bg, e, c, s)"), [false]);
    assert_eq!(check("quad(b, px(RADIUS_XS), bg, e, c, s)"), [true]);
    assert_eq!(
        check("quad(\n    b,\n    px(0.),\n    bg, e, c, s)"),
        [true]
    );
    assert_eq!(check("d.rounded_full().rounded_none()"), Vec::<bool>::new());
}
