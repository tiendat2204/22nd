# Branch review: daemon area (gpui-port vs main)

Scope: `crates/{daemon,proto,client,accounts,agent,app,ui}`, `scripts/**` (except `scripts/ghostty`),
`.github/**`, root `Cargo.toml`/`Cargo.lock`/`rust-toolchain.toml`. Diff `git diff main...gpui-port`.

## Findings

No Critical or Important findings.

### Minor

- **M1. `crates/accounts/src/shim.rs:149` (the `hook_block` Codex arm): `_22_on=1` is set but never read.**
  Only the Claude arm uses `_22_on` (to skip `--settings`). In the Codex arm it is dead. Nothing goes
  wrong because of it. Fix: drop the line, or use it as the Claude arm does.

## Checked and found correct

- **Append-only wire.** I compared the variant lists against main. `ClientMsg` is unchanged up to
  `ScrollTo` (13), followed by `Park`, `Unpark`, `JumpPrompt` and `HookReport` (14 to 17).
  `DaemonMsg` is unchanged up to `Matches` (10), followed by `Report`, `Notice`, `Parked` and
  `Unparked`. `HandoffMsg` is identical. `SessionInfo`, `SpawnSpec` and `ScreenUpdate` are unchanged,
  and so are the term wire types (`Cell`, `Size`, `Match`, `CommandSpec`). The v1 alacritty
  `Payload` is also unchanged. `wire_layout_is_pinned` and `new_variants_are_appended` pin the
  indices. `PROTOCOL_VERSION` is 7 (main 6, v0.1.0 5) and `HANDOFF_VERSION` is 4.
- **Handoff 4 with a v3 fallback, against a main or v0.1.0 peer.**
  - **New daemon takes over an old one.** The old daemon checks the version before `BUSY` and before
    freezing, and refuses with `handoff version 4 is not supported (this daemon speaks 3)`. The text
    is the same in main and v0.1.0. `take_over` reconnects once, asks for 3, and restores v1 states.
  - **Old client meets the new daemon.** A main or v0.1.0 client is refused with a protocol
    mismatch. It then launches its own `--takeover`, which asks for 3. The new daemon serves 3 via
    `legacy_v1`: Ghostty sessions arrive as a blank screen, and parked sessions are killed first.
  - **Hook reports to an old daemon.** A main daemon cannot decode `HookReport` (index 17), so its
    `handshake` returns an error and closes the connection. The hook does not wait for a reply.
- **Registry and the spawn log line.** The log line is now `spawn id={id} program={basename}
  engine={tag}`. `scripts/measure-rss.sh:136` and `crates/app-gpui/scripts/probe-lib.sh:129` only
  run `grep -c 'spawn id='`, so they still match, and no other log line contains `spawn id=`.
- **Park, kill and freeze.**
  - `begin_kill` and `finish_kill` keep a parked session out of the list.
  - An unconfirmed parked kill is parked again, or handed over while draining.
  - `freeze_all` kills parked sessions before it waits.
  - `Info`, `Report` and `Removed` are sent under the registry lock, so no frame of a session
    arrives after its `Removed`.
- **Accounts hooks and the shim.**
  - Files are written only under `<root>/agent-hooks`. The temp file is opened `O_EXCL` and
    `O_NOFOLLOW`, and symlinks are refused.
  - The shim adds flags only when the daemon-issued socket and token are both set. It never sets
    them, and never puts the token on argv.
  - `HOME` is a temp dir in the tests, which check that `~/.claude`, `~/.codex` and `~/.claude.json`
    stay untouched.
  - No token is logged: `HookToken` and `HookReportBody` `Debug` redact, and `hook_cmd`, `hook.rs` and
    `report.rs` never log or print.
- **Agent hook parsing (`agent/src/hook.rs`).**
  - Input is bounded: stdin 64 KiB, argv 1 MiB, `msg` 2048 bytes. `msg` is sanitized and base64.
  - Only the named fields are read.
  - stdin is always read or drained to EOF. Every exit path is 0, and panics are swallowed.
- **egui unchanged.** There is no diff in `crates/app`. The `crates/ui` change only adds a
  `MarkKind::Error` arm, which `Features::NONE` never reaches. `InProcessBackend` gains `strip_hook_env`,
  which only removes two variables, plus park, report and notice methods that egui never calls. The
  notice queues are bounded (session `MAX_SESSION_NOTICES`, client cache 32), so egui never draining
  them does not grow memory.
- **CI.**
  - `ci.yml` adds a macOS `ghostty` job. Its cache path matches the build script's default prefix
    (`~/.cache/22nd-ghostty/vt-$GHOSTTY_VT_VERSION`).
  - `windows.yml` is unchanged and still correct. On this Windows host,
    `cargo clippy --workspace --all-targets -D warnings` passes, including the new `ghostty-vt-sys`
    member.
  - `cargo test` for proto, agent, client, ui, accounts and daemon passes, except the known G30 test
    `ui fonts::fallback_covers_vietnamese`.
  - The Windows `22nd-daemon hook` exits 0 silently.
- **Cargo.lock.** No new external crates: only the workspace member and `base64`, `serde_json` and
  `libc` edges to existing packages.

## Verdict

**Ready to merge.**
