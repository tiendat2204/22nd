### Task 2: Ghostty and iTerm theme parsers (`twenty2nd_ui::theme_import`)

**Files:**
- Create: `crates/ui/src/theme_import.rs`
- Modify: `crates/ui/src/lib.rs`
- Test: `crates/ui/tests/theme_import.rs`

**Interfaces:**
- Produces:
  - `#[derive(Debug, Clone, PartialEq, Default)] pub struct ImportedColors { pub background: Option<Color32>, pub foreground: Option<Color32>, pub cursor: Option<Color32>, pub selection: Option<Color32>, pub palette: [Option<Color32>; 16] }`
  - `pub const MAX_BYTES: usize = 1_048_576;`
  - `pub enum ImportError { TooLarge, BinaryPlist, NotATheme }`, with `Display`:
    - "The file is larger than 1 MB."
    - "Binary .itermcolors files are not supported; export the theme as XML."
    - "No background colour found: not a Ghostty or iTerm theme."
  - `pub fn parse(bytes: &[u8]) -> Result<ImportedColors, ImportError>`. Longer than `MAX_BYTES` → `TooLarge`. Starts with `bplist00` → `BinaryPlist`. Contains `<plist` → iTerm. Anything else → Ghostty (lossy UTF-8, BOM stripped). No `background` → `NotATheme`.
  - `pub fn parse_ghostty(text: &str) -> ImportedColors`. Lines are trimmed (CRLF ok). Lines starting with `#` are skipped. Each line splits at the first `=`, and key and value are trimmed. Keys read: `background`, `foreground`, `cursor-color`, `selection-background`, and `palette` with value `N=COLOR` for `N` in `0..=15` (anything above is ignored). `COLOR` is `#rrggbb` or `rrggbb`, any case. Anything else (named colours, `#rgb`, garbage) skips that entry only. Later lines win, and unknown keys are ignored.
  - `pub fn parse_itermcolors(text: &str) -> ImportedColors`. Reads the top-level plist `<dict>`, skipping comments. Keys: `Background Color`, `Foreground Color`, `Cursor Color`, `Selection Color`, `Ansi 0 Color` … `Ansi 15 Color`. When a plain key is absent, `<name> (Dark)` is used. The inner dict has `Red Component`, `Green Component` and `Blue Component` as `<real>` or `<integer>`; each value is clamped to 0..=1, multiplied by 255 and rounded. If a component is missing, the entry is skipped. `Alpha Component` and `Color Space` are ignored: values are taken as sRGB (P3 not converted).
  - `pub fn to_ghostty(name: &str, c: &ImportedColors) -> String` writes the stored form: first line `# name = <name>`, then the keys above. `pub fn stored_name(text: &str) -> Option<String>` reads that first line back.

- [ ] **Step 1: Write the failing tests.**
  - `ghostty_reads_the_five_keys_and_palette`, on the sample
    ```
    # Dracula+
    background = 282a36
    foreground = #F8F8F2
    cursor-color = #f8f8f2
    selection-background = 44475a
    palette = 0=#21222c
    palette=4=#bd93f9
    palette = 15=#ffffff
    font-size = 13
    ```
    Expected: background `#282a36`, foreground `#f8f8f2`, cursor `#f8f8f2`, selection `#44475a`; `palette[0] == #21222c`, `[4] == #bd93f9`, `[15] == #ffffff`, others `None`.
  - `ghostty_ignores_bad_and_out_of_range_entries`: `palette = 16=#000000`, `palette = 200=#123456`, `palette = 3=zzz`, `foreground = red` and `background = #fff` all leave the slot `None`.
  - `ghostty_later_lines_win`.
  - `crlf_and_bom_are_tolerated`: `"\u{feff}background = #000000\r\n"` gives background `#000000`.
  - `itermcolors_reads_components`: Background with Red 0.15686274509803921, Green 0.16470588235294117, Blue 0.21176470588235294 gives `#282a36`; `<integer>1</integer>` gives 255; Red 1.7 clamps to 255.
  - `itermcolors_dark_variant_fallback`: only `Background Color (Dark)` present → it is used.
  - `binary_plist_is_rejected`, `missing_background_is_not_a_theme`, `oversized_is_rejected` (`MAX_BYTES + 1` bytes → `TooLarge`).
  - `to_ghostty_round_trips`: `parse_ghostty(&to_ghostty("Dracula+", &c)) == c` and `stored_name(..) == Some("Dracula+")`.
- [ ] **Step 2: Run** `cargo test -p twenty2nd-ui --test theme_import`. Expected: FAIL.
- [ ] **Step 3: Implement** with a small hand-written tokenizer. No new crate.
- [ ] **Step 4: Run** the same tests. Expected: PASS.
- [ ] **Step 5: Commit** `theme: parse Ghostty and iTerm theme files`.

