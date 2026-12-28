use aiusage_core::providers::{Parsed, antigravity, claude, codex, kiro, opencode};
use aiusage_core::{
    Amount, ProviderId, Slot, SnapshotDTO, Status, Trouble, TroubleSeverity, UsageWindow,
    WindowKind, discover, redact,
};
use std::fs;
use std::path::{Path, PathBuf};

fn fixture(name: &str) -> String {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/fixtures")
        .join(name);
    fs::read_to_string(path).unwrap()
}

fn ms(iso: &str) -> i64 {
    iso.parse::<jiff::Timestamp>().unwrap().as_millisecond()
}

fn now() -> i64 {
    ms("2026-12-28T10:45:34Z")
}

fn close(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-6
}

fn severity<T>(p: Parsed<T>) -> (Status, TroubleSeverity) {
    match p {
        Parsed::Failed(t) => (t.status, t.severity),
        _ => panic!("expected a failure"),
    }
}

#[test]
fn claude_golden_stream() {
    let Parsed::Ok(u) = claude::parse_stream(&fixture("claude_usage_stream.jsonl"), now()) else {
        panic!("not parsed");
    };
    assert_eq!(
        u.five_hour,
        Some(UsageWindow::new(7.0, Some(ms("2026-12-28T14:50:00Z"))))
    );
    assert_eq!(
        u.seven_day,
        Some(UsageWindow::new(28.0, Some(ms("2027-01-03T09:00:00Z"))))
    );
    assert_eq!(u.model_weekly, None);
    assert_eq!(u.extra_usage, None);
}

#[test]
fn claude_golden_text_matches_report() {
    let text = fixture("claude_usage_stream.jsonl");
    let without_report: String = text
        .lines()
        .map(|l| {
            let mut v: serde_json::Value = serde_json::from_str(l).unwrap();
            v.as_object_mut().unwrap().remove("usage_report");
            v.to_string()
        })
        .collect::<Vec<_>>()
        .join("\n");
    let Parsed::Ok(u) = claude::parse_stream(&without_report, now()) else {
        panic!("text not parsed");
    };
    assert_eq!(
        u.five_hour,
        Some(UsageWindow::new(7.0, Some(ms("2026-12-28T14:50:00Z"))))
    );
    assert_eq!(
        u.seven_day,
        Some(UsageWindow::new(28.0, Some(ms("2027-01-03T09:00:00Z"))))
    );
}

#[test]
fn claude_older_multiline_text() {
    let result = "Current session\n\u{2588}\u{2588} 12% used\nResets 1am (Asia/Seoul)\n\n\
                  Current week (all models)\n40% used\nResets Jan 3, 6pm (Asia/Seoul)\n\n\
                  Current week (Sonnet only)\n55% used\nResets Jan 3, 6pm (Asia/Seoul)";
    let line = serde_json::json!({"type": "result", "subtype": "success", "num_turns": 0, "usage": {"input_tokens": 0, "output_tokens": 0}, "result": result});
    let Parsed::Ok(u) = claude::parse_stream(&line.to_string(), now()) else {
        panic!("not parsed");
    };
    assert_eq!(
        u.five_hour,
        Some(UsageWindow::new(12.0, Some(ms("2026-12-28T16:00:00Z"))))
    );
    assert_eq!(
        u.seven_day,
        Some(UsageWindow::new(40.0, Some(ms("2027-01-03T09:00:00Z"))))
    );
    let scoped = u.model_weekly.unwrap();
    assert_eq!(scoped.label.as_deref(), Some("Sonnet"));
    assert_eq!(scoped.used_percent, 55.0);
}

