//! Owned by Track X (account status and sign-out).

#[cfg(unix)]
use crate::runner::run_with_timeout;
#[cfg(unix)]
use crate::AccountError;
use crate::{AccountId, AccountStatus, Tool};
use serde::Deserialize;
use std::ffi::OsStr;
use std::path::Path;
use std::process::Command;
#[cfg(unix)]
use std::time::Duration;

#[derive(Deserialize)]
struct ClaudeStatus {
    #[serde(rename = "loggedIn")]
    logged_in: bool,
    email: Option<String>,
    #[serde(rename = "orgName")]
    org_name: Option<String>,
    #[serde(rename = "subscriptionType")]
    subscription_type: Option<String>,
}

/// Parses `claude auth status --json` stdout; only the four documented fields are read.
pub fn parse_claude_status(stdout: &[u8]) -> AccountStatus {
    match serde_json::from_slice::<ClaudeStatus>(stdout) {
        Ok(s) if s.logged_in => AccountStatus::SignedIn {
            email: s.email,
            org: s.org_name,
            plan: s.subscription_type,
        },
        Ok(_) => AccountStatus::SignedOut,
        Err(_) => AccountStatus::Unknown,
    }
}

/// Builds `program args...` with `PATH` and the account override env set.
pub fn tool_command(
    program: &Path,
    tool: Tool,
    id: &AccountId,
    path_env: &OsStr,
    args: &[&str],
) -> Command {
    let mut cmd = Command::new(program);
    cmd.args(args)
        .env("PATH", path_env)
        .env(tool.override_env(), id.as_str());
    cmd
}

#[cfg(unix)]
pub fn check_status(
    program: &Path,
    tool: Tool,
    id: &AccountId,
    path_env: &OsStr,
    timeout: Duration,
) -> AccountStatus {
    let cmd = tool_command(program, tool, id, path_env, tool.status_args());
    match run_with_timeout(cmd, timeout) {
        Err(_) => AccountStatus::Unknown,
        Ok(out) => match tool {
            Tool::Claude => parse_claude_status(&out.stdout),
            Tool::Codex => match out.code {
                Some(0) => AccountStatus::SignedIn {
                    email: None,
                    org: None,
                    plan: None,
                },
                // 1 is codex's "not logged in"; 127 (missing binary), the shim's account-dir
                // error and anything else say nothing about sign-in state.
                Some(1) => AccountStatus::SignedOut,
                Some(_) | None => AccountStatus::Unknown,
            },
        },
    }
}

#[cfg(unix)]
pub fn sign_out(
    program: &Path,
    tool: Tool,
    id: &AccountId,
    path_env: &OsStr,
    timeout: Duration,
) -> Result<(), AccountError> {
    let cmd = tool_command(program, tool, id, path_env, tool.logout_args());
    let out = run_with_timeout(cmd, timeout)?;
    if out.code == Some(0) {
        Ok(())
    } else {
        Err(AccountError::Command("sign-out failed".into()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_claude_status_cases() {
        let ok = br#"{"loggedIn":true,"email":"a@example.test","orgName":"O","subscriptionType":"max","authMethod":"claude.ai"}"#;
        assert_eq!(
            parse_claude_status(ok),
            AccountStatus::SignedIn {
                email: Some("a@example.test".into()),
                org: Some("O".into()),
                plan: Some("max".into())
            }
        );
        assert_eq!(
            parse_claude_status(br#"{"loggedIn":false}"#),
            AccountStatus::SignedOut
        );
        assert_eq!(parse_claude_status(b"not json"), AccountStatus::Unknown);
    }
}
