# Ghostty engine progress
Plan 4b09aca (11 tasks, 5 batches). Rules: ../2026-12-07-rex-adopt/dispatch-rules.md. GE4 waits P3.
GE2 dispatched (ge2, base 4b09aca). GE1 held: disk 5.3G (deleted fw4-target 2.6G, gp/target 0.9G, rx-r4/r7 worktrees). Dispatch GE1 when disk ≥10G.
GE2 re-review Ready → merged 9a4c7e6; doc fix; GE3 brief amended (alt_screen). GE3 waits GE1; GE4 waits P3.
GE1 re-review Ready + marker-only rm (5d278db) → merged 1d1ca43; clippy ×2 ok, standalone ok. GE3 dispatched (ge3, base 1d1ca43). Pruner tightened (gpui 30, twenty2nd* 20, others 12, skip <4 min, every 90 s).
G7 follow-up 7f54ae8 merged. GE4 review Needs fixes (back-to-back sync frames stall wakeups — Important) → round 1. scroll_epoch required; GE3 told; GE6 brief amended.
GE4 re-review Ready → merged 1943838 (workspace 2229/0, clippy ×2 ok). GE3 review Ready → merged ae8ebae (term --features ghostty 263/0). GE5 brief amended (kitty off, held-screen cache, CELL_PX comment); GE9 sequencing note. Batch 3 (GE5/GE6/GE7) base ae8ebae.
WINDOWS SESSION (2026-12-07): GE5/GE6/GE7 dispatched from Windows (owner option 3: written + cross-checked here, verified on the Mac). Base = gpui-port. Rules: ../mac-from-windows.md + ../2026-12-07-rex-adopt/dispatch-rules.md.
GE5 review Needs fixes (corpus tab cells, stale held screen, count pairing, clone, kitty RIS/alt, docs) → round 1 d891567 → re-review Ready → merged e46958e. NOT verified: Ghostty gate owed on the Mac. Merge note for GE6: join write paths (GE6 write_counted/write_split/write_piece, GE5 SyncStart cut before final 'h', one hold_begins = render::remember + count.held), move GE5 vt_write extras (kitty reapply, on_alt). Minors left: capture per hold start cost; kitty after RIS in same piece; alt screen pre-alloc ~400 KB.
