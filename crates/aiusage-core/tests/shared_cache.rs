use aiusage_core::{ProviderId, Status, shared_cache};
use serde_json::{Value, json};
use std::fs;
use std::path::PathBuf;

const NOW: i64 = 1_800_000_000_000;
const HOUR: i64 = 3_600_000;

struct Dir(PathBuf);

impl Dir {
    fn new(name: &str) -> Dir {
        let dir =
            std::env::temp_dir().join(format!("aiusage-shared-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        Dir(dir)
    }

    fn write(&self, name: &str, body: &str) {
        fs::write(self.0.join(name), body).unwrap();
    }
}

impl Drop for Dir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn file(provider: ProviderId) -> &'static str {
    match provider {
        ProviderId::Claude => "claude-rate-limits.json",
        ProviderId::Codex => "codex-limits.json",
        ProviderId::Antigravity => "antigravity-groups.json",
        ProviderId::Kiro => "kiro-credits.json",
        ProviderId::Opencode => "opencode-limits.json",
    }
}

fn window(pct: f64) -> Value {
    json!({"usedPercent": pct, "resetsAt": NOW + HOUR})
}

fn good(provider: ProviderId, at: i64) -> Value {
    let reset = (NOW + HOUR) / 1000;
    let iso = "2027-01-15T09:00:00Z";
    match provider {
        ProviderId::Claude => json!({
            "observed_at": at / 1000,
            "five_hour": {"used_percentage": 12, "resets_at": reset},
            "seven_day": {"used_percentage": 34, "resets_at": reset},
            "model_weekly": {"used_percentage": 56, "resets_at": reset, "label": "Big"},
            "extra_usage": {"used_percentage": 7}
        }),
        ProviderId::Codex => {
            json!({"at": at, "value": {"fiveHour": window(12.0), "sevenDay": window(34.0)}})
        }
        ProviderId::Opencode => json!({"at": at, "value": {
            "fiveHour": window(12.0), "sevenDay": window(34.0), "monthly": window(56.0)
        }}),
        ProviderId::Kiro => {
            json!({"at": at, "value": {"used": 25, "total": 100, "resetsAt": NOW + HOUR}})
        }
        ProviderId::Antigravity => json!({"at": at, "value": [
            {"name": "One", "buckets": [
                {"window": "5h", "remaining_fraction": 0.75, "reset_time": iso},
                {"window": "weekly", "remainingFraction": 0.5, "resetTime": iso}
            ]}
        ]}),
    }
}

#[test]
fn valid_files_are_read_for_all_five_tools() {
    let dir = Dir::new("valid");
    let at = NOW - 60_000;
    for p in ProviderId::ALL {
        dir.write(file(p), &good(p, at).to_string());
        let snap = shared_cache::load(p, &dir.0, NOW).unwrap_or_else(|| panic!("{p:?}"));
        assert_eq!(snap.status, Status::Ok);
        assert_eq!(snap.observed_at, Some(at), "{p:?}");
        assert!(!snap.stale && snap.has_usage(), "{p:?}");
    }
    let claude = shared_cache::load(ProviderId::Claude, &dir.0, NOW).unwrap();
    assert_eq!(claude.five_hour.as_ref().unwrap().used_percent, 12.0);
    assert_eq!(
        claude.five_hour.as_ref().unwrap().resets_at,
        Some(NOW + HOUR)
    );
    assert_eq!(claude.model_weekly.unwrap().label.as_deref(), Some("Big"));
    assert_eq!(claude.extra_usage.unwrap().resets_at, None);
    let kiro = shared_cache::load(ProviderId::Kiro, &dir.0, NOW).unwrap();
    let month = kiro.monthly.unwrap();
    assert_eq!(month.used_percent, 25.0);
    assert_eq!(month.amount.unwrap().total, 100.0);
    let open = shared_cache::load(ProviderId::Opencode, &dir.0, NOW).unwrap();
    assert_eq!(open.monthly.unwrap().used_percent, 56.0);
    let anti = shared_cache::load(ProviderId::Antigravity, &dir.0, NOW).unwrap();
    assert_eq!(anti.slots[0].five_hour.as_ref().unwrap().used_percent, 25.0);
    assert_eq!(anti.slots[0].seven_day.as_ref().unwrap().used_percent, 50.0);
}

fn rejected(dir: &Dir, p: ProviderId, body: &str, why: &str) {
    dir.write(file(p), body);
    assert!(shared_cache::load(p, &dir.0, NOW).is_none(), "{p:?} {why}");
}

#[test]
fn age_must_be_within_five_minutes_and_not_ahead() {
    let dir = Dir::new("age");
    for p in ProviderId::ALL {
        for (at, ok) in [
            (NOW - 300_000, true),
            (NOW - 301_000, false),
            (NOW + 2_000, false),
        ] {
            dir.write(file(p), &good(p, at).to_string());
            assert_eq!(
                shared_cache::load(p, &dir.0, NOW).is_some(),
                ok,
                "{p:?} {at}"
            );
        }
    }
}

#[test]
fn broken_and_oversized_files_are_refused() {
    let dir = Dir::new("broken");
    let at = NOW - 1_000;
    for p in ProviderId::ALL {
        assert!(shared_cache::load(p, &dir.0, NOW).is_none(), "missing");
        for body in ["", "{", "null", "[]", "{}", r#"{"at":1}"#] {
            rejected(&dir, p, body, body);
        }
        let mut big = good(p, at);
        big["pad"] = json!("x".repeat(300 * 1024));
        rejected(&dir, p, &big.to_string(), "oversized");
        fs::remove_file(dir.0.join(file(p))).unwrap();
        fs::create_dir(dir.0.join(file(p))).unwrap();
        assert!(shared_cache::load(p, &dir.0, NOW).is_none(), "directory");
    }
}

#[test]
fn one_bad_value_refuses_the_whole_file() {
    let dir = Dir::new("values");
    let at = NOW - 1_000;
    let past_s = (NOW - 1_000) / 1000;
    let cases: Vec<(ProviderId, &str, Value)> = vec![
        (ProviderId::Claude, "/observed_at", json!("1")),
        (ProviderId::Claude, "/observed_at", json!(at)),
        (
            ProviderId::Claude,
            "/five_hour/used_percentage",
            json!("12"),
        ),
        (ProviderId::Claude, "/five_hour/used_percentage", json!(101)),
        (ProviderId::Claude, "/five_hour/used_percentage", json!(-1)),
        (
            ProviderId::Claude,
            "/five_hour/used_percentage",
            Value::Null,
        ),
        (ProviderId::Claude, "/seven_day/resets_at", json!(past_s)),
        (ProviderId::Claude, "/seven_day/resets_at", json!(NOW)),
        (ProviderId::Claude, "/seven_day/resets_at", json!("soon")),
        (ProviderId::Claude, "/model_weekly/label", json!(5)),
        (ProviderId::Claude, "/extra_usage", json!(5)),
        (ProviderId::Codex, "/at", json!(at.to_string())),
        (ProviderId::Codex, "/value", json!({})),
        (
            ProviderId::Codex,
            "/value/fiveHour/usedPercent",
            json!(100.5),
        ),
        (
            ProviderId::Codex,
            "/value/sevenDay/resetsAt",
            json!(NOW - 1),
        ),
        (ProviderId::Codex, "/value/sevenDay", json!([])),
        (
            ProviderId::Opencode,
            "/value/monthly/usedPercent",
            json!(null),
        ),
        (ProviderId::Opencode, "/value/monthly/resetsAt", json!("x")),
        (ProviderId::Kiro, "/value/used", json!(-1)),
        (ProviderId::Kiro, "/value/used", json!(101)),
        (ProviderId::Kiro, "/value/total", json!(0)),
        (ProviderId::Kiro, "/value/total", json!("100")),
        (ProviderId::Kiro, "/value/resetsAt", json!(NOW - 1)),
        (ProviderId::Antigravity, "/value", json!([])),
        (ProviderId::Antigravity, "/value/0/name", json!("")),
        (ProviderId::Antigravity, "/value/0/buckets", json!([])),
        (
            ProviderId::Antigravity,
            "/value/0/buckets/0/remaining_fraction",
            json!(1.5),
        ),
        (
            ProviderId::Antigravity,
            "/value/0/buckets/0/remaining_fraction",
            json!("1"),
        ),
        (
            ProviderId::Antigravity,
            "/value/0/buckets/1/resetTime",
            json!("2020-01-01T00:00:00Z"),
        ),
        (
            ProviderId::Antigravity,
            "/value/0/buckets/1/resetTime",
            json!("later"),
        ),
        (
            ProviderId::Antigravity,
            "/value/0/buckets/1/window",
            json!("5h"),
        ),
    ];
    for (p, pointer, value) in cases {
        let mut body = good(p, at);
        *body.pointer_mut(pointer).unwrap() = value.clone();
        rejected(&dir, p, &body.to_string(), &format!("{pointer} {value}"));
    }
}

#[cfg(unix)]
#[test]
fn links_are_not_followed() {
    use std::os::unix::fs::symlink;
    let dir = Dir::new("links");
    let real = dir.0.join("real");
    fs::create_dir(&real).unwrap();
    for p in ProviderId::ALL {
        fs::write(real.join(file(p)), good(p, NOW - 1_000).to_string()).unwrap();
        assert!(shared_cache::load(p, &real, NOW).is_some());
        symlink(real.join(file(p)), dir.0.join(file(p))).unwrap();
        assert!(
            shared_cache::load(p, &dir.0, NOW).is_none(),
            "{p:?} file link"
        );
    }
    let linked = dir.0.join("linked");
    symlink(&real, &linked).unwrap();
    for p in ProviderId::ALL {
        assert!(
            shared_cache::load(p, &linked, NOW).is_none(),
            "{p:?} folder link"
        );
    }
}

const DAY: i64 = 24 * HOUR;

fn with(p: ProviderId, pointer: &str, value: Value) -> Value {
    let mut body = good(p, NOW - 1_000);
    *body.pointer_mut(pointer).unwrap() = value;
    body
}

#[test]
fn credits_must_stay_exact_to_the_hundredth() {
    let dir = Dir::new("credits");
    let p = ProviderId::Kiro;
    let limit = ((1_i64 << 53) - 1) / 100;
    dir.write(file(p), &with(p, "/value/total", json!(limit)).to_string());
    assert!(shared_cache::load(p, &dir.0, NOW).is_some(), "{limit}");
    for total in [json!(limit + 1), json!(1e25), json!(f64::MAX)] {
        rejected(
            &dir,
            p,
            &with(p, "/value/total", total.clone()).to_string(),
            &total.to_string(),
        );
    }
}

#[test]
fn implausibly_distant_resets_are_refused() {
    let dir = Dir::new("distant");
    let micros = (NOW + HOUR) * 1000;
    let cases = [
        (
            ProviderId::Claude,
            "/five_hour/resets_at",
            json!(9_999_999_999_i64),
        ),
        (ProviderId::Codex, "/value/fiveHour/resetsAt", json!(micros)),
        (
            ProviderId::Codex,
            "/value/sevenDay/resetsAt",
            json!(i64::MAX),
        ),
        (
            ProviderId::Codex,
            "/value/sevenDay/resetsAt",
            json!(i64::MIN),
        ),
        (
            ProviderId::Opencode,
            "/value/monthly/resetsAt",
            json!(NOW + 367 * DAY),
        ),
        (ProviderId::Kiro, "/value/resetsAt", json!(micros)),
        (
            ProviderId::Antigravity,
            "/value/0/buckets/0/reset_time",
            json!("9000-01-01T00:00:00Z"),
        ),
    ];
    for (p, pointer, value) in cases {
        let body = with(p, pointer, value.clone()).to_string();
        rejected(&dir, p, &body, &format!("{pointer} {value}"));
    }
    let p = ProviderId::Opencode;
    let month = with(p, "/value/monthly/resetsAt", json!(NOW + 32 * DAY));
    dir.write(file(p), &month.to_string());
    assert!(shared_cache::load(p, &dir.0, NOW).is_some());
}

#[test]
fn group_names_the_settings_cannot_keep_are_refused() {
    let dir = Dir::new("names");
    let p = ProviderId::Antigravity;
    let saved = |name: &str| {
        let patch = serde_json::Map::from_iter([("antigravityGroup".to_string(), json!(name))]);
        aiusage_core::HudConfig::default()
            .patched(&patch)
            .is_ok_and(|c| c.antigravity_group.as_deref() == Some(name))
    };
    let longest = "가".repeat(128);
    assert!(saved(&longest));
    dir.write(
        file(p),
        &with(p, "/value/0/name", json!(longest)).to_string(),
    );
    assert!(shared_cache::load(p, &dir.0, NOW).is_some());
    for name in [
        "가".repeat(129),
        " One".into(),
        "One ".into(),
        "\u{3000}".into(),
        "O\nne".into(),
        "O\u{7f}ne".into(),
    ] {
        let body = with(p, "/value/0/name", json!(name)).to_string();
        rejected(&dir, p, &body, &format!("{name:?}"));
    }
}

#[test]
fn the_default_folder_needs_an_absolute_home() {
    const CHILD: &str = "AIUSAGE_RELATIVE_HOME_CHILD";
    if std::env::var_os(CHILD).is_some() {
        assert_eq!(shared_cache::default_dir(), None);
        return;
    }
    let status = std::process::Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "the_default_folder_needs_an_absolute_home"])
        .env(CHILD, "1")
        .env("HOME", "relative/home")
        .env("USERPROFILE", "relative")
        .status()
        .unwrap();
    assert!(status.success());
}
