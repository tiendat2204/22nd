//! UX1: every rounded corner in the app comes from the radius scale (`kit::radius`): no
//! literal radius in `src`. A `rounded*(...)` / `corner_radii` argument names a `RADIUS_*`
//! token (or `around(...)` of one, or a constant defined from them); a pill is `rounded_full`
//! (a painted dot says `radius: pill` on the line above).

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

/// The argument text of each `rounded…(` / `corner_radii:` on `line`, if any.
fn radius_args(line: &str) -> Vec<String> {
    let mut out = Vec::new();
    for key in [
        ".rounded(",
        ".rounded_t(",
        ".rounded_b(",
        ".rounded_l(",
        ".rounded_r(",
        "corner_radii(",
    ] {
        let mut rest = line;
        while let Some(i) = rest.find(key) {
            let after = &rest[i + key.len()..];
            out.push(after.to_owned());
            rest = after;
        }
    }
    if let Some(i) = line.find("corner_radii:") {
        out.push(line[i..].to_owned());
    }
    out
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

#[test]
fn every_radius_comes_from_the_scale() {
    let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut files = Vec::new();
    sources(&src, &mut files);
    let mut stray = Vec::new();
    for (path, text) in &files {
        let local = scale_consts(text);
        let lines: Vec<&str> = text.lines().collect();
        for (n, line) in lines.iter().enumerate() {
            if line.trim_start().starts_with("//") {
                continue;
            }
            // A circle (a dot of its own radius) says so on the line above.
            if n > 0 && lines[n - 1].contains("radius: pill") {
                continue;
            }
            for arg in radius_args(line) {
                let ok = arg.contains("RADIUS_")
                    || arg.contains("around(")
                    || local.iter().any(|c| arg.contains(c.as_str()));
                if !ok {
                    stray.push(format!("{path}:{}: {}", n + 1, line.trim()));
                }
            }
        }
    }
    assert!(
        stray.is_empty(),
        "radii off the scale:\n{}",
        stray.join("\n")
    );
}
