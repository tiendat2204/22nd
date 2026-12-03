# Track S report: `twenty2nd-accounts` skeleton, model types, layout (Task S1)

Status: DONE
Branch: `m3/s` (worktree `/Users/admin/WebstormProjects/22nd-m3s`), from `m1-m2` at `2af6429`.
Commit: `7b3d498 feat(accounts): crate contract, model types and layout` (not pushed).

## What was done
- RED: `crates/accounts/tests/model.rs` written first; failed to compile (unresolved imports).
- GREEN: `model.rs`, `layout.rs`, `lib.rs`, 8 stub modules; root `Cargo.toml` `members` += `crates/accounts`; `Cargo.lock` gains only the `twenty2nd-accounts` entry (no new third-party package).
- Verification: `cargo fmt --check` clean; `cargo clippy --workspace --all-targets -- -D warnings` clean; `cargo test --workspace` 93 passed, 0 failed (5 new in `--test model`: `account_id_rules`, `account_serde_round_trip`, `tool_constants`, `layout_paths`, `layout_keeps_root_verbatim`).

## Contract summary (crate `twenty2nd-accounts`, lib `twenty2nd_accounts`)

`crates/accounts/Cargo.toml`: deps `serde = { version = "1.0", features = ["derive"] }`, `serde_json = "1.0"`; dev `tempfile = "3.27"`, `twenty2nd-term = { path = "../term" }` (gives `Session`, `CommandSpec`, `Size`, `Screen`, `Cell` for W2/F2 PTY tests). `[lints] workspace = true` (workspace allows unused deps). License MIT. No other deps: P/L/W/X/F must use std only (`std::os::unix::fs::{PermissionsExt, symlink}`, `std::process`, threads).

`crates/accounts/src/lib.rs` (frozen until F1 adds `pub use home::{AccountsHome, ShellEnv, RemoveOutcome};`):
`pub mod {home, layout, link, mcp, model, runner, shim, status, store, zsh};` `pub use layout::{Layout, SharedDirs}; pub use model::*;`

`crates/accounts/src/model.rs` (all `Debug, Clone, PartialEq, Eq`):
- `enum Tool { Claude, Codex }` + `Copy, Hash, Serialize, Deserialize`, serde lowercase. `Tool::ALL: [Tool; 2]`; `name()` `claude|codex`; `config_env()` `CLAUDE_CONFIG_DIR|CODEX_HOME`; `override_env()` `TWENTY2ND_CLAUDE_ACCOUNT|TWENTY2ND_CODEX_ACCOUNT`; `auth_env_unset()` Claude `[ANTHROPIC_API_KEY, ANTHROPIC_AUTH_TOKEN, CLAUDE_CODE_OAUTH_TOKEN]`, Codex `[]`; `login_args()` `[auth,login]|[login]`; `logout_args()` `[auth,logout]|[logout]`; `status_args()` `[auth,status,--json]|[login,status]`; `shared_display()` `~/.claude|~/.codex`. All return `&'static str` / `&'static [&'static str]`.
- `struct AccountId(String)` + `Hash, PartialOrd, Ord, Serialize, Deserialize` (`try_from = "String", into = "String"`, so invalid ids fail deserialization). `AccountId::parse(&str) -> Result<AccountId, AccountError>` (1..=32 chars `[a-z0-9-]`, first not `-`; error `InvalidId(input)`), `as_str()`. Extras: `AccountId::MAX_LEN = 32`, `impl Display` (prints the id), `TryFrom<String>`, `From<AccountId> for String`.
- `struct Account { pub id: AccountId, pub tool: Tool, pub label: String, pub created_unix: u64 }` + serde.
- `enum Selection { System, Account(AccountId) }` (no serde, no Default).
- `enum AccountStatus { Unknown, Checking, SignedOut, SignedIn { email: Option<String>, org: Option<String>, plan: Option<String> } }` (no serde, no Default).
- `enum AccountError { InvalidId(String), InvalidLabel(&'static str), NotFound(AccountId), UnsafePath(PathBuf), Io(String), Command(String) }` + `Display`, `std::error::Error`, `From<std::io::Error>` (→ `Io(e.to_string())`).

`crates/accounts/src/layout.rs`:
- `struct Layout { pub root: PathBuf }` (`Debug, Clone, PartialEq, Eq`; root never canonicalized). Extra `Layout::new(root)`. Methods (all `-> PathBuf`): `accounts_dir()` `<root>/accounts`; `registry_file()` `accounts/accounts.json`; `selected_file(tool)` `accounts/selected-<tool>`; `tool_dir(tool)` `accounts/<tool>`; `account_dir(tool, &AccountId)` `accounts/<tool>/<id>`; `bin_dir()` `bin`; `shim(tool)` `bin/<tool>`; `zsh_dir()` `shell/zsh`.
- `struct SharedDirs { pub claude, pub codex, pub claude_json: PathBuf }`; `SharedDirs::from_home(&Path)` → `~/.claude`, `~/.codex`, `~/.claude.json`; `dir(&self, Tool) -> &Path`.

Stubs (one `//!` line naming the owner, empty): `store.rs` (P), `link.rs`, `mcp.rs` (L), `shim.rs`, `zsh.rs` (W), `runner.rs`, `status.rs` (X), `home.rs` (F). `crates/accounts/tests/common/mod.rs` is NOT created (W1 owns it).

## Deviations
None from the plan's names/signatures. Additive only: `AccountId::MAX_LEN`, `impl Display for AccountId`, `Layout::new`. Test `account_id_rules` additionally covers `0x` (ok) and `../x` (Err).
