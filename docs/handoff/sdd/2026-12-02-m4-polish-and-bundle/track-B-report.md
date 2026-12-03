# Track B report (B1, B2)
Branch m4-b. Commits: f23d128 (B1), 9b0bb94 (B2).
Tests: scripts/tests/bundle-test.sh, 13 PASS (7 B1, 5 B2, plus no_install_without_flag). Never ran --install against /Applications (tests use --install-dir under mktemp).
Notes:
- bundle.sh already contained the signing/install code in the B1 commit (written in one pass); the B1 test file at that commit only covered B1 cases.
- Doto OFL is not in the repo yet: bundle.sh copies crates/ui/assets/fonts/OFL-Doto.txt if present, otherwise warns on stderr and skips. Test checks it only when the source exists. Plex OFL comes from crates/app/assets/fonts/OFL.txt.
- Icon missing -> exit 1 naming path (default crates/app/assets/icon/22nd.icns); tests use a sips-made fixture.
- no_sign test checks absence of Contents/_CodeSignature (copied /bin/echo is itself ad-hoc signed).
- Step 4 real run / open of target/bundle/22nd.app not done (no icon yet, daemon stub). Script sources ~/.cargo/env if cargo is not on PATH.
- ci.yml: appended step scripts/tests/bundle-test.sh.

## Fix round 1
Fixed verify redirect order (`>/dev/null 2>&1`), signing codesign calls now `|| die "codesign failed for <path>"`, installed copy re-verified after --install when signing is on. New tests stdout_is_only_bundle_path (signed and --no-sign) and missing_binary_fails; test run was red first. 15 PASS total. Nothing written to /Applications.
