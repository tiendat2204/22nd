# gpui port: a framework-free core and a Rex-style gpui frontend (macOS first)

Date: 2026-12-06. Owner decisions in conversation: "làm gpui trước", "C rồi A", "macOS trước, Windows từ từ",
"giữ nguyên daemon, terminal (alacritty_terminal), giao thức, client; bên Rex làm như nào nên áp dụng theo",
"chia subagent làm cho nhanh".

Research behind this design (git-ignored scratch, copied to docs/handoff at the end):
`.superpowers/sdd/gpui/rex-research.md`, `gpui-research.md`, `port-map.md`.

## Why

The owner wants 22nd to look and behave like Rex (Superlogical) with a native-feeling, GPU-drawn UI,
written in Rust like the rest of 22nd. egui gave 22nd a Rex-like look (UI refresh phases 1–4) but it
draws everything itself and stays "not quite native" (scrolling, text, IME, accessibility). gpui (Zed's
UI framework, Apache-2.0) is a GPU-first Rust UI with native window integration on macOS (traffic
lights, transparent title bar, blur, multiple windows, IME through NSTextInputClient) and a Windows
backend (DirectX 11).

Success: on macOS, the owner runs a gpui build of 22nd daily with everything the egui build does today
(worktrees, tab groups, panes, terminals via the daemon, find, launcher, accounts and quota, notifications,
Settings window, themes, Glass, update check, app icon), it feels at least as smooth, idle CPU/RAM stay in
budget, and Vietnamese Telex typing works in terminals and text fields.

## What Rex does that we follow (from Rex's public docs; Rex has no public source or licence)

- A server process owns the shells; clients attach. 22nd already has this: the daemon owns sessions,
  the app is a client (`crates/daemon`, `crates/client`, `crates/proto`). Kept as is.
- Model: session → window (tab) → block (pane). 22nd: worktree → tab group → tab → pane split. Kept.
- Status that carries meaning (working / waiting on you / done) on tabs, session list and Dock badge;
  program icons; pane headers; themes with import and tint; translucent/blurred chrome; a session picker
  and a command palette; keyboard-first. 22nd has most of these (phases 1–4); the gpui frontend keeps them
  and makes them feel native.
- We copy no Rex code or assets (none published, no licence). We copy no GPL code from Zed (`terminal`,
  `terminal_view`, `workspace`, `editor` crates); only Apache-2.0 crates (`gpui`, `gpui_macos`,
  `gpui_windows`, and other Apache-2.0 crates if needed).

## Goals

1. A new `core` crate with all workspace state and logic, no UI framework dependency.
2. A new `design` crate: tokens, themes, theme import, icons, fonts/logos bytes, contrast maths — no UI dependency.
3. A new `app-gpui` crate: the macOS gpui frontend over `core`, at parity with the egui app.
4. The egui app keeps working and passing its tests while `core` is extracted (strangler); it is deleted
   once `app-gpui` reaches parity and the owner signs off. Windows keeps the egui build until a later
   Windows phase moves it to gpui.
5. Daemon, terminal (`crates/term` on `alacritty_terminal`), protocol and client unchanged except for
   fixes that land independently (backlog tracks T2, T3).

## Non-goals (this design)

- Windows on gpui (later phase W1–W2).
- New Rex features 22nd lacks (command palette ⌘⇧P, undo close tab, global quick terminal, sounds,
  key sequences/modes). Listed for a follow-up design after parity.
- Remote hosts, an agent-control CLI, Lua — excluded by 22nd's spec as before.
- Visual redesign: the gpui frontend matches the current 22nd look (mockup v5 + phases 1–4), refined only
  where gpui makes the native behaviour better (e.g. scrolling, text rendering).

## Anti-goals (fail even if it works)

- Copying GPL (Zed app crates) or unlicensed (Rex) code.
- Breaking the egui app or losing a running agent session during the transition.
- Idle CPU rising measurably, or anything repainting continuously while idle.
- Writing to `~/.claude`, `~/.codex`, `~/.claude.json`; logging credentials.
- Two copies of workspace logic (one per frontend) — logic lives once, in `core`.

## Constraints

- gpui as a git dependency on `zed-industries/zed`, pinned rev (spike rev
  `ce8287d2db6a529656c58b26161187b499652caf`); upgrades are deliberate tasks. If gpui-component is used,
  its gpui rev decides ours (two gpui versions cannot coexist).
