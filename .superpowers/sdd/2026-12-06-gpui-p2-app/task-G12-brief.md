### Task G12: packaging, parity close-out, owner sign-off, daily-build switch (M)

**Files:**
- Modify:
  - `scripts/bundle.sh`: `--frontend egui|gpui`, default `egui` until sign-off. `gpui` builds through `crates/app-gpui/scripts/cargo.sh build --release`, installs `22nd-gpui` as `Contents/MacOS/22nd-gpui` with `CFBundleExecutable` `22nd-gpui`, and keeps the same bundle id, daemon, icon, licences and signing.
  - `scripts/tests/bundle-test.sh` (a gpui case)
  - `README.md` (build and run lines for the gpui build; known gaps)
- Create:
  - `docs/handoff/gpui-parity.md` (the parity table plus a result column)
  - `crates/app-gpui/KNOWN-GAPS.md`: VoiceOver / AX, Option-as-Meta (with spike 1's patch recipe), Windows; created in G3, completed here.

**Interfaces:**
- Consumes: everything.
- Produces:
  - A signed `target/bundle/22nd.app` running `22nd-gpui`.
  - The filled parity document.
  - After the owner signs off, the bundle default flips to `gpui`. This is a separate commit in this task, made only after the owner's written OK.
  - The egui `app` / `ui` crates stay, per decision 8: Windows needs them until Phase 3.

- [ ] **Step 1: Write the failing test:** `bundle-test.sh` case `gpui_bundle_runs_gpui_binary`. `CFBundleExecutable` == `22nd-gpui`, both binaries are present, and `codesign --verify --strict` passes.
- [ ] **Step 2: Run** `scripts/tests/bundle-test.sh`. Expected: FAIL.
- [ ] **Step 3: Implement** the bundle option and README.
- [ ] **Step 4: Run:**
  - `scripts/tests/bundle-test.sh` (PASS), the GPUI Gate and the Main Gate;
  - `scripts/bundle.sh --frontend gpui --no-sign` once to check the layout;
  - then fill `docs/handoff/gpui-parity.md`: T rows from the test runs (name → pass), H rows left for the owner.
- [ ] **Step 5: Owner hand check.** Every H row, live Telex (P14), physical drag (P29), Glass over white and black desktops (P40), notifications with 22nd in the background (P43), and a day of daily use. Record each result in the doc.
- [ ] **Step 6: Commit** `release: gpui bundle option and parity record`. After the owner's OK: `release: macOS daily build runs 22nd-gpui` (the default flip).

### Phase-2 check (controller, after G12)

- [ ] The GPUI Gate and the Main Gate on the integration branch.
- [ ] `scripts/measure-rss.sh --idle 60 --app gpui`: the budgets (decision 9).
- [ ] A whole-branch review (spec + quality) before merging to `main`.

---

