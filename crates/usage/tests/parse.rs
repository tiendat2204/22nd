//! Pure parsers: Keychain service name, Anthropic usage JSON, Codex rate limits, timestamps.

use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde_json::json;
use std::path::Path;

use twenty2nd_usage::claude::{claude_config_dir, keychain_service, parse_claude_usage};
use twenty2nd_usage::codex::parse_codex_rate_limits;
use twenty2nd_usage::service::windows_fetch;
use twenty2nd_usage::time::parse_timestamp;
use twenty2nd_usage::Window;
use twenty2nd_usage::{AccountId, AccountRef, Tool, UsageStatus, UsageTarget, WINDOWS_PENDING};

fn at(secs: u64) -> Option<SystemTime> {
    Some(UNIX_EPOCH + Duration::from_secs(secs))
}

#[test]
fn keychain_service_names() {
    assert_eq!(keychain_service(None), "Claude Code-credentials");
    // sha256("abc") = ba7816bf...
    assert_eq!(
        keychain_service(Some("abc")),
        "Claude Code-credentials-ba7816bf"
    );
    // sha256("") = e3b0c442...
    assert_eq!(
        keychain_service(Some("")),
        "Claude Code-credentials-e3b0c442"
    );
    // Path used verbatim (no canonicalisation, no trailing-slash fixups).
    let a = keychain_service(Some("/r/accounts/claude/a"));
    let b = keychain_service(Some("/r/accounts/claude/a/"));
    assert_ne!(a, b);
    assert_eq!(a.len(), "Claude Code-credentials-".len() + 8);
}

#[test]
fn config_dir_string_matches_the_shim_export() {
    let a = AccountId::parse("a").unwrap();
    // The shim does `dir=$root/accounts/claude/$id` with root baked in verbatim (lossy).
    assert_eq!(
        claude_config_dir(Path::new("/r"), &a),
        "/r/accounts/claude/a"
    );
    assert_eq!(
        claude_config_dir(Path::new("/r/"), &a),
        "/r//accounts/claude/a"
    );
    assert_eq!(
        claude_config_dir(Path::new("/Users/x/Library/Application Support/22nd"), &a),
        "/Users/x/Library/Application Support/22nd/accounts/claude/a"
    );
}

#[test]
fn sha256_long_input_matches_known_vector() {
    // sha256("abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq") = 248d6a61...
    assert_eq!(
        keychain_service(Some(
            "abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq"
        )),
        "Claude Code-credentials-248d6a61"
    );
    // 1000 x 'a' crosses many blocks; sha256 = 41edece4...
    let long = "a".repeat(1000);
    assert_eq!(
        keychain_service(Some(&long)),
        "Claude Code-credentials-41edece4"
    );
}

#[test]
fn timestamps() {
    assert_eq!(parse_timestamp(&json!(1_700_000_000)), at(1_700_000_000));
    assert_eq!(
        parse_timestamp(&json!(1_700_000_000_000u64)),
        at(1_700_000_000)
    );
    assert_eq!(parse_timestamp(&json!(1_700_000_000.5)), at(1_700_000_000));
    assert_eq!(parse_timestamp(&json!("1700000000")), at(1_700_000_000));
    assert_eq!(
        parse_timestamp(&json!("2023-11-14T22:13:20Z")),
        at(1_700_000_000)
    );
    assert_eq!(
        parse_timestamp(&json!("2023-11-14T22:13:20.943648+00:00")),
        at(1_700_000_000)
    );
    assert_eq!(
        parse_timestamp(&json!("2023-11-15T00:13:20+02:00")),
        at(1_700_000_000)
    );
    assert_eq!(
        parse_timestamp(&json!("2024-02-29T00:00:00Z")),
        at(1_709_164_800)
    );
    for bad in [
        json!(null),
        json!(-5),
        json!("soon"),
        json!("2023-13-01T00:00:00Z"),
        json!("2023-11-14T25:00:00Z"),
        json!("2023-11-14"),
        json!(""),
        json!(true),
        json!({}),
        json!(f64::MAX),
    ] {
        assert_eq!(parse_timestamp(&bad), None, "{bad}");
    }
}

