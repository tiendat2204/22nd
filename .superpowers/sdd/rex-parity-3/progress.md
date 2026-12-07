# Rex parity batch G progress
Research 60466cd (research.md). Controller calls + waves: g-batch.md. Base: gpui-port after F1/F7 (F3, F5 still in fix/review on rx-f3/rx-f5).
G1 done 831bc12 → review Ready (minors: no opt-out for ^A in vim/tmux → owner; copy-mode precedence untested; raw bytes in test; stale docs) → merged (conflicts features 0..16, state.rs, core.rs set_features; controller gate fmt, clippy, core 945/8 G30, gpui cross-clippy) + rx-g1b minors 3/4 merged.
G4 done 79167c5 → review dispatched. G7 dispatched (rx-g7 off 0dbfa26).
Codex round 2: #1 copy mode `g V G y` before g's frame → anchor at old top, short yank silently → CONFIRMED → F3 fix round 3 on rx-f3b (queue keys while scroll target unconfirmed). #2 QuickView reused view by id across lineages → CONFIRMED, fixed rx-f5c (fresh state → new view, like shell panes; gpui test, Mac-only) merged.
Codex round 3: #1 = round 2 #1 (fixed on rx-f3b 0fbe421: keys queue while a scroll target is unconfirmed). #2 copy mode exits at once on an already-exited pane → CONFIRMED (spec meant live→ended) → F3 round 4 on rx-f3b.
G4 review Ready (M1 pre-existing drag uses live screen → follow first; M2 unit lost on drop; M3/M4 tests) → fix round 1 + merge gpui-port sent.
G7 done 0ae58b5 (SettingAction::Theme; rows behind full_palette) → review dispatched.
