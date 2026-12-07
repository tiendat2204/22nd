//! Links a prebuilt libghostty-vt and generates its bindings.
//!
//! `GHOSTTY_VT_PREFIX` is the `--prefix` of a `zig build` of the libghostty-vt release
//! tarball (it holds `include/ghostty/vt.h` and `lib/libghostty-vt.a`). Build and run steps:
//! docs/research/2026-12-07-ghostty-vt-spike.md (section "Reproduce").

use std::env;
use std::path::PathBuf;

fn main() {
    println!("cargo:rerun-if-env-changed=GHOSTTY_VT_PREFIX");
    let prefix = PathBuf::from(
        env::var("GHOSTTY_VT_PREFIX").expect("set GHOSTTY_VT_PREFIX to a libghostty-vt install"),
    );
    let include = prefix.join("include");
    let lib = prefix.join("lib");

    // The install's lib/ also holds the shared library, which macOS ld would pick over the
    // archive; link from a directory that holds only the archive.
    println!("cargo:rerun-if-env-changed=GHOSTTY_VT_LINK");
    if env::var("GHOSTTY_VT_LINK").as_deref() == Ok("dylib") {
        // Shared library (on Windows: link the import library ghostty-vt.lib, ship the DLL).
        println!("cargo:rustc-link-search=native={}", lib.display());
        println!("cargo:rustc-link-lib=dylib=ghostty-vt");
        return bindgen_into_out_dir(&include);
    }
    let out_dir = PathBuf::from(env::var("OUT_DIR").unwrap());
    let link_dir = out_dir.join("ghostty-vt-static");
    std::fs::create_dir_all(&link_dir).unwrap();
    let target = env::var("TARGET").unwrap();
    let (archive, link_name) = if target.contains("windows") {
        // Ghostty names the Windows static archive apart from the DLL's import library.
        ("ghostty-vt-static.lib", "ghostty-vt-static")
    } else {
        ("libghostty-vt.a", "ghostty-vt")
    };
    std::fs::copy(lib.join(archive), link_dir.join(archive)).expect("copy archive");
    println!("cargo:rerun-if-changed={}", lib.join(archive).display());
    println!("cargo:rustc-link-search=native={}", link_dir.display());
    println!("cargo:rustc-link-lib=static={link_name}");
    if target.contains("windows") {
        println!("cargo:rustc-link-lib=dylib=ntdll");
    }

    bindgen_into_out_dir(&include);
}

fn bindgen_into_out_dir(include: &std::path::Path) {
    let bindings = bindgen::Builder::default()
        .header(include.join("ghostty/vt.h").to_str().unwrap())
        .clang_arg(format!("-I{}", include.display()))
        // Without GHOSTTY_STATIC the Windows headers declare every function dllimport.
        .clang_args(
            (env::var("GHOSTTY_VT_LINK").as_deref() != Ok("dylib")).then_some("-DGHOSTTY_STATIC"),
        )
        .allowlist_function("ghostty_.*")
        .allowlist_type("Ghostty.*")
        .allowlist_var("GHOSTTY_.*")
        .prepend_enum_name(false)
        .layout_tests(false)
        .generate()
        .expect("bindgen");
    let out = PathBuf::from(env::var("OUT_DIR").unwrap()).join("ghostty_vt.rs");
    bindings.write_to_file(out).expect("write bindings");
}
