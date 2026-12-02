//! Turns `assets/design.tokens` into `OUT_DIR/tokens.rs`; a bad token is a compile error.

#[allow(dead_code, reason = "the library uses the rest of the schema module")]
#[path = "src/tokens_schema.rs"]
mod tokens_schema;

fn main() {
    const TOKENS: &str = "assets/design.tokens";
    println!("cargo:rerun-if-changed={TOKENS}");
    println!("cargo:rerun-if-changed=src/tokens_schema.rs");
    let src = std::fs::read_to_string(TOKENS).expect("read assets/design.tokens");
    let tokens = tokens_schema::parse(&src).unwrap_or_else(|err| panic!("design.tokens: {err}"));
    let out = std::path::Path::new(&std::env::var("OUT_DIR").expect("OUT_DIR")).join("tokens.rs");
    std::fs::write(out, tokens_schema::emit_rust(&tokens)).expect("write tokens.rs");
}