#[test]
fn claude_reset_phrases() {
    let at = |phrase: &str, now: &str| claude::parse_reset_phrase(phrase, ms(now));
    assert_eq!(
        at("Dec 28, 11:50pm (Asia/Seoul)", "2026-12-28T10:45:34Z"),
        Some(ms("2026-12-28T14:50:00Z"))
    );
    assert_eq!(
        at("Jan 3, 2027, 6pm (Asia/Seoul)", "2026-12-28T10:45:34Z"),
        Some(ms("2027-01-03T09:00:00Z"))
    );
    assert_eq!(
        at("11:50pm (Asia/Seoul)", "2026-12-28T10:45:34Z"),
        Some(ms("2026-12-28T14:50:00Z"))
    );
    assert_eq!(
        at("6pm (Asia/Seoul)", "2026-12-28T05:00:00Z"),
        Some(ms("2026-12-28T09:00:00Z"))
    );
    assert_eq!(
        at("12am (Asia/Seoul)", "2026-12-28T10:45:34Z"),
        Some(ms("2026-12-28T15:00:00Z"))
    );
    assert_eq!(
        at("4am (Asia/Seoul)", "2026-12-28T15:30:00Z"),
        Some(ms("2026-12-28T19:00:00Z"))
    );
    assert_eq!(
        at("Jan 3, 6pm (Asia/Seoul)", "2026-12-31T14:00:00Z"),
        Some(ms("2027-01-03T09:00:00Z"))
    );
    assert_eq!(
        at("Dec 31, 11:50pm (Asia/Seoul)", "2026-12-31T15:30:00Z"),
        Some(ms("2026-12-31T14:50:00Z"))
    );
    assert_eq!(
        at("Jan 1, 9am (UTC)", "2026-12-30T12:00:00Z"),
        Some(ms("2027-01-01T09:00:00Z"))
    );
    assert_eq!(
        at(
            "Dec 30 at 5:05pm (America/New_York)",
            "2026-12-28T10:45:34Z"
        ),
        Some(ms("2026-12-30T22:05:00Z"))
    );
    assert_eq!(at("soon", "2026-12-28T10:45:34Z"), None);
}

#[test]
fn claude_scoped_and_extra_usage_report() {
    let line = serde_json::json!({"type": "assistant", "usage_report": {"rate_limits": {
        "limits": [
            {"kind": "session", "percent": 20, "resets_at": "2026-12-28T12:00:00Z"},
            {"kind": "weekly_scoped", "percent": 45, "scope": "Opus only", "resets_at": "2027-01-01T00:00:00Z"},
            {"kind": "weekly_scoped", "percent": 82, "scope": {"model_name": "Sonnet models"}, "resets_at": "2027-01-01T00:00:00Z"},
            {"kind": "weekly_scoped", "percent": 99, "is_active": false}
        ],
        "extra_usage": {"is_enabled": true, "used_credits": 1500, "monthly_limit": 1000}
    }}});
    let Parsed::Ok(u) = claude::parse_stream(&line.to_string(), now()) else {
        panic!("not parsed");
    };
    let scoped = u.model_weekly.unwrap();
    assert_eq!(
        (scoped.used_percent, scoped.label.as_deref()),
        (82.0, Some("Sonnet"))
    );
    assert_eq!(u.extra_usage.unwrap().used_percent, 100.0);
    assert_eq!(u.seven_day, None);
}

#[test]
fn claude_status_line_cache() {
    let now = now();
    let s = now / 1000;
    let text = format!(
        r#"{{"session_id":"x","cwd":"/secret/project","transcript_path":"/secret/t.jsonl","model":{{"display_name":"Opus"}},
            "rate_limits":{{"five_hour":{{"used_percentage":23.5,"resets_at":{}}},"seven_day":{{"used_percentage":41,"resets_at":{}}}}}}}"#,
        s + 3600,
        s + 86_400
    );
    let (u, at) = claude::parse_status_line(&text, Some(now - 1_000), now).unwrap();
    assert_eq!(at, now - 1_000);
    assert_eq!(
        u.five_hour,
        Some(UsageWindow::new(23.5, Some(now + 3_600_000)))
    );
    assert_eq!(
        u.seven_day,
        Some(UsageWindow::new(41.0, Some(now + 86_400_000)))
    );
    assert!(u.model_weekly.is_none() && u.extra_usage.is_none());

    let millis = format!(
        r#"{{"observedAt":{},"rate_limits":{{"five_hour":{{"usedPercent":5,"resetsAt":{}}}}}}}"#,
        now - 30_000,
        now + 60_000
    );
    let (u, at) = claude::parse_status_line(&millis, None, now).unwrap();
    assert_eq!(at, now - 30_000);
    assert_eq!(u.five_hour, Some(UsageWindow::new(5.0, Some(now + 60_000))));
    assert!(u.seven_day.is_none());
    let seconds = format!(
        r#"{{"observed_at":{},"rate_limits":{{"seven_day":{{"used_percentage":9}}}}}}"#,
        s - 10
    );
    let (u, at) = claude::parse_status_line(&seconds, Some(0), now).unwrap();
    assert_eq!(at, (s - 10) * 1000);
    assert_eq!(u.seven_day, Some(UsageWindow::new(9.0, None)));

    let fresh = |text: &str, mtime: Option<i64>| claude::parse_status_line(text, mtime, now);
    let limits = format!(
        r#"{{"rate_limits":{{"five_hour":{{"used_percentage":10,"resets_at":{}}}}}}}"#,
        s + 600
    );
    assert!(fresh(&limits, Some(now - 5 * 60_000)).is_some());
    assert!(fresh(&limits, Some(now - 5 * 60_000 - 1)).is_none());
    assert!(fresh(&limits, Some(now + 60_000)).is_some());
    assert!(fresh(&limits, Some(now + 60_001)).is_none());
    assert!(fresh(&limits, None).is_none());
    let expired = format!(
        r#"{{"rate_limits":{{"five_hour":{{"used_percentage":10,"resets_at":{}}}}}}}"#,
        s - 1
    );
    assert!(fresh(&expired, Some(now)).is_none());
    for bad in [
        "{ broken",
        "[]",
        r#"{"rate_limits":null}"#,
        r#"{"rate_limits":{}}"#,
        r#"{"rate_limits":{"five_hour":{"used_percentage":140}}}"#,
        r#"{"rate_limits":{"five_hour":{"used_percentage":"12"}}}"#,
        r#"{"usage":{"five_hour":{"used_percentage":12}}}"#,
    ] {
        assert!(fresh(bad, Some(now)).is_none(), "{bad}");
    }
}

