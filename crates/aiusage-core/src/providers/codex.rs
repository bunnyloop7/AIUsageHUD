use super::{Ctx, contains_any, not_installed, now_ms, parse_iso_ms, run_failure, spawn_trouble};
use crate::discover;
use crate::model::{ProviderId, SnapshotDTO, Trouble, UsageWindow};
use crate::redact;
use crate::runner::{self, Step};
use serde_json::{Value, json};
use std::fs::{self, File};
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::time::{Duration, UNIX_EPOCH};

const TIMEOUT: Duration = Duration::from_secs(20);
const FIVE_HOURS_MIN: i64 = 300;
const SEVEN_DAYS_MIN: i64 = 10080;
const TAIL_BYTES: u64 = 512 * 1024;
const ROLLOUT_FILES: usize = 4;
const LOG_FRESH: i64 = 5 * 60_000;
const AUTH_MARKERS: &[&str] = &[
    "authentication required",
    "not logged in",
    "not signed in",
    "log in again",
    "login again",
    "sign in again",
    "signin again",
    "unauthorized",
    "unauthorised",
    "token has expired",
    "token expired",
    "token has been expired",
    "token was revoked",
    "token has been revoked",
    "token is invalid",
    "token is expired",
];

#[derive(Clone, Debug, Default, PartialEq)]
pub struct CodexLimits {
    pub five_hour: Option<UsageWindow>,
    pub seven_day: Option<UsageWindow>,
}

pub(crate) fn read(ctx: &Ctx) -> SnapshotDTO {
    let failed = match ctx.path.map(|p| ask(ctx, p)) {
        Some(Ok(limits)) => return snapshot(ctx, limits, ctx.now, true),
        Some(Err(t)) => Some(t),
        None => None,
    };
    let sessions = codex_home().map(|h| h.join("sessions"));
    fallback(ctx, failed, sessions.as_deref(), now_ms())
}

fn snapshot(ctx: &Ctx, limits: CodexLimits, at: i64, installed: bool) -> SnapshotDTO {
    let mut snap = SnapshotDTO::ok(ProviderId::Codex, at);
    snap.installed = installed;
    snap.five_hour = limits.five_hour.map(|w| w.normalized(ctx.now));
    snap.seven_day = limits.seven_day.map(|w| w.normalized(ctx.now));
    snap
}

fn fallback(ctx: &Ctx, failed: Option<Trouble>, sessions: Option<&Path>, now: i64) -> SnapshotDTO {
    let provider = ProviderId::Codex;
    match (failed, sessions.and_then(|s| rollout_until(s, now))) {
        (Some(t), Some((limits, at))) => {
            let mut snap = snapshot(ctx, limits, at, true);
            snap.stale = true;
            snap.note(t);
            snap
        }
        (Some(t), None) => SnapshotDTO::failed(provider, true, t),
        (None, Some((limits, at))) => {
            let mut snap = snapshot(ctx, limits, at, false);
            snap.stale = now - at > LOG_FRESH;
            snap.note(Trouble::setup(
                "Codex CLI (codex) not found; showing the latest session log",
            ));
            snap
        }
        (None, None) => not_installed(provider, "Codex CLI (codex)"),
    }
}

pub fn is_auth_error(message: &str) -> bool {
    contains_any(message, AUTH_MARKERS)
        || message
            .split(|c: char| !c.is_ascii_alphanumeric())
            .any(|w| w == "401")
}

