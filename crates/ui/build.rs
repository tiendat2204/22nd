//! Turns `assets/design.tokens` into `OUT_DIR/tokens.rs`; a bad token is a compile error.

#[allow(dead_code, reason = "the library uses the rest of the schema module")]
#[path = "src/tokens_schema.rs"]
mod tokens_schema;

/// (Rust ident, SVG file) for every logo variant.
const LOGOS: [(&str, &str); 3] = [
    ("CLAUDE", "assets/logos/claude.svg"),
    ("OPENAI", "assets/logos/openai.svg"),
    ("OPENAI_DARK", "assets/logos/openai-dark.svg"),
];
const SIZES: [u32; 3] = [16, 32, 48];

/// Rasterises `svg` into a straight-alpha RGBA square of `px`, scaled to fit and centred.
fn rasterise(svg: &str, px: u32) -> Vec<u8> {
    let tree =
        resvg::usvg::Tree::from_str(svg, &resvg::usvg::Options::default()).expect("parse logo svg");
    let size = tree.size();
    let scale = (px as f32 / size.width()).min(px as f32 / size.height());
    let dx = (px as f32 - size.width() * scale) / 2.0;
    let dy = (px as f32 - size.height() * scale) / 2.0;
    let mut pixmap = resvg::tiny_skia::Pixmap::new(px, px).expect("pixmap");
    let transform = resvg::tiny_skia::Transform::from_translate(dx, dy).pre_scale(scale, scale);
    resvg::render(&tree, transform, &mut pixmap.as_mut());
    // tiny-skia stores premultiplied alpha; egui's `from_rgba_unmultiplied` wants straight.
    pixmap
        .pixels()
        .iter()
        .flat_map(|p| {
            let c = p.demultiply();
            [c.red(), c.green(), c.blue(), c.alpha()]
        })
        .collect()
}

fn logos() {
    let mut out = String::new();
    for (name, path) in LOGOS {
        println!("cargo:rerun-if-changed={path}");
        let svg = std::fs::read_to_string(path).unwrap_or_else(|e| panic!("read {path}: {e}"));
        for px in SIZES {
            let bytes = rasterise(&svg, px);
            out.push_str(&format!(
                "pub static {name}_{px}: [u8; {}] = {bytes:?};\n",
                bytes.len()
            ));
        }
    }
    let dest = std::path::Path::new(&std::env::var("OUT_DIR").expect("OUT_DIR")).join("logos.rs");
    std::fs::write(dest, out).expect("write logos.rs");
}

fn main() {
    logos();
    const TOKENS: &str = "assets/design.tokens";
    println!("cargo:rerun-if-changed={TOKENS}");
    println!("cargo:rerun-if-changed=src/tokens_schema.rs");
    let src = std::fs::read_to_string(TOKENS).expect("read assets/design.tokens");
    let tokens = tokens_schema::parse(&src).unwrap_or_else(|err| panic!("design.tokens: {err}"));
    let out = std::path::Path::new(&std::env::var("OUT_DIR").expect("OUT_DIR")).join("tokens.rs");
    std::fs::write(out, tokens_schema::emit_rust(&tokens)).expect("write tokens.rs");
}