#[test]
fn claude_usage_full_response() {
    let body = json!({
        "five_hour": {"utilization": 36.4, "resets_at": "2023-11-14T22:13:20Z"},
        "seven_day": {"utilization": 60.0, "resets_at": 1_700_100_000},
        "seven_day_opus": null,
        "limits": [
            {"kind": "weekly_scoped", "percent": 0, "resets_at": "2023-11-14T22:13:20Z",
             "scope": {"model": {"display_name": "Fable"}}},
            {"kind": "weekly_scoped", "percent": "x", "scope": {"model": {"display_name": "Bad"}}},
            {"kind": "other", "percent": 5, "scope": {"model": {"display_name": "Nope"}}}
        ],
        "extra_usage": {"is_enabled": false}
    });
    let w = parse_claude_usage(body.to_string().as_bytes()).expect("parses");
    assert_eq!(
        w,
        vec![
            Window {
                label: "5h".into(),
                used_pct: 36,
                resets_at: at(1_700_000_000)
            },
            Window {
                label: "week".into(),
                used_pct: 60,
                resets_at: at(1_700_100_000)
            },
            Window {
                label: "Fable".into(),
                used_pct: 0,
                resets_at: at(1_700_000_000)
            },
        ]
    );
}

#[test]
fn claude_usage_clamps_and_accepts_used_percentage() {
    let body = json!({
        "five_hour": {"used_percentage": 140.0, "resets_at": null},
        "seven_day": {"utilization": -3}
    });
    let w = parse_claude_usage(body.to_string().as_bytes()).expect("parses");
    assert_eq!(w[0].used_pct, 100);
    assert_eq!(w[0].resets_at, None);
    assert_eq!(w[1].used_pct, 0);
}

#[test]
fn claude_usage_malformed_is_err_never_panics() {
    for body in [
        "",
        "null",
        "[]",
        "{}",
        "not json",
        "{\"five_hour\": 3}",
        "{\"five_hour\": {\"utilization\": \"36\"}}",
        "{\"five_hour\": null, \"seven_day\": null}",
        "{\"limits\": 7}",
        "{\"error\": {\"message\": \"nope\"}}",
        "\u{0}\u{1}\u{2}",
    ] {
        assert!(parse_claude_usage(body.as_bytes()).is_err(), "{body:?}");
    }
}

#[test]
fn codex_rate_limits() {
    let result = json!({
        "rateLimits": {
            "primary": {"usedPercent": 4, "windowDurationMins": 300, "resetsAt": 1_700_000_000},
            "secondary": {"usedPercent": 35.2, "windowDurationMins": 10080, "resetsAt": 1_700_500_000},
            "planType": "plus"
        }
    });
    assert_eq!(
        parse_codex_rate_limits(&result).expect("parses"),
        vec![
            Window {
                label: "5h".into(),
                used_pct: 4,
                resets_at: at(1_700_000_000)
            },
            Window {
                label: "week".into(),
                used_pct: 35,
                resets_at: at(1_700_500_000)
            },
        ]
    );
}

#[test]
fn codex_rate_limits_default_windows_and_odd_durations() {
    let result = json!({"rateLimits": {
        "primary": {"usedPercent": 10},
        "secondary": null
    }});
    let w = parse_codex_rate_limits(&result).expect("parses");
    assert_eq!(
        w,
        vec![Window {
            label: "5h".into(),
            used_pct: 10,
            resets_at: None
        }]
    );

    let result = json!({"rateLimits": {
        "primary": {"usedPercent": 1, "windowDurationMins": 43200},
        "secondary": {"usedPercent": 2, "windowDurationMins": 120}
    }});
    let labels: Vec<_> = parse_codex_rate_limits(&result)
        .expect("parses")
        .into_iter()
        .map(|w| w.label)
        .collect();
    assert_eq!(labels, vec!["month", "2h"]);
}

#[test]
fn codex_rate_limits_malformed_is_err() {
    for v in [
        json!(null),
        json!({}),
        json!({"rateLimits": null}),
        json!({"rateLimits": {"primary": null, "secondary": null}}),
        json!({"rateLimits": {"primary": {"usedPercent": "4"}}}),
        json!({"rateLimits": []}),
    ] {
        assert!(parse_codex_rate_limits(&v).is_err(), "{v}");
    }
}

#[test]
fn windows_fetch_is_unknown_pending() {
    for tool in [Tool::Claude, Tool::Codex] {
        let target = UsageTarget {
            tool,
            account: AccountRef::System,
        };
        let r = windows_fetch(&target);
        assert_eq!(r.status, UsageStatus::Unknown(WINDOWS_PENDING.to_owned()));
        assert!(r.windows.is_empty());
        assert_eq!(r.target(), target);
    }
    assert_eq!(WINDOWS_PENDING, "not on Windows yet");
}