fn ask(ctx: &Ctx, path: &Path) -> Result<CodexLimits, Trouble> {
    let req = ctx.request(path, &["app-server"], TIMEOUT);
    let init = json!({
        "id": 1,
        "method": "initialize",
        "params": {"clientInfo": {"name": "aiusagehud", "title": "AIUsageHUD", "version": env!("CARGO_PKG_VERSION")}}
    })
    .to_string();
    let mut answer = None;
    let out = runner::run_interactive(&req, &[init], &mut |line| match message(line) {
        Some(Message::Initialized) => Step::Send(vec![
            json!({"method": "initialized"}).to_string(),
            json!({"id": 2, "method": "account/rateLimits/read"}).to_string(),
        ]),
        Some(Message::Limits(r)) => {
            answer = Some(r);
            Step::Finish
        }
        None => Step::Continue,
    })
    .map_err(spawn_trouble)?;
    if let Some(r) = answer {
        return r;
    }
    let t = run_failure("codex app-server", &out);
    Err(if is_auth_error(&t.message) {
        Trouble::auth(t.message)
    } else {
        t
    })
}

enum Message {
    Initialized,
    Limits(Result<CodexLimits, Trouble>),
}

fn message(line: &str) -> Option<Message> {
    let v: Value = serde_json::from_str(line.trim()).ok()?;
    match v.get("id").and_then(Value::as_i64) {
        Some(1) => Some(match v.get("error") {
            Some(e) => Message::Limits(Err(rpc_error(Some(e), "initialize failed"))),
            None => Message::Initialized,
        }),
        Some(2) => Some(Message::Limits(
            match v.get("result").and_then(map_rate_limits) {
                Some(limits) => Ok(limits),
                None => Err(rpc_error(v.get("error"), "no rate limits reported")),
            },
        )),
        _ => None,
    }
}

fn rpc_error(err: Option<&Value>, fallback: &str) -> Trouble {
    let detail = err
        .and_then(|e| e.get("message"))
        .and_then(Value::as_str)
        .map(redact::summarize)
        .filter(|m| !m.is_empty())
        .unwrap_or_else(|| fallback.to_string());
    let text = format!("codex app-server: {detail}");
    if is_auth_error(&text) {
        Trouble::auth(text)
    } else {
        Trouble::transient(text)
    }
}

pub fn parse_app_server(transcript: &str) -> Result<CodexLimits, Trouble> {
    transcript
        .lines()
        .find_map(|line| match message(line) {
            Some(Message::Limits(r)) => Some(r),
            _ => None,
        })
        .unwrap_or_else(|| {
            Err(Trouble::transient(
                "codex app-server did not report rate limits",
            ))
        })
}

pub fn map_rate_limits(result: &Value) -> Option<CodexLimits> {
    let limits = result
        .pointer("/rateLimitsByLimitId/codex")
        .filter(|v| v.is_object())
        .or_else(|| result.get("rateLimits").filter(|v| v.is_object()))?;
    windows(limits, "usedPercent", "windowDurationMins", "resetsAt")
}

fn windows(limits: &Value, pct_key: &str, mins_key: &str, reset_key: &str) -> Option<CodexLimits> {
    let mut out = CodexLimits::default();
    for key in ["primary", "secondary"] {
        let Some(w) = limits.get(key) else {
            continue;
        };
        let Some(pct) = w.get(pct_key).and_then(Value::as_f64) else {
            continue;
        };
        let resets = w
            .get(reset_key)
            .and_then(Value::as_i64)
            .filter(|&s| s > 0)
            .map(|s| s * 1000);
        match w.get(mins_key).and_then(Value::as_i64) {
            Some(FIVE_HOURS_MIN) => out.five_hour = Some(UsageWindow::new(pct, resets)),
            Some(SEVEN_DAYS_MIN) => out.seven_day = Some(UsageWindow::new(pct, resets)),
            _ => {}
        }
    }
    (out.five_hour.is_some() || out.seven_day.is_some()).then_some(out)
}

pub fn parse_rollout(text: &str) -> Option<(CodexLimits, Option<i64>)> {
    rollout_entries(text).next()
}

