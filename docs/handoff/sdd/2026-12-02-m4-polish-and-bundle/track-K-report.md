# Track K report (K1, K2): DONE
Worktree /Users/admin/WebstormProjects/22nd-m4-k, branch m4-k. Commits: c78872a (K1), 0ae52f0 (K2). Not pushed.
Outputs: crates/app/assets/icon/22nd.icns, 22nd-256.png; scripts/icon/{make-icon.swift,make-icon.sh}; scripts/tests/icon-test.sh (all PASS; make-icon.sh --check OK).
Preview strip (1024 master, 128, 32, 16 on dark/light, zoomed 16/32): /Users/admin/WebstormProjects/22nd/.superpowers/sdd/2026-12-02-m4-polish-and-bundle/track-K-preview-strip.png
Notes:
- Master is byte-identical to docs/design/m4/icon-a.png (test compares generator output; iconutil re-encodes PNGs so round trip is not byte-equal). This forced DeviceRGB colour space (as in the mockup) rather than explicit sRGB.
- Small variant: body inset 1 px (16) / 2 px (32), radius scaled, no shadow; "22" 11x7 cells, 1 px / 2 px cells, origin floored to cell grid. 16 px: 28 FG pixels; 32 px: 112, even runs. Viewed zoomed: legible.
- Finder list / Dock check by owner not done (needs B1); commit body says pending.
- Test pixel reader matches colours by threshold (PNG colour management shifts values by ~1).
