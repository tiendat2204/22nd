//! FFI to libghostty-vt 1.0.2 (Ghostty, MIT; license texts in `licenses/`).
//!
//! `bindings.rs` is bindgen output committed by `scripts/ghostty/bindgen.sh`; `extra.rs` holds the
//! cast macros and `static inline` helpers bindgen cannot emit. macOS only: on every other target
//! this crate is empty. The library is linked only with the `link` feature (see `build.rs`), so a
//! default build never needs the libghostty-vt prefix or Zig.
#![cfg(target_os = "macos")]

#[allow(
    non_upper_case_globals,
    non_camel_case_types,
    non_snake_case,
    dead_code,
    unnecessary_transmutes,
    clippy::all,
    clippy::pedantic
)]
mod bindings;
mod extra;

pub use bindings::*;
pub use extra::*;

/// The libghostty-vt release `scripts/ghostty/versions.env` pins (read by `build.rs`).
pub const PINNED_VERSION: &str = env!("TWENTY2ND_GHOSTTY_VT_VERSION");

#[cfg(test)]
mod tests {
    use super::*;

    const VERSIONS_ENV: &str = include_str!("../../../scripts/ghostty/versions.env");

    #[test]
    fn headers_and_versions_env_match_the_pin() {
        let headers = format!(
            "{GHOSTTY_VT_VERSION_MAJOR}.{GHOSTTY_VT_VERSION_MINOR}.{GHOSTTY_VT_VERSION_PATCH}"
        );
        assert_eq!(headers, PINNED_VERSION);
        assert!(VERSIONS_ENV
            .lines()
            .any(|l| l == format!("GHOSTTY_VT_VERSION={PINNED_VERSION}")));
    }

    /// The CI cache path comes from versions.env too, not a copy of the version.
    #[test]
    fn ci_reads_the_version_from_versions_env() {
        let ci = include_str!("../../../.github/workflows/ci.yml");
        assert!(ci.contains("vt-${{ steps.pins.outputs.vt }}"));
        assert!(!ci.contains(&format!("vt-{PINNED_VERSION}")));
        assert!(ci.contains(
            "hashFiles('scripts/ghostty/versions.env', 'scripts/ghostty/build-libghostty-vt.sh')"
        ));
    }

    #[test]
    fn mode_packing_matches_modes_h() {
        assert_eq!(ghostty_mode_new(2004, false), 2004);
        assert_eq!(ghostty_mode_new(4, true), 0x8004);
        assert_eq!(ghostty_mode_value(GHOSTTY_MODE_INSERT), 4);
        assert!(ghostty_mode_ansi(GHOSTTY_MODE_INSERT));
        assert!(!ghostty_mode_ansi(GHOSTTY_MODE_BRACKETED_PASTE));
    }

    #[test]
    fn palette_mask_helpers() {
        let mut m = GhosttyColorPaletteMask { bits: [0; 4] };
        ghostty_color_palette_mask_set(&mut m, 200);
        assert!(ghostty_color_palette_mask_is_set(&m, 200));
        assert_eq!(m.bits[3], 1 << 8);
        ghostty_color_palette_mask_unset(&mut m, 200);
        assert_eq!(m.bits, [0; 4]);
    }

    #[cfg(feature = "link")]
    mod link {
        use super::*;
        use std::ffi::CStr;

        #[test]
        fn version_matches_pin() {
            let v = unsafe { CStr::from_ptr(ghostty_version()) };
            assert_eq!(v.to_str().unwrap(), PINNED_VERSION);
            assert!(VERSIONS_ENV
                .lines()
                .any(|l| l == "GHOSTTY_VT_VERSION=1.0.2"));
        }

        #[test]
        fn terminal_new_write_free() {
            unsafe {
                let mut t: GhosttyTerminal = std::ptr::null_mut();
                assert_eq!(
                    ghostty_terminal_new(std::ptr::null(), &mut t, 10, 3),
                    GHOSTTY_SUCCESS
                );
                assert!(!t.is_null());
                ghostty_terminal_vt_write(t, b"hi".as_ptr(), 2);
                let mut x: u16 = u16::MAX;
                assert_eq!(
                    ghostty_terminal_get(
                        t,
                        GHOSTTY_TERMINAL_DATA_CURSOR_X,
                        (&mut x as *mut u16).cast()
                    ),
                    GHOSTTY_SUCCESS
                );
                assert_eq!(x, 2);
                ghostty_terminal_free(t);
            }
        }
    }
}