- macOS toolchain: today Command Line Tools only; gpui's `runtime_shaders` feature avoids build-time
  Metal compilation. If full Xcode turns out to be required, the owner installs it (spike result decides).
- Budgets: idle RSS ≤ 150 MB app + daemon (egui today ~125 MB); idle CPU within 0.5 pp of egui;
  contrast ≥ 4.5:1 for all text (ruling R6/R10 carry over).
- Tests: logic tests move with the logic into `core` and keep passing; the egui frame tests keep passing
  until egui is deleted; gpui gets its own interaction/visual tests for what matters.

## Approaches considered

- **A. Strangler (chosen, after C):** extract `core` while egui stays green, grow `app-gpui` beside it,
  switch at parity. Costs ~30–40 % more work in the extraction phase; buys a regression net and an app
  that always runs.
- **B. Big bang:** new gpui app reusing backend crates, egui frozen. Faster to a first window, but logic
  written twice and ~355 UI tests lost on day one.
- **C. Spikes first (running now):** five throwaway spikes decide go/no-go and fill in gpui specifics:
  terminal grid + Telex IME, window chrome (title bar, tabs, sidebar), Glass sidebar blur, tab
  drag-and-drop, Settings second window + text input. A starts in parallel with the parts that don't
  depend on spike results (`core` extraction).

## The design

### Layering

```
crates/
  term proto client daemon git accounts usage notify os agent   unchanged
  design   NEW  from crates/ui minus egui: tokens → design::Rgba, themes, theme_import, Theme + t(),
                icons enum + font/logo bytes, glass_alpha / contrast maths
  core     NEW  no UI dep: geom (Rect/Pos/Size f32), Waker (Arc<dyn Fn()+Send+Sync>) + Jobs,
                input (KeyEvent/KeyChord → term bytes, clipboard actions), commands (Command, Platform,
                shortcut tables), prefs (settings, theme_store, update_check, notify config),
                workspace (layout.json, groups, panes, tab model, Workspace controller: run(Command),
                tick(now), dialogs, spawn/attach/kill/close, epoch, pane statuses),
                terminal (per-session state: selection, scroll, find; colour resolution, run batching),
                launcher, view-models (sidebar, status line with a Measure trait, chrome frame layout,
                drop zones, diff view, Settings pages/nav, accounts/quota, Glass sync), daemon link/wiring/stage
  ui       egui-only rest of crates/ui      → deleted at parity
  app      egui frontend, thinned to rendering + adapters over core → deleted at parity (macOS);
           Windows keeps it until the Windows phase
  app-gpui NEW  gpui Application, windows, Elements; adapters core ↔ gpui
```

Rules: `core` never measures text (takes `&dyn Measure`); frame layout caches live in `core` as
`geom::Rect`, written by the frontend after layout; `Waker` replaces every `egui::Context` held for
repaint (gpui: notify the workspace entity).

### Phases and tasks (from port-map.md; each task = one subagent in its own worktree, reviewed, merged)

- **Phase 0 — spikes S1–S5** (running): go/no-go + gpui specifics. Exit: all five reports; a go/no-go
  ruling recorded; Telex and terminal throughput must PASS (or have a credible fix) to continue to Phase 2.
- **Phase 1 — extract `core`** (egui green throughout): C1 core skeleton (geom, Waker, Jobs) → in
  parallel C2 design crate, C4 daemon link/wiring/stage, C5 commands + input, C10 accounts/quota/notify →
  in parallel C3 pure modules, C6 terminal state, C8 launcher, C9 view-models → C7 find, C11 settings
  model → C12a/C12b Workspace controller (serial spine; WorkspaceView becomes egui rendering only;
  ~150 frame tests re-expressed as pure core tests).
- **Phase 2 — `app-gpui` on macOS:** G1 skeleton (window per S2, theme, fonts, Waker, keymap from
  core::commands, menu, daemon gate) → G2 terminal element (per S1) → G3 terminal input + IME → G4
  sidebar, G5 tab bars/groups/panes/DnD (per S4), G6 status line + popovers, G7 find + launcher, G8 dialogs
  + diff view, G9 Settings window (per S5), G10 Glass (per S3) + app icon + update banner + notification
  focus → G11 gpui test port + screenshot checks → G12 packaging, parity checklist, owner sign-off,
  delete egui `app`/`ui` for macOS. Phase 2 starts as soon as the spikes pass and C1/C2/C5 have merged;
  G-tasks run in parallel where their core dependencies have landed.
- **Phase 3 — Windows on gpui** (later, separate go/no-go).

