use twenty2nd_design::theme_import::*;
use twenty2nd_design::Rgba;

fn hex(v: u32) -> Rgba {
    Rgba::from_rgb((v >> 16) as u8, (v >> 8) as u8, v as u8)
}

#[test]
fn ghostty_reads_the_five_keys_and_palette() {
    let c = parse_ghostty(
        "# Dracula+\nbackground = 282a36\nforeground = #F8F8F2\ncursor-color = #f8f8f2\n\
         selection-background = 44475a\npalette = 0=#21222c\npalette=4=#bd93f9\n\
         palette = 15=#ffffff\nfont-size = 13\n",
    );
    assert_eq!(c.background, Some(hex(0x282a36)));
    assert_eq!(c.foreground, Some(hex(0xf8f8f2)));
    assert_eq!(c.cursor, Some(hex(0xf8f8f2)));
    assert_eq!(c.selection, Some(hex(0x44475a)));
    for (i, p) in c.palette.iter().enumerate() {
        let want = match i {
            0 => Some(hex(0x21222c)),
            4 => Some(hex(0xbd93f9)),
            15 => Some(hex(0xffffff)),
            _ => None,
        };
        assert_eq!(*p, want, "slot {i}");
    }
}

#[test]
fn ghostty_ignores_bad_and_out_of_range_entries() {
    let c = parse_ghostty(
        "palette = 16=#000000\npalette = 200=#123456\npalette = 3=zzz\npalette = 99999999999999999999=#000000\n\
         foreground = reddish\nbackground = #fff\npalette\n=\n",
    );
    assert_eq!(c, ImportedColors::default());
}

/// Ruling R11: Ghostty takes X11 colour names; the basic ones (the eight ANSI names, gray /
/// grey and the X11 light- variants) are read, in any case and spacing. Rarer X11 names are
/// still skipped.
#[test]
fn ghostty_reads_basic_colour_names() {
    let named = [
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
        ("light blue", 0xadd8e6),
        ("LightCyan", 0xe0ffff),
        ("lightgreen", 0x90ee90),
        ("light yellow", 0xffffe0),
        ("light gray", 0xd3d3d3),
        ("Light Grey", 0xd3d3d3),
    ];
    for (name, v) in named {
        let c = parse_ghostty(&format!("background = {name}\npalette = 1={name}\n"));
        assert_eq!(c.background, Some(hex(v)), "{name}");
        assert_eq!(c.palette[1], Some(hex(v)), "{name}");
    }
    let c = parse_ghostty("background = papayawhip\nforeground = RED\n");
    assert_eq!(c.background, None, "rare X11 names are skipped");
    assert_eq!(c.foreground, Some(hex(0xff0000)));
}

#[test]
fn ghostty_later_lines_win() {
    let c = parse_ghostty("background = #111111\nbackground = #222222\nbackground = nope\n");
    assert_eq!(c.background, Some(hex(0x222222)));
}

#[test]
fn crlf_and_bom_are_tolerated() {
    let c = parse("\u{feff}background = #000000\r\n".as_bytes()).unwrap();
    assert_eq!(c.background, Some(hex(0)));
}

fn plist(body: &str) -> String {
    format!(
        "<?xml version=\"1.0\"?>\n<!DOCTYPE plist PUBLIC \"x\" \"y\">\n<plist version=\"1.0\"><!-- hi -->\n<dict>{body}</dict></plist>"
    )
}

fn color(name: &str, r: &str, g: &str, b: &str) -> String {
    format!(
        "<key>{name}</key><dict><key>Alpha Component</key><real>1</real><key>Blue Component</key>{b}\
         <key>Color Space</key><string>sRGB</string><key>Green Component</key>{g}\
         <key>Red Component</key>{r}</dict>"
    )
}

#[test]
fn itermcolors_reads_components() {
    let t = plist(&format!(
        "{}{}{}",
        color(
            "Background Color",
            "<real>0.15686274509803921</real>",
            "<real>0.16470588235294117</real>",
            "<real>0.21176470588235294</real>"
        ),
        color(
            "Ansi 1 Color",
            "<integer>1</integer>",
            "<integer>0</integer>",
            "<real>0</real>"
        ),
        color(
            "Foreground Color",
            "<real>1.7</real>",
            "<real>-3</real>",
            "<real>0.5</real>"
        ),
    ));
    let c = parse_itermcolors(&t);
    assert_eq!(c.background, Some(hex(0x282a36)));
    assert_eq!(c.palette[1], Some(hex(0xff0000)));
    assert_eq!(c.foreground, Some(Rgba::from_rgb(255, 0, 128)));
    assert_eq!(c.cursor, None);
    assert!(parse(t.as_bytes()).is_ok());
}

#[test]
fn itermcolors_dark_variant_fallback() {
    let t = plist(&color(
        "Background Color (Dark)",
        "<real>1</real>",
        "<real>1</real>",
        "<real>1</real>",
    ));
    assert_eq!(parse_itermcolors(&t).background, Some(hex(0xffffff)));
}

#[test]
fn itermcolors_missing_component_skips_entry() {
    let t = plist("<key>Background Color</key><dict><key>Red Component</key><real>1</real></dict>");
    assert_eq!(parse_itermcolors(&t).background, None);
}

#[test]
fn malformed_input_never_panics() {
    for t in [
        "<plist><dict><key>",
        "<plist><dict><key>Background Color</key><dict>",
        "<plist",
        "<!--",
        "<plist><dict></dict></dict></dict>",
    ] {
        let _ = parse(t.as_bytes());
    }
    let deep = format!("<plist><dict>{}", "<key>a</key><dict>".repeat(5000));
    let _ = parse(deep.as_bytes());
    let _ = parse(&[0xff, 0xfe, 0x3d, 0xc3]);
}

#[test]
fn binary_plist_is_rejected() {
    assert_eq!(parse(b"bplist00\x01\x02"), Err(ImportError::BinaryPlist));
}

#[test]
fn missing_background_is_not_a_theme() {
    assert_eq!(
        parse(b"foreground = #ffffff\n"),
        Err(ImportError::NotATheme)
    );
    assert_eq!(parse(b""), Err(ImportError::NotATheme));
}

#[test]
fn oversized_is_rejected() {
    assert_eq!(
        parse(&vec![b'a'; MAX_BYTES + 1]),
        Err(ImportError::TooLarge)
    );
}

#[test]
fn errors_display_the_brief_messages() {
    assert_eq!(
        ImportError::TooLarge.to_string(),
        "The file is larger than 1 MB."
    );
}

#[test]
fn to_ghostty_round_trips() {
    let mut c = ImportedColors {
        background: Some(hex(0x282a36)),
        foreground: Some(hex(0xf8f8f2)),
        cursor: Some(hex(0x010203)),
        selection: None,
        ..Default::default()
    };
    c.palette[0] = Some(hex(0x21222c));
    c.palette[15] = Some(hex(0xffffff));
    let s = to_ghostty("Dracula+", &c);
    assert_eq!(parse_ghostty(&s), c);
    assert_eq!(stored_name(&s), Some("Dracula+".to_string()));
    assert_eq!(stored_name("background = #000000"), None);
}
