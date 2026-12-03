# SDD ledger — plan: docs/superpowers/plans/2026-12-02-m3-accounts.md

Runs alongside M1/M2 ledger. Tracks per plan graph: S → {P,L,W,X} → F; U after M1/M2 D + P; I last.
Ruling R1: same per-track execution as M1/M2 (one implementer + one reviewer per track), separate worktrees.

## Progress
S: complete (7b3d498, review Approved). Minor: AccountId accepts reserved "system" (P should reject on load/select); AccountError::Io(String) loses kind; AccountStatus Debug prints email.
P: done m3/p 7fd75ee bff51b3 (18 tests; "system" id dropped on load, rejected on select). Review queued.
X: done m3/x e5c8f10 (7 tests). Review queued.
L: done m3/l e3f9b39 048f871 (20 tests). relink callers must pass only SyncReport::diverged names. Review queued.
W: done m3/w 1c45253 0c2d1aa (18 tests). Review dispatched with P, X, L.
Review P: Approved. X: Approved. L: Needs fixes (relink lacks private-name guard — security). W: Approved w/ system-id inconsistency. Fix round (L+W) dispatched to L agent.
Minors deferred: P lenient per-entry load + dedupe, accounts/ mode tighten; X codex non-1 exit → Unknown, killpg on timeout, bounded read, AccountStatus Debug email; L mcp sync race with running claude, mcpServers removal semantics; W root normalization (trailing slash → Keychain hash), tmp file create_new, nested system mode env.
Note for F/I: call status/sign_out via shim path + login-shell PATH; never canonicalize Layout.root; never log AccountStatus/mcpServers.
L fix daca92e (relink(tool,...) refuses private names). W fix 1487a66 (system id = real binary; symlinked account dir refused). Re-review L+W pending (send to C+E re-reviewer when free).
Merged S,P,X,L,W into m3-merge (worktree 22nd-m3s): 71 accounts tests pass. Next: Track F on m3-merge after L/W re-review.
L: complete (re-review clean). W: complete (re-review clean). m3-merge already contains daca92e + 1487a66. Track F dispatched on m3-merge (worktree 22nd-m3s).
F: done m3-merge 8bf305e 081ee07 (home 9, acceptance 3). Review dispatched.
F review: Needs fixes (I1 add half state on post-save failure; I2 remove race; M3 orphaned creds if dir delete fails after registry save). Fix round 1 dispatched.
F: fix round 1/5 3b0644d — controller verified diff (rollback, re-check under lock, dir-before-registry). F complete. M3 core (S,P,X,L,W,F) done on m3-merge. Remaining: U (after M1/M2 D merged), I (after M1/M2 I).
Codex (F): R1 remove/add id-reuse race, R2 logout before parent-path validation (symlinked accounts/<tool>), R3 mcp sync through symlinked account dir when ~/.claude absent → accepted (cheap hardening), fix round 2 dispatched.
F: fix round 2 97b823f (lock held through sign-out; validate_account_path before logout/sync/select; shim refuses symlinked accounts parents). 90 crate tests. NOTE for U/I: account ops can block up to 15s during a remove → run AccountsHome calls off the UI thread.
Codex (F, 2nd pass): C1 case-insensitive private names, C2 relink path validation → accepted, fix round 3. Codex #3 interprocess lock → rejected (single process uses AccountsHome in M3; revisit with v2 CLI). Ruling R2: further F hardening findings go to final review, no more F fix rounds — diminishing returns — cost: some hardening deferred.