#[test]
fn claude_model_reply_and_sign_in() {
    let turns = r#"{"type":"result","num_turns":1,"result":"ok","usage":{"input_tokens":0,"output_tokens":0}}"#;
    assert_eq!(claude::parse_stream(turns, now()), Parsed::ModelSuspected);
    let tokens = r#"{"type":"result","num_turns":0,"result":"Current session: 1% used","usage":{"input_tokens":900,"output_tokens":2}}"#;
    assert_eq!(claude::parse_stream(tokens, now()), Parsed::ModelSuspected);
    let report_with_tokens = format!(
        "{}\n{}",
        fixture("claude_usage_stream.jsonl").lines().next().unwrap(),
        tokens
    );
    assert_eq!(
        claude::parse_stream(&report_with_tokens, now()),
        Parsed::ModelSuspected
    );
    let signed_out = r#"{"type":"result","is_error":true,"num_turns":0,"result":"Not logged in - Please run /login"}"#;
    assert_eq!(
        severity(claude::parse_stream(signed_out, now())),
        (Status::Setup, TroubleSeverity::Auth)
    );
    assert_eq!(
        severity(claude::parse_stream("garbage", now())),
        (Status::Error, TroubleSeverity::Transient)
    );
}

#[test]
fn codex_golden_app_server() {
    let limits = codex::parse_app_server(&fixture("codex_app_server.jsonl")).unwrap();
    assert_eq!(
        limits.five_hour,
        Some(UsageWindow::new(71.0, Some(1_798_470_883_000)))
    );
    assert_eq!(
        limits.seven_day,
        Some(UsageWindow::new(41.0, Some(1_799_021_576_000)))
    );
}

#[test]
fn codex_golden_rollout() {
    let (limits, at) = codex::parse_rollout(&fixture("codex_rollout.jsonl")).unwrap();
    assert_eq!(
        limits.five_hour,
        Some(UsageWindow::new(71.0, Some(1_798_470_883_000)))
    );
    assert_eq!(
        limits.seven_day,
        Some(UsageWindow::new(41.0, Some(1_799_021_576_000)))
    );
    assert_eq!(at, Some(ms("2026-12-28T10:42:30.148Z")));
}

