# winit 0.30.13, patched for 22nd

Upstream winit 0.30.13 from crates.io, with one change in
`src/platform_impl/macos/view.rs` (diff: `22nd-ime.patch`). Wired in by
`[patch.crates-io]` in the workspace `Cargo.toml`.

## Space lost with Vietnamese Telex (macOS)

On Space, Apple's Vietnamese Telex input method commits the word and then inserts
the space in the same keystroke:

    keyDown " "  ->  insertText("git")  setMarkedText("")  insertText(" ")

winit forwards an `insertText` only while marked text exists, and it suppresses the
key event of a keystroke that committed, so the space never reached the app
(`git log` arrived as `gitlog`). The patch forwards an `insertText` that comes
after a commit in the same `keyDown` as another `Ime::Commit`.

Checked by typing through System Events with Telex active. Drop this vendor copy
when winit fixes it upstream: re-apply the diff to the new version or remove the
`[patch.crates-io]` entry.
