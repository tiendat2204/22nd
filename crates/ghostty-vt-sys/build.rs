//! Links the static libghostty-vt.a, but only on macOS with the `link` feature. Without it this
//! only reads the pinned version from `scripts/ghostty/versions.env` (for `PINNED_VERSION`), so
//! a default build needs neither the prefix nor Zig.
//!
//! The prefix (`GHOSTTY_VT_PREFIX`, default `~/.cache/22nd-ghostty/vt-<pinned version>`) is made
//! by `scripts/ghostty/build-libghostty-vt.sh`. Nothing here downloads or builds anything.

use std::env;
use std::fs;
use std::path::{Path, PathBuf};

fn main() {
    let manifest = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap());
    let versions = manifest.join("../../scripts/ghostty/versions.env");
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed={}", versions.display());
    println!("cargo:rerun-if-env-changed=GHOSTTY_VT_PREFIX");
    let version = fs::read_to_string(&versions)
        .expect("read scripts/ghostty/versions.env")
        .lines()
        .find_map(|l| {
            l.strip_prefix("GHOSTTY_VT_VERSION=")
                .map(|v| v.trim().to_owned())
        })
        .expect("versions.env sets GHOSTTY_VT_VERSION");
    println!("cargo:rustc-env=TWENTY2ND_GHOSTTY_VT_VERSION={version}");

    let macos = env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("macos");
    if !macos || env::var_os("CARGO_FEATURE_LINK").is_none() {
        return;
    }

    let prefix = match env::var_os("GHOSTTY_VT_PREFIX") {
        Some(p) => PathBuf::from(p),
        None => PathBuf::from(env::var_os("HOME").expect("HOME is not set"))
            .join(format!(".cache/22nd-ghostty/vt-{version}")),
    };
    let archive = prefix.join("lib/libghostty-vt.a");
    let include = prefix.join("include");
    if !archive.is_file() || !include.join("ghostty/vt.h").is_file() {
        panic!(
            "libghostty-vt not found at {}: run scripts/ghostty/build-libghostty-vt.sh",
            prefix.display()
        );
    }

    // The committed bindings must come from exactly these headers (all of include/ghostty).
    let bindings = manifest.join("src/bindings.rs");
    println!("cargo:rerun-if-changed={}", bindings.display());
    println!("cargo:rerun-if-changed={}", archive.display());
    let text = fs::read_to_string(&bindings).expect("read src/bindings.rs");
    let pinned = text
        .lines()
        .next()
        .and_then(|l| l.strip_prefix("// include/ghostty sha256: "))
        .map(str::trim)
        .unwrap_or_default();
    let actual = headers_hash(&include);
    if pinned != actual {
        panic!(
            "bindings are for another libghostty-vt; run scripts/ghostty/bindgen.sh \
             (bindings.rs has include/ghostty sha256 {pinned:?}, {} has {actual})",
            include.display()
        );
    }

    // macOS ld picks a dylib over the archive even under `static=`, so link from a directory
    // that holds only the archive.
    let link_dir = PathBuf::from(env::var("OUT_DIR").unwrap()).join("ghostty-vt-static");
    fs::create_dir_all(&link_dir).expect("create link dir");
    fs::copy(&archive, link_dir.join("libghostty-vt.a")).expect("copy libghostty-vt.a");
    println!("cargo:rustc-link-search=native={}", link_dir.display());
    println!("cargo:rustc-link-lib=static=ghostty-vt");
}

/// The SHA-256 of the manifest `shasum -a 256` prints for every file under `include/ghostty`,
/// sorted bytewise by path (`<hex>  ghostty/<path>` lines). `scripts/ghostty/bindgen.sh`
/// (`headers_hash`) computes the same thing.
fn headers_hash(include: &Path) -> String {
    fn walk(dir: &Path, rel: &str, out: &mut Vec<(String, PathBuf)>) {
        for entry in fs::read_dir(dir).expect("read include dir") {
            let entry = entry.unwrap();
            let name = entry.file_name().into_string().expect("UTF-8 header path");
            let rel = format!("{rel}/{name}");
            let path = entry.path();
            if entry.file_type().unwrap().is_dir() {
                walk(&path, &rel, out);
            } else {
                out.push((rel, path));
            }
        }
    }
    let mut files = Vec::new();
    walk(&include.join("ghostty"), "ghostty", &mut files);
    files.sort();
    let mut manifest = String::new();
    for (rel, path) in files {
        println!("cargo:rerun-if-changed={}", path.display());
        let digest = hex(&sha256(&fs::read(&path).expect("read header")));
        manifest.push_str(&format!("{digest}  {rel}\n"));
    }
    hex(&sha256(manifest.as_bytes()))
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// SHA-256 (FIPS 180-4), so the build script needs no dependency.
fn sha256(data: &[u8]) -> [u8; 32] {
    const K: [u32; 64] = [
        0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4,
        0xab1c5ed5, 0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe,
        0x9bdc06a7, 0xc19bf174, 0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f,
        0x4a7484aa, 0x5cb0a9dc, 0x76f988da, 0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7,
        0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967, 0x27b70a85, 0x2e1b2138, 0x4d2c6dfc,
        0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85, 0xa2bfe8a1, 0xa81a664b,
        0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070, 0x19a4c116,
        0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
        0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7,
        0xc67178f2,
    ];
    let mut h: [u32; 8] = [
        0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab,
        0x5be0cd19,
    ];
    let mut msg = data.to_vec();
    msg.push(0x80);
    while msg.len() % 64 != 56 {
        msg.push(0);
    }
    msg.extend_from_slice(&((data.len() as u64) * 8).to_be_bytes());
    for block in msg.as_chunks::<64>().0 {
        let mut w = [0u32; 64];
        for (i, c) in block.as_chunks::<4>().0.iter().enumerate() {
            w[i] = u32::from_be_bytes(*c);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16]
                .wrapping_add(s0)
                .wrapping_add(w[i - 7])
                .wrapping_add(s1);
        }
        let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut hh] = h;
        for i in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ (!e & g);
            let t1 = hh
                .wrapping_add(s1)
                .wrapping_add(ch)
                .wrapping_add(K[i])
                .wrapping_add(w[i]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let t2 = s0.wrapping_add(maj);
            hh = g;
            g = f;
            f = e;
            e = d.wrapping_add(t1);
            d = c;
            c = b;
            b = a;
            a = t1.wrapping_add(t2);
        }
        for (x, y) in h.iter_mut().zip([a, b, c, d, e, f, g, hh]) {
            *x = x.wrapping_add(y);
        }
    }
    let mut out = [0u8; 32];
    for (i, word) in h.iter().enumerate() {
        out[i * 4..i * 4 + 4].copy_from_slice(&word.to_be_bytes());
    }
    out
}