#[test]
fn codex_older_and_error_forms() {
    let weekly_only = serde_json::json!({"rateLimits": {"primary": {"usedPercent": 30, "windowDurationMins": 10080, "resetsAt": 60}, "secondary": null}});
    let limits = codex::map_rate_limits(&weekly_only).unwrap();
    assert_eq!(
        (limits.five_hour, limits.seven_day),
        (None, Some(UsageWindow::new(30.0, Some(60_000))))
    );
    let by_id = serde_json::json!({"rateLimits": {"primary": {"usedPercent": 99, "windowDurationMins": 300}}, "rateLimitsByLimitId": {"codex": {"primary": {"usedPercent": 7, "windowDurationMins": 300}}}});
    assert_eq!(
        codex::map_rate_limits(&by_id)
            .unwrap()
            .five_hour
            .unwrap()
            .used_percent,
        7.0
    );

    let line = |pct: f64, id: &str| {
        format!(
            r#"{{"timestamp":"2026-11-16T11:59:00Z","payload":{{"rate_limits":{{"limit_id":{id},"primary":{{"used_percent":{pct},"window_minutes":300,"resets_at":10}}}}}}}}"#
        )
    };
    let text = format!(
        "{{\"partial\n{}\n{}\n{}\n",
        line(10.0, "null"),
        line(40.0, "\"codex\""),
        line(99.0, "\"other\"")
    );
    assert_eq!(
        codex::parse_rollout(&text)
            .unwrap()
            .0
            .five_hour
            .unwrap()
            .used_percent,
        40.0
    );

    let signed_out =
        "{\"id\":1,\"result\":{}}\n{\"id\":2,\"error\":{\"message\":\"not logged in\"}}";
    let t = codex::parse_app_server(signed_out).unwrap_err();
    assert_eq!(
        (t.severity, t.message.as_str()),
        (TroubleSeverity::Auth, "codex app-server: not logged in")
    );
    for m in [
        "codex account authentication required to read rate limits",
        "401 Unauthorized",
        "Your access token has expired",
    ] {
        assert!(codex::is_auth_error(m), "{m}");
    }
    for m in [
        "codex app-server timed out",
        "no rate limits reported",
        "error sending request, id 24010",
    ] {
        assert!(!codex::is_auth_error(m), "{m}");
    }
}

#[test]
fn codex_reads_only_recent_rollouts() {
    let root = std::env::temp_dir().join(format!("aiusage-rollouts-{}", std::process::id()));
    let day = |d: &str| root.join("2026").join("12").join(d);
    let rollout = |pct: u32, ts: &str| {
        format!(
            r#"{{"timestamp":"{ts}","type":"event_msg","payload":{{"type":"token_count","rate_limits":{{"limit_id":"codex","primary":{{"used_percent":{pct},"window_minutes":300,"resets_at":1798470883}}}}}}}}"#
        )
    };
    for (d, name, pct, ts) in [
        ("20", "rollout-a.jsonl", 5, "2026-12-20T00:00:00Z"),
        ("27", "rollout-b.jsonl", 60, "2026-12-28T10:40:00Z"),
        ("28", "rollout-c.jsonl", 20, "2026-12-28T09:00:00Z"),
        ("28", "rollout-d.jsonl", 30, "2026-12-28T08:00:00Z"),
        ("28", "rollout-e.jsonl", 31, "2026-12-28T07:00:00Z"),
        ("28", "rollout-f.jsonl", 32, "2026-12-28T06:00:00Z"),
    ] {
        fs::create_dir_all(day(d)).unwrap();
        fs::write(day(d).join(name), rollout(pct, ts) + "\n").unwrap();
    }
    let latest = codex::latest_rollout(&root);
    fs::remove_dir_all(&root).unwrap();
    let (limits, at) = latest.unwrap();
    assert_eq!(
        at,
        ms("2026-12-28T09:00:00Z"),
        "the four newest files are on the 28th"
    );
    assert_eq!(limits.five_hour.unwrap().used_percent, 20.0);
}

#[test]
fn antigravity_golden_groups() {
    let Parsed::Ok(slots) = antigravity::parse_usage(&fixture("antigravity_usage.json"), now())
    else {
        panic!("not parsed");
    };
    let names: Vec<&str> = slots.iter().map(|s| s.group.as_str()).collect();
    assert_eq!(names, ["Gemini Models", "Claude and GPT models"]);
    let gemini = &slots[0];
    let five = gemini.five_hour.as_ref().unwrap();
    assert!(close(five.used_percent, (1.0 - 0.9834230542182922) * 100.0));
    assert_eq!(five.resets_at, Some(ms("2026-12-28T14:43:53Z")));
    let week = gemini.seven_day.as_ref().unwrap();
    assert!(close(week.used_percent, (1.0 - 0.5770583748817444) * 100.0));
    assert_eq!(week.resets_at, Some(ms("2027-01-02T23:05:33Z")));
    let other = &slots[1];
    assert_eq!(other.five_hour, Some(UsageWindow::new(0.0, None)));
    let week = other.seven_day.as_ref().unwrap();
    assert!(close(week.used_percent, (1.0 - 0.7886989712715149) * 100.0));
    assert_eq!(week.resets_at, Some(ms("2026-12-29T14:05:06Z")));
}