Size: ~33 tasks (5 spikes, 13 core, 12 gpui, 2 Windows). 3–4 tasks run at a time (disk and CPU on this
Mac are the limit: ~26 GB free; gpui builds share one target directory).

### Integration

- Integration branch `gpui-port` from main; Phase 1 merges keep `main`-quality (all checks green, egui app
  unchanged for the owner). Phase 2 lands behind a second binary `22nd-gpui` (or a Cargo feature) so the
  owner can run both builds side by side; the daily build switches at G12 sign-off.
- Every task: TDD, task review (spec + quality), merge; a whole-branch review at each phase end
  (Phase 1 end, Phase 2 end).

## Left to the builder

- Module boundaries inside `core` beyond the list above; exact trait shapes (`Measure`, `Waker`).
- Whether to use gpui-component (decided by spike S5 and S2: licence Apache-2.0, rev compatibility,
  churn) or write our own small widget kit.
- Test tooling for gpui (gpui's `TestAppContext` vs screenshots).

## Calls made (owner to confirm while reading)

1. The backlog tracks T2 (daemon hardening) and T3 (Find + protocol 6) are reviewed and merged into main
   independently of this port — they don't depend on the UI. T1 (egui flaky tests) stays stopped; its
   daemon/term test fixes may be salvaged into a small task later.
2. During Phase 1–2, no new features are added to the egui app (bug fixes only), so logic isn't written twice.
3. The gpui build matches today's 22nd look; Rex-only features come in a follow-up design after parity.

## Decisions after the builder check (controller's calls — owner to confirm while reading)

4. **Spike gate.** Phase 1 (`core` extraction) proceeds whatever the spikes say — it improves the egui app
   on its own. Phase 2 (gpui frontend) starts only if: S1 terminal p95 frame time ≤ 16 ms while streaming
   `yes | head -n 200000`, idle CPU ≤ 0.5 %, and Telex composes correctly in the terminal (owner hand check
   if it can't be automated); S2–S5 have no blocker without a known workaround. If a gate fails, the
   fallback is: keep egui as the daily UI, record the gap, and retry when gpui upstream moves.
5. **gpui pin and patches.** Pin the spike rev for all of Phase 2. A small local patch to gpui is allowed
   the way 22nd already patches winit (`vendor/` + `[patch]`), only for a documented gap (e.g. per-region
   vibrancy, an IME edge case), never a long-lived fork of Zed. gpui-component is used only if S2/S5
   recommend it and its pinned gpui rev can match ours; otherwise 22nd writes its own small widget kit.
6. **Parity.** A parity checklist is written at the start of Phase 2 from the egui app's feature list and
   its UI tests; G12 closes it with the owner's hand check. Logic tests move 1:1 into `core`; gpui gets
   interaction tests for the flows that matter (tab drag-and-drop, close confirm, launcher keys, settings
   nav, find, IME) plus screenshot checks — not one gpui test per egui test.
7. **Side by side.** The gpui build is a second binary (`22nd-gpui`) sharing the data root and the daemon.
   Persisted formats (`layout.json`, `settings.json`, themes, notify.json) stay backward compatible during
   the transition (additive, versioned; an older build ignores unknown keys as today). Only one frontend
   runs at a time: the gpui binary refuses to start while the egui app holds the instance lock, and vice versa.
8. **Windows.** The egui `app` and `ui` crates stay in the workspace, and Windows clippy/tests stay green on
   every merge, until Phase 3 moves Windows to gpui. "Delete egui at parity" means: the macOS daily build
   switches to gpui; the egui code is removed only when Windows no longer needs it.
9. **Budgets.** Measured as today (`scripts/measure-rss.sh`, release build, 22nd repo, 3 terminals, quiet
   machine): idle RSS ≤ 150 MB app + daemon, idle CPU within 0.5 pp of egui. If gpui exceeds a budget, the
   controller reports it to the owner before continuing.
10. **Toolchain and packaging.** Default to Command Line Tools + gpui `runtime_shaders`; if S1/S2 show full
    Xcode is required, the owner installs it. Packaging keeps `scripts/bundle.sh` (signing as it does today).
11. **Colour like Rex (owner, 2026-12-06).** The tab header and sidebar are too colourful today. The gpui
    frontend uses colour only where it carries meaning: status (working / waiting / done), the selected row
    and active tab accent, errors. Repo folder plates, tab program plates and Δ counts are neutral
    (monochrome glyph on a `surface` plate; Δ in `dim`). The chrome spike (S2) records the token choices.