fn rollout_entries(text: &str) -> impl Iterator<Item = (CodexLimits, Option<i64>)> {
    text.lines().rev().filter_map(|line| {
        if !line.contains("\"rate_limits\"") {
            return None;
        }
        let v: Value = serde_json::from_str(line.trim()).ok()?;
        let limits = find_rate_limits(&v, 0)?;
        match limits.get("limit_id") {
            None | Some(Value::Null) => {}
            Some(id) if id.as_str() == Some("codex") => {}
            Some(_) => return None,
        }
        let found = windows(limits, "used_percent", "window_minutes", "resets_at")?;
        let at = v
            .get("timestamp")
            .and_then(Value::as_str)
            .and_then(parse_iso_ms);
        Some((found, at))
    })
}

fn find_rate_limits(v: &Value, depth: usize) -> Option<&Value> {
    let obj = v.as_object().filter(|_| depth <= 6)?;
    if let Some(r) = obj.get("rate_limits").filter(|r| r.is_object()) {
        return Some(r);
    }
    obj.values().find_map(|c| find_rate_limits(c, depth + 1))
}

pub(crate) fn codex_home() -> Option<PathBuf> {
    std::env::var_os("CODEX_HOME")
        .filter(|h| !h.is_empty())
        .map(PathBuf::from)
        .or_else(|| discover::home().map(|h| h.join(".codex")))
}

pub fn latest_rollout(sessions: &Path) -> Option<(CodexLimits, i64)> {
    rollout_until(sessions, i64::MAX)
}

fn rollout_until(sessions: &Path, until: i64) -> Option<(CodexLimits, i64)> {
    recent_rollouts(sessions)
        .into_iter()
        .filter_map(|file| {
            let text = read_tail(&file).ok()?;
            rollout_entries(&text)
                .enumerate()
                .filter_map(|(newer, (limits, at))| {
                    let at = at.or_else(|| modified_ms(&file).filter(|_| newer == 0))?;
                    Some((limits, at))
                })
                .find(|(_, at)| *at <= until)
        })
        .max_by_key(|(_, at)| *at)
}

fn recent_rollouts(sessions: &Path) -> Vec<PathBuf> {
    let mut files = Vec::new();
    for year in entries_desc(sessions, true) {
        for month in entries_desc(&year, true) {
            for day in entries_desc(&month, true) {
                for file in entries_desc(&day, false) {
                    let name = file
                        .file_name()
                        .and_then(|n| n.to_str())
                        .unwrap_or_default();
                    if name.starts_with("rollout-") && name.ends_with(".jsonl") {
                        files.push(file);
                        if files.len() >= ROLLOUT_FILES {
                            return files;
                        }
                    }
                }
            }
        }
    }
    files
}

fn entries_desc(dir: &Path, dirs: bool) -> Vec<PathBuf> {
    let mut out: Vec<PathBuf> = fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| {
            e.file_type()
                .is_ok_and(|t| if dirs { t.is_dir() } else { t.is_file() })
        })
        .map(|e| e.path())
        .collect();
    out.sort_unstable_by(|a, b| b.cmp(a));
    out
}

fn read_tail(file: &Path) -> std::io::Result<String> {
    let mut f = File::open(file)?;
    let len = f.metadata()?.len();
    f.seek(SeekFrom::Start(len.saturating_sub(TAIL_BYTES)))?;
    let mut buf = Vec::new();
    f.read_to_end(&mut buf)?;
    Ok(String::from_utf8_lossy(&buf).into_owned())
}

