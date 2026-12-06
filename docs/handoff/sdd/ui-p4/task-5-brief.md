### Task 5: Update check core

**Files:**
- Create: `crates/app/src/update_check.rs`
- Modify: `crates/app/src/main.rs` (`mod` line only)
- Test: `update_check.rs` tests

**Interfaces:**
- Produces:
  - `#[derive(Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq, Eq)] pub enum UpdateChannel { #[default] Stable, Preview }`, serialised `"stable"`/`"preview"`.
  - `#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)] pub struct LastCheck { pub at_unix: u64, pub channel: UpdateChannel, pub latest_tag: String }`.
  - `pub const RUNNING: &str = env!("CARGO_PKG_VERSION");` `pub const DOWNLOAD_URL: &str = "https://tiendat.work/22nd";` `pub const DAY: u64 = 86_400;`
  - `pub fn endpoint(c: UpdateChannel) -> &'static str`:
    - Stable: `https://api.github.com/repos/tiendat2204/22nd/releases/latest`
    - Preview: `https://api.github.com/repos/tiendat2204/22nd/releases?per_page=10`
  - `pub struct Version { major: u64, minor: u64, patch: u64, pre: Option<String> }` with semver `Ord`: a pre-release sorts below its release; dot-separated identifiers compare numerically when both are numeric. `pub fn parse_tag(tag: &str) -> Option<Version>` takes an optional leading `v`/`V`, then `X.Y.Z`, an optional `-pre`, and drops `+build`.
  - `pub enum CheckError { Offline, RateLimited, NoRelease, BadReply }`, with `Display`:
    - "Offline or GitHub unreachable"
    - "GitHub rate limit reached, try again later"
    - "No release found"
    - "Unexpected reply from GitHub"
  - `pub fn latest_tag(c: UpdateChannel, body: &[u8]) -> Result<String, CheckError>`. Stable reads the object's `tag_name`. Preview reads the array and returns the highest `parse_tag` among entries with `draft != true`, skipping unparseable tags; an empty result → `NoRelease`.
  - `pub enum Outcome { UpToDate, Available(String) }`; `pub fn compare(latest: &str, running: &str) -> Result<Outcome, CheckError>` (`Available` only when strictly newer; an unparseable tag → `BadReply`).
  - `pub fn due(last: Option<&LastCheck>, c: UpdateChannel, now_unix: u64) -> bool`. True when `last` is `None`, the channel differs, `now < at` (clock moved back) or `now - at >= DAY`.
  - `pub enum LaunchAction { Check, Restore }`; `pub fn launch_action(auto: bool, last: Option<&LastCheck>, c: UpdateChannel, now_unix: u64) -> LaunchAction` returns `Check` iff `auto && due(..)`.
  - `pub struct HttpReply { pub status: u16, pub body: Vec<u8> }`; `pub trait ReleaseSource: Send + Sync + 'static { fn get(&self, url: &str) -> Result<HttpReply, CheckError>; }`.
  - `pub struct CurlSource { pub curl: PathBuf, pub proxy_env: twenty2nd_usage::claude::ProxyEnv }`.
    - `Default` curl: `/usr/bin/curl` on Mac, `<SystemRoot>\System32\curl.exe` on Windows.
    - `pub fn command(&self, url: &str) -> Command` gives args exactly `-q --silent --proto =https --max-time 15 --max-filesize 1048576 -H "Accept: application/vnd.github+json" --write-out "\n%{http_code}" <url>`, with `env_clear()` plus `PATH` (Mac `/usr/bin:/bin`; Windows `<SystemRoot>\System32` and `SystemRoot`) plus the `ProxyEnv` names only. Windows adds `CREATE_NO_WINDOW`.
    - `pub fn parse_curl_output(stdout: &[u8], exit_ok: bool) -> Result<HttpReply, CheckError>`: the last line is the status. A failed exit or status 0 → `Offline`; 403/429 → `RateLimited`; 404 → `NoRelease`; other non-200 → `BadReply`. Output is capped at 1 MB + 16 bytes.
  - `pub enum UpdateState { NotChecked, Checking, UpToDate { at_unix: u64 }, Available { tag: String, at_unix: u64 }, Failed { error: CheckError, at_unix: Option<u64> } }`.
  - `pub struct UpdateChecker`, with:
    - `new(source: Arc<dyn ReleaseSource>)`;
    - `restore(&self, last: Option<&LastCheck>)`, which compares `latest_tag` with `RUNNING`;
    - `check(&self, c: UpdateChannel, now_unix: u64, wake: impl Fn() + Send + 'static)`, a no-op while `Checking`, with one short-lived thread per check;
    - `state(&self) -> UpdateState`;
    - `update_available(&self) -> bool`;
    - `take_finished(&self) -> Option<LastCheck>`, which returns a value only after a successful check; failures never produce one.

- [ ] **Step 1: Write the failing tests** (fake `ReleaseSource` records URLs; no network).
  - `endpoints_are_the_spec_urls`.
  - `parse_tag_table`: `"v0.2.0"`, `"0.2.0"`, `"v1.2.3-beta.1"`, `"v1.2.3+build"` → `Some`; `"v1.2"`, `"release-1"` → `None`.
  - `version_order`: `0.1.0 < 0.1.1 < 0.2.0-beta.1 < 0.2.0-beta.2 < 0.2.0-beta.10 < 0.2.0-rc.1 < 0.2.0 < 1.0.0`.
  - `compare_newer_equal_older`: `("v0.2.0","0.1.0")` → `Available("v0.2.0")`; `"v0.1.0"` and `"v0.0.9"` → `UpToDate`; `"nightly"` → `BadReply`.
  - `stable_reads_tag_name`.
  - `preview_picks_highest_non_draft`: `[v0.3.0 draft, v0.2.0-rc.1 prerelease, v0.1.0]` → `"v0.2.0-rc.1"`.
  - `due_rule`: `None` → true; +86 399 s → false; +86 400 → true; other channel → true; `at` in the future → true.
  - `checker_reports_available_and_records_last_check`: tag `v9.9.9` → `Available`, `take_finished == Some(LastCheck{at, Stable, "v9.9.9"})`, URL is the Stable endpoint.
  - `failures_never_advance_last_check` (Review Focus 3): `Offline`, 403, 429, 404, 500 and body `<html>` → `Failed` with the matching error, and `take_finished() == None`.
  - `check_while_checking_is_a_no_op`: the source blocks on a barrier; it is called once.
  - `restore_shows_up_to_date_after_installing`: tag `v0.1.0` → `UpToDate`; `v9.9.9` → `Available`.
  - `launch_action_respects_auto_and_due`.
  - `curl_command_sends_nothing_extra`: the program is absolute; args equal the list above; no `-A`, `--user-agent`, `-d` or `Authorization`.
  - `curl_gets_a_clean_environment` (unix): a fake `curl` script dumps `env` → only `PATH` and the test's `HTTPS_PROXY`.
  - `parse_curl_output_maps_status_codes`.
- [ ] **Step 2: Run** `cargo test -p twenty2nd update_check::`. Expected: FAIL.
- [ ] **Step 3: Implement.** Use `serde_json::Value`, which is already a dependency.
- [ ] **Step 4: Run.** Expected: PASS. Windows clippy is clean.
- [ ] **Step 5: Commit** `update: GitHub release check over the system curl`.