#[test]
fn antigravity_older_forms_and_errors() {
    let direct = r#"{"groups":[{"name":"Gemini Models","buckets":[
        {"window":"5h","remainingFraction":0.4,"resetTime":"1970-01-01T00:00:00Z"},
        {"window":"weekly","remaining_fraction":0.75,"reset_time":"0001-01-01T00:00:00Z"}]}]}"#;
    let Parsed::Ok(slots) = antigravity::parse_usage(direct, now()) else {
        panic!("not parsed");
    };
    assert_eq!(slots.len(), 1);
    let (five, week) = (
        slots[0].five_hour.as_ref().unwrap(),
        slots[0].seven_day.as_ref().unwrap(),
    );
    assert!(close(five.used_percent, 60.0) && close(week.used_percent, 25.0));
    assert_eq!((five.resets_at, week.resets_at), (None, None));
    assert_eq!(
        severity(antigravity::parse_usage("not json", now())),
        (Status::Error, TroubleSeverity::Transient)
    );
    assert_eq!(
        severity(antigravity::parse_usage(r#"{"status":"FAILED"}"#, now())),
        (Status::Error, TroubleSeverity::Transient)
    );
    assert_eq!(
        severity(antigravity::parse_usage(
            "Not logged in. Please run agy login.",
            now()
        )),
        (Status::Setup, TroubleSeverity::Auth)
    );
    let spent = r#"{"status":"SUCCESS","num_turns":1,"usage":{"total_tokens":42},"groups":[]}"#;
    assert_eq!(
        antigravity::parse_usage(spent, now()),
        Parsed::ModelSuspected
    );
    assert!(antigravity::needs_legacy_args(
        "error: unrecognized subcommand 'usage'"
    ));
    assert!(!antigravity::needs_legacy_args("network error"));
}

#[test]
fn kiro_golden_table() {
    let Parsed::Ok(c) = kiro::parse_usage(&fixture("kiro_usage.txt"), now()) else {
        panic!("not parsed");
    };
    assert_eq!(
        c,
        kiro::Credits {
            used: 2989.0,
            total: 10000.0,
            resets_at: ms("2027-01-01T00:00:00Z")
        }
    );
    let w = kiro::credits_window(c, now());
    assert!(close(w.used_percent, 29.89));
    assert_eq!(w.resets_at, Some(ms("2027-01-01T00:00:00Z")));
    assert_eq!(
        w.amount,
        Some(Amount {
            used: 2989.0,
            total: 10000.0
        })
    );
}

#[test]
fn kiro_older_forms_and_errors() {
    let now = ms("2026-11-16T12:00:00Z");
    let table = |used: &str, reset: &str| {
        format!(
            "\x1b[1mEstimated Usage\x1b[0m | resets on {reset} | KIRO PRO\nCredits ({used} of 1000 covered in plan), 1%\n"
        )
    };
    let dec1 = ms("2026-12-01T00:00:00Z");
    assert_eq!(
        kiro::parse_usage(&table("296.5", "2026-12-01"), now),
        Parsed::Ok(kiro::Credits {
            used: 296.5,
            total: 1000.0,
            resets_at: dec1
        })
    );
    assert_eq!(
        kiro::parse_usage(
            "Estimated Usage | resets on 12/01 | KIRO FREE\n(1,200.5 of 5,000 covered in plan)",
            now
        ),
        Parsed::Ok(kiro::Credits {
            used: 1200.5,
            total: 5000.0,
            resets_at: dec1
        })
    );
    let Parsed::Ok(jan) = kiro::parse_usage(&table("1", "01/01"), now) else {
        panic!("not parsed");
    };
    assert_eq!(jan.resets_at, ms("2027-01-01T00:00:00Z"));
    assert_eq!(
        severity(kiro::parse_usage(
            "Estimated Usage | resets on 12/01\nCredits (0.22 used)",
            now
        )),
        (Status::Unsupported, TroubleSeverity::Setup)
    );
    assert_eq!(
        kiro::parse_usage("Your usage is about 30% of 1000 credits.", now),
        Parsed::ModelSuspected
    );
    assert_eq!(kiro::parse_usage("", now), Parsed::ModelSuspected);
    assert!(kiro::rejects_v2("error: unexpected argument '--v2' found"));
    assert!(!kiro::rejects_v2(
        "error: --v2 engine crashed\nunknown failure"
    ));
}

#[test]
fn opencode_golden_limits() {
    let l = opencode::parse_limits(&fixture("opencode_limits.json"), now()).unwrap();
    assert_eq!(
        l.five_hour,
        Some(UsageWindow::new(0.0, Some(1_798_464_933_000)))
    );
    assert_eq!(
        l.seven_day,
        Some(UsageWindow::new(1.0, Some(1_799_020_800_000)))
    );
    assert_eq!(
        l.monthly,
        Some(UsageWindow::new(50.0, Some(1_799_470_299_000)))
    );
}

#[test]
fn opencode_older_forms_and_errors() {
    let answer = |go: &str| format!(r#"{{"data":{{"workspace":{{}},{go}"budgets":[]}}}}"#);
    let limited = answer(r#""go":{"monthly":{"percent":99,"limited":true,"resetsAt":5}},"#);
    assert_eq!(
        opencode::parse_limits(&limited, now())
            .unwrap()
            .monthly
            .unwrap()
            .used_percent,
        100.0
    );
    let fresh = answer(&format!(
        r#""go":{{"rolling":{{"percent":0,"limited":false,"resetsAt":{}}}}},"#,
        now() + 5 * 3_600_000
    ));
    assert_eq!(
        opencode::parse_limits(&fresh, now()).unwrap().five_hour,
        Some(UsageWindow::new(0.0, None))
    );
    assert_eq!(
        opencode::parse_limits(r#"{"data":null}"#, now())
            .unwrap_err()
            .severity,
        TroubleSeverity::Auth
    );
    let no_go = opencode::parse_limits(&answer(""), now()).unwrap_err();
    assert_eq!(
        (no_go.status, no_go.severity),
        (Status::Unsupported, TroubleSeverity::Setup)
    );
    let empty_go = answer(r#""go":{},"#);
    for bad in [
        "",
        "null",
        "[]",
        "Hello",
        r#"{"data":5}"#,
        empty_go.as_str(),
    ] {
        assert_eq!(
            opencode::parse_limits(bad, now()).unwrap_err().severity,
            TroubleSeverity::Transient,
            "{bad}"
        );
    }
    assert_eq!(opencode::parse_major_version("opencode v2.6.4"), Some(2));
    assert_eq!(opencode::parse_major_version("1.4.0\n"), Some(1));
    assert_eq!(opencode::parse_major_version("no version"), None);
    assert!(opencode::service_running(
        "running at http://127.0.0.1:4096"
    ));
    assert!(!opencode::service_running("stopped"));
}

#[test]
fn snapshot_json_contract() {
    let mut snap = SnapshotDTO::ok(ProviderId::Kiro, 1000);
    snap.monthly = Some(UsageWindow {
        amount: Some(Amount {
            used: 1.0,
            total: 2.0,
        }),
        ..UsageWindow::new(50.0, Some(2000))
    });
    let v = serde_json::to_value(&snap).unwrap();
    assert_eq!(
        v,
        serde_json::json!({"provider": "kiro", "status": "ok", "installed": true, "stale": false, "observedAt": 1000,
            "monthly": {"usedPercent": 50.0, "resetsAt": 2000, "amount": {"used": 1.0, "total": 2.0}}})
    );
    let failed = SnapshotDTO::failed(
        ProviderId::Opencode,
        false,
        Trouble {
            status: Status::NoData,
            ..Trouble::setup("x")
        },
    );
    let v = serde_json::to_value(&failed).unwrap();
    assert_eq!(
        (v["status"].as_str(), v["troubleSeverity"].as_str()),
        (Some("no-data"), Some("setup"))
    );
    assert_eq!(serde_json::from_value::<SnapshotDTO>(v).unwrap(), failed);
}

#[test]
fn tightest_picks_the_most_used_limit() {
    let mut snap = SnapshotDTO::ok(ProviderId::Antigravity, 0);
    assert_eq!(snap.tightest(), None);
    snap.slots = vec![
        Slot {
            group: "a".into(),
            five_hour: Some(UsageWindow::new(10.0, None)),
            seven_day: Some(UsageWindow::new(70.0, None)),
        },
        Slot {
            group: "b".into(),
            five_hour: Some(UsageWindow::new(20.0, None)),
            seven_day: None,
        },
    ];
    snap.monthly = Some(UsageWindow::new(40.0, None));
    let (kind, w) = snap.tightest().unwrap();
    assert_eq!((kind, w.used_percent), (WindowKind::SevenDay, 70.0));
}

#[test]
fn normalized_windows() {
    assert_eq!(
        UsageWindow::new(130.0, Some(10)).normalized(5),
        UsageWindow::new(100.0, Some(10))
    );
    assert_eq!(
        UsageWindow::new(70.0, Some(4)).normalized(5),
        UsageWindow::new(0.0, None)
    );
    assert_eq!(
        UsageWindow::new(60.0, Some(0)).normalized(5),
        UsageWindow::new(60.0, None)
    );
}

#[test]
fn redact_summaries() {
    assert_eq!(
        redact::summarize(
            "error at C:\\Users\\alice\\secret.json Bearer tok123 sk-abcdefghij123456"
        ),
        "error at <path> Bearer [redacted] [redacted]"
    );
    assert_eq!(
        redact::summarize("failed reading /Users/alice/.codex/auth.json"),
        "failed reading <path>"
    );
    assert_eq!(
        redact::summarize("open '/home/bob/x/y': denied"),
        "open '<path>': denied"
    );
    assert_eq!(
        redact::summarize("stack\n\n  \x1b[31mfatal:\x1b[0m   bad\tthing  \n"),
        "fatal: bad thing"
    );
    assert_eq!(
        redact::summarize("token eyJhbGciOiJIUzI1NiJ9.eyJzdWIiOiIxIn0.sig for alice@example.com"),
        "token [redacted] for [email]"
    );
    assert_eq!(
        redact::summarize("see ~/x/y and run /usage"),
        "see <path> and run /usage"
    );
    assert_eq!(
        redact::summarize("GET https://api.example.com/v1/x failed"),
        "GET https://api.example.com/v1/x failed"
    );
    let long = redact::summarize(&"x".repeat(500));
    assert_eq!(long.chars().count(), 120);
    assert!(long.ends_with('…'));
    assert_eq!(redact::strip_ansi("\x1b]0;title\x07a\x1b[1;2mb"), "ab");
}

#[test]
fn discovery_picks_programs_only() {
    let dir = std::env::temp_dir().join(format!("aiusage-discover-{}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    let script = dir.join(if cfg!(windows) { "codex.cmd" } else { "codex" });
    fs::write(&script, "@echo off").unwrap();
    let program = dir.join(if cfg!(windows) {
        "codex.exe"
    } else {
        "codex-bin"
    });
    fs::write(&program, "").unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&program, fs::Permissions::from_mode(0o755)).unwrap();
    }
    let (script_ok, program_ok) = (
        discover::is_program(&script),
        discover::is_program(&program),
    );
    let ps1 = discover::is_program(&dir.join("codex.ps1"));
    fs::remove_dir_all(&dir).unwrap();
    assert!(!script_ok && !ps1);
    assert!(program_ok);

    let custom = PathBuf::from("custom-codex");
    let list = discover::candidates(ProviderId::Codex, Some(&custom));
    assert_eq!(list[0], custom);
    if cfg!(windows) {
        assert!(
            list.iter()
                .all(|p| p.extension().is_some_and(|e| e == "exe") || p == &custom)
        );
        assert!(
            list.iter()
                .any(|p| p.ends_with(Path::new("bin").join("codex.exe"))
                    && p.to_string_lossy().contains("vendor"))
        );
    } else {
        assert!(
            list.iter()
                .any(|p| p == Path::new("/opt/homebrew/bin/codex"))
        );
    }
    assert_eq!(
        discover::parse_env_path("Welcome!\nHOME=/Users/a\0PATH=/opt/homebrew/bin:/usr/bin\0X=1\0"),
        Some("/opt/homebrew/bin:/usr/bin".into())
    );
    assert_eq!(
        discover::parse_env_path("motd\nPATH=/a:/b\0"),
        Some("/a:/b".into())
    );
}

#[test]
fn claude_interrupted_model_call_is_suspected() {
    let assistant = |model: &str, out: u32| {
        serde_json::json!({"type": "assistant", "message": {"model": model, "role": "assistant",
            "usage": {"input_tokens": 0, "output_tokens": out},
            "content": [{"type": "text", "text": "Current session: 1% used"}]}})
        .to_string()
    };
    assert_eq!(
        claude::parse_stream(&assistant("claude-haiku-4-5", 0), now()),
        Parsed::ModelSuspected
    );
    assert_eq!(
        claude::parse_stream(&assistant("<synthetic>", 7), now()),
        Parsed::ModelSuspected
    );
    let thinking = r#"{"type":"system","subtype":"thinking_tokens","tokens":12}"#;
    assert_eq!(
        claude::parse_stream(thinking, now()),
        Parsed::ModelSuspected
    );
    let report_only = fixture("claude_usage_stream.jsonl")
        .lines()
        .next()
        .unwrap()
        .to_string();
    assert!(matches!(
        claude::parse_stream(&report_only, now()),
        Parsed::Ok(_)
    ));
    assert_eq!(
        severity(claude::parse_stream(&assistant("<synthetic>", 0), now())),
        (Status::Error, TroubleSeverity::Transient)
    );
}

#[test]
fn claude_non_ascii_labels_do_not_panic() {
    for scope in ["가나다", "모델 전용", "Opus 전용 only", "é only"] {
        let line = serde_json::json!({"type": "assistant", "usage_report": {"rate_limits": {"limits": [
            {"kind": "weekly_scoped", "percent": 30, "scope": scope}
        ]}}});
        let Parsed::Ok(u) = claude::parse_stream(&line.to_string(), now()) else {
            panic!("not parsed for {scope}");
        };
        let expected = scope.strip_suffix(" only").unwrap_or(scope);
        assert_eq!(u.model_weekly.unwrap().label.as_deref(), Some(expected));
    }
    let text = "Current week (가나다)\n10% used";
    assert_eq!(
        claude::parse_usage_text(text, now())
            .model_weekly
            .unwrap()
            .label
            .as_deref(),
        Some("가나다")
    );
}

#[test]
fn merge_keeps_last_good_values() {
    let now = 10_000;
    let mut good = SnapshotDTO::ok(ProviderId::Codex, 1_000);
    good.five_hour = Some(UsageWindow::new(80.0, Some(5_000)));
    good.seven_day = Some(UsageWindow::new(40.0, Some(50_000)));
    let failed = SnapshotDTO::failed(
        ProviderId::Codex,
        true,
        Trouble::transient("codex app-server timed out"),
    );
    let merged = aiusage_core::merge_snapshot(Some(&good), failed.clone(), now);
    assert!(merged.stale);
    assert_eq!(merged.status, Status::Ok);
    assert_eq!(merged.observed_at, Some(1_000));
    assert_eq!(merged.five_hour, Some(UsageWindow::new(0.0, None)));
    assert_eq!(merged.seven_day, Some(UsageWindow::new(40.0, Some(50_000))));
    assert_eq!(
        merged.trouble.as_deref(),
        Some("codex app-server timed out")
    );
    assert_eq!(merged.trouble_severity, Some(TroubleSeverity::Transient));

    let again = aiusage_core::merge_snapshot(Some(&merged), failed.clone(), now + 1);
    assert_eq!((again.stale, again.observed_at), (true, Some(1_000)));

    let mut fresh = SnapshotDTO::ok(ProviderId::Codex, 9_000);
    fresh.five_hour = Some(UsageWindow::new(5.0, None));
    assert_eq!(
        aiusage_core::merge_snapshot(Some(&merged), fresh.clone(), now),
        fresh
    );
    assert_eq!(
        aiusage_core::merge_snapshot(None, failed.clone(), now),
        failed
    );
    let empty_ok = SnapshotDTO::ok(ProviderId::Codex, 1_000);
    assert_eq!(
        aiusage_core::merge_snapshot(Some(&empty_ok), failed.clone(), now),
        failed
    );

    let mut groups = SnapshotDTO::ok(ProviderId::Antigravity, 1_000);
    groups.slots = vec![Slot {
        group: "Gemini Models".into(),
        five_hour: Some(UsageWindow::new(90.0, Some(9_000))),
        seven_day: Some(UsageWindow::new(20.0, Some(90_000))),
    }];
    let kept = aiusage_core::merge_snapshot(
        Some(&groups),
        SnapshotDTO::failed(ProviderId::Antigravity, true, Trouble::auth("signed out")),
        now,
    );
    assert!(kept.stale);
    assert_eq!(kept.slots[0].five_hour, Some(UsageWindow::new(0.0, None)));
    assert_eq!(
        kept.slots[0].seven_day,
        Some(UsageWindow::new(20.0, Some(90_000)))
    );
    assert_eq!(kept.trouble_severity, Some(TroubleSeverity::Auth));
}