fn modified_ms(file: &Path) -> Option<i64> {
    let t = fs::metadata(file).ok()?.modified().ok()?;
    i64::try_from(t.duration_since(UNIX_EPOCH).ok()?.as_millis()).ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Status, TroubleSeverity};
    use crate::providers::QueryOptions;

    const NOW: i64 = 1_800_000_000_000;
    const FIVE_MIN: i64 = 5 * 60_000;

    fn line(at: i64, pct: u8) -> String {
        let at = jiff::Timestamp::from_millisecond(at).unwrap();
        format!(
            r#"{{"timestamp":"{at}","payload":{{"rate_limits":{{"primary":{{"used_percent":{pct},"window_minutes":300}}}}}}}}"#
        )
    }

    struct Sessions(PathBuf);

    impl Sessions {
        fn new(name: &str, files: &[&[String]]) -> Sessions {
            let root =
                std::env::temp_dir().join(format!("aiusage-codex-{}-{name}", std::process::id()));
            let day = root.join("2027").join("01").join("15");
            fs::create_dir_all(&day).unwrap();
            for (i, lines) in files.iter().enumerate() {
                fs::write(day.join(format!("rollout-{i}.jsonl")), lines.join("\n")).unwrap();
            }
            Sessions(root)
        }

        fn read(&self, failed: Option<Trouble>) -> SnapshotDTO {
            let opts = QueryOptions::default();
            let ctx = Ctx {
                provider: ProviderId::Codex,
                path: None,
                opts: &opts,
                now: NOW,
            };
            fallback(&ctx, failed, Some(&self.0), NOW)
        }
    }

    impl Drop for Sessions {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn five(snap: &SnapshotDTO) -> Option<f64> {
        snap.five_hour.as_ref().map(|w| w.used_percent)
    }

    #[test]
    fn a_log_alone_goes_stale_after_five_minutes() {
        for (name, age, stale) in [
            ("now", 0, false),
            ("edge", FIVE_MIN, false),
            ("old", FIVE_MIN + 1, true),
        ] {
            let logs = Sessions::new(name, &[&[line(NOW - age, 20)]]);
            let snap = logs.read(None);
            assert_eq!(snap.status, Status::Ok, "{name}");
            assert_eq!(snap.stale, stale, "{name}");
            assert_eq!(snap.observed_at, Some(NOW - age), "{name}");
            assert_eq!(five(&snap), Some(20.0), "{name}");
            assert!(!snap.installed);
            assert_eq!(snap.trouble_severity, Some(TroubleSeverity::Setup));
        }
    }

    #[test]
    fn future_entries_are_skipped_within_and_across_files() {
        let logs = Sessions::new(
            "future",
            &[
                &[line(NOW - 2_000, 10), line(NOW + 1, 99)],
                &[line(NOW - 1_000, 30), line(NOW + 60_000, 98)],
                &[line(NOW + 1, 97)],
            ],
        );
        let snap = logs.read(None);
        assert_eq!(
            (five(&snap), snap.observed_at),
            (Some(30.0), Some(NOW - 1_000))
        );
        let failed = logs.read(Some(Trouble::transient("x")));
        assert_eq!(
            (five(&failed), failed.observed_at),
            (Some(30.0), Some(NOW - 1_000))
        );
        assert!(failed.stale && failed.installed);
    }

    #[test]
    fn a_fresh_log_older_than_the_live_answer_does_not_replace_it() {
        let logs = Sessions::new("backwards", &[&[line(NOW - 60_000, 20)]]);
        let logged = logs.read(None);
        assert!(!logged.stale);
        let mut live = SnapshotDTO::ok(ProviderId::Codex, NOW - 30_000);
        live.five_hour = Some(UsageWindow::new(80.0, None));
        let merged = crate::model::merge_snapshot(Some(&live), logged.clone(), NOW);
        assert_eq!(
            (five(&merged), merged.observed_at, merged.stale),
            (Some(80.0), Some(NOW - 30_000), true)
        );
        assert_eq!(merged.trouble, logged.trouble);
        let again = crate::model::merge_snapshot(Some(&logged), logged.clone(), NOW);
        assert_eq!(again, logged);
    }

    #[test]
    fn only_future_entries_count_as_no_log() {
        let logs = Sessions::new("only-future", &[&[line(NOW + 1, 99)]]);
        let missing = logs.read(None);
        assert_eq!((missing.status, missing.installed), (Status::Setup, false));
        assert!(!missing.has_usage());
        let failed = logs.read(Some(Trouble::transient("x")));
        assert_eq!(failed.status, Status::Error);
        assert!(!failed.has_usage());
    }
}
