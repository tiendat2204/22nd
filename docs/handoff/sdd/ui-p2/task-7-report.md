# Task 7 report: phase-2 check (HEAD 06c9372, no commits made)

## Global-Constraints commands
| Command | Result |
|---|---|
| cargo fmt --all -- --check | clean |
| cargo clippy --workspace --all-targets -- -D warnings | clean |
| cargo clippy --workspace -- -D warnings | clean |
| cargo clippy --workspace --target x86_64-pc-windows-msvc --all-targets -- -D warnings | clean |
| cargo test --workspace | all pass (app: 574 passed, 3 ignored); no launcher flake this run |
| TWENTY2ND_SCHEME=light cargo test -p twenty2nd | 1st run FAILED (573/1): launcher_tests picking_a_tab_or_worktree_focuses_it (launcher_tests.rs:27 index out of bounds); a 2nd attempt left no readable output; 3rd run 574 passed. Known flake under load (another agent was running cargo loops), not fixed. |

## Measurements (release build, 22nd-p2 repo registered, 3 terminals, scripts/measure-rss.sh --no-build --idle 10 --owner-repos <22nd-p2>)
Load: the machine was busy with other agents/Chrome (ps total CPU 500-950 % during the busy runs, no rustc running at measurement time except where noted). The idle run was taken with total CPU ~3 % and 0 rustc.

| Metric | Phase 1 | Phase 2 | Note |
|---|---|---|---|
| 22nd RSS | 112.5 MB | 112.5 MB | |
| daemon RSS | 7.7 MB | 7.5 MB | |
| sum | 120.2 MB | 120.0 MB | limit 150 |
| idle CPU 22nd / daemon | 0.30 / 0.10 % | 0.40 / 0.10 % | within 0.5 pp |
| busy loop (print every 50 ms), Dark, focused | 8.1 % | ~6.5-7.0 % | machine load ~900 %; focus kept only part of the window (another app kept taking focus) |
| busy, Dark, unfocused (visible) | 8.3 % | ~6.2 % | |
| busy, Light, focused | 8.0 % | 5.05 % (20 s, 22nd frontmost at start), 3.4 % (8 s) | |
| busy, Light, unfocused | 8.4 % | 0.5-0.6 % | window was fully covered by other windows (occluded), so egui stopped painting; not comparable |
Conclusion: no CPU regression vs phase 1. Focus could not be held on 22nd because other tools kept raising Chrome/Orca, so focused/unfocused numbers are indicative only; the owner may want to re-run focused/unfocused on a quiet machine.

## Screenshots (t7-screens/, window-captured with screencapture -l)
- dark-2.png: Dark, 3 tabs, tab 3 split in two panes, right pane = fake claude with long OSC title (capsule + header ellipsized).
- light-split-agent-focused.png / light-split-shell-focused.png: Light, 2 tabs, split, agent pane focused or not.
- mockup-dark.png / mockup-light.png: mockup v5 with the Settings scrim hidden (headless Chrome; the mockup's SVG icons did not render in headless, text/layout ok).
Fake agent: a title via OSC plus `exec -a claude sleep`, so AgentProbe classifies it as Claude (idle status). Running/Waiting status text/marks were not produced in screenshots (covered by unit tests).

## What works (checked visually)
- Long title: capsule shows "A very long agent task …", header shows "A very long agent task title tha…" before the status dot; no overlap with mark/buttons in either theme.
- Gapped rounded panes, blue (Dark)/blue (Light) active outline, inactive pane dimmed; header buttons split right/down, maximize, close; status dot; first-bar sidebar toggle; capsules with program icon (Claude logo, terminal icon).

## Differences vs mockup v5 (for the owner; none changed)
1. Empty part of the tab row is hatched with diagonal stripes in both themes (drag region from phase 1); mockup has a plain bar. Spot: right of the last capsule up to the tool buttons. Whole strip.
2. Tool buttons at the top right are split-group icons with visible chord text ("⌘\", "⌘⇧\"); mockup has eye + command icons without text.
3. Idle agent: the pane header (and the sidebar row) shows a grey dot; the tab capsule shows no mark for Idle. Mockup has no idle example; inconsistent between header and capsule only.
4. Program icon plate: mockup uses a solid dark plate (Light too: dark brown/navy/black plates); 22nd uses the ~20 % tint of the program colour per plan, so in Light the plates are pale (e.g. light green for shell). Different but per plan.
5. Capsule height/spacing: 22nd capsules look the same height as mockup (30 px); the active capsule in Light has white fill with soft shadow, close to mockup. Active capsule width grows with its title (up to a cap, ~250 px for the long title) while mockup capsules hug the title; fine.
6. Mockup pane header shows icon plate-less title centred slightly right of the left edge; 22nd header has a left icon (terminal/Claude) then bold title, status text right. Same structure; offsets within a few px.
7. Window chrome not in mockup: tmux-style bottom status bar (1:zsh, 2:claude, NOTIFY, pty) and Running/Waiting/Done counters in sidebar; sidebar header "WORKTREES … PROJECTS" differs from mockup copy. Pre-existing, not phase 2.
8. In the Dark screenshot an inactive (unfocused) pane is dimmed strongly; mockup's inactive pane is only a slightly lighter surface with normal text. Design judgement.

## Fixes
None. No clear defects found.

## Cleanup
All app/daemon instances started were killed; temp homes in /tmp removed; no ~/.claude etc. writes. A stray screenshot that captured another app's window (contained private data) was deleted before finishing; keystrokes were sent only after a frontmost check in later runs (earlier runs sent a few keystrokes while focus could have been elsewhere).
