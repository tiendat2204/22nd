# Owner decisions C3 / osc_notify / kitty (2026-12-07)
Owner: 'phân tích và làm' on the three pending decisions. Controller analysis:
- C3 keep: a stale notification click falls back to selecting the worktree, like a sidebar click; a worktree with no tabs gets a shell as a sidebar click does. Only reachable when the user closed every tab there. → D2: pin with a gpui test + doc comment.
- osc_notify default → All (Rex parity). OSC 9/777 are explicit 'notify me' requests; gated by Features::osc_notices (egui unaffected); suppressed for the focused session in a focused window; rate-limited; per-agent toggles still apply. → D1.
- Kitty keyboard: NOT now. Needs engine flag stacks on both engines, a CSI ? u reply, keyboard flags reaching the client (protocol change) or daemon-side encoding (libghostty key encoder), egui kept off, and every key path (release events, alternates) re-tested in Claude Code / neovim / fish 4. Nothing can run on Windows; shipping it blind with Ghostty as the new default is too risky. Current state (unannounced on both engines) is consistent: apps use legacy keys. Revisit after the Mac verification as its own design + plan.
Dispatched D1 (rx-d1), D2 (rx-d2) off gpui-port 4ecc7bb.
OWNER 'stoptask': D1 and D2 stopped mid-work (D1 had a red test, not committed). Nothing merged; gpui-port 4ecc7bb untouched. Worktrees rx-d1/rx-d2 left with uncommitted edits.
OWNER 'continue': D1, D2 resumed.
D2 review Ready (minors: doc overclaim when already selected; hard-coded epoch) → fix round 1 cb2797b controller-checked → merged 0c63908.
D1 review Ready (I1 KNOWN-GAPS stale hand check + decide list → controller fixed; M2 per-agent switch vs current kind → G43; M1 no migration noted) → merged dff99f1. Docs: KNOWN-GAPS 'Owner decisions' (C3, osc_notify, kitty), G43; handoff updated.
