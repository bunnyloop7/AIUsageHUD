use super::{Ctx, contains_any, not_installed, parse_iso_ms, run_failure, spawn_trouble};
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
    let provider = ProviderId::Codex;
    let live = ctx.path.map(|p| ask(ctx, p));
    let logged = codex_home().and_then(|h| latest_rollout(&h.join("sessions")));
    let build = |limits: CodexLimits, at: i64, installed: bool| {
        let mut snap = SnapshotDTO::ok(provider, at);
        snap.installed = installed;
        snap.five_hour = limits.five_hour.map(|w| w.normalized(ctx.now));
        snap.seven_day = limits.seven_day.map(|w| w.normalized(ctx.now));
        snap
    };
    match (live, logged) {
        (Some(Ok(_)), Some((limits, at))) if at > ctx.now => build(limits, at, true),
        (Some(Ok(limits)), _) => build(limits, ctx.now, true),
        (Some(Err(t)), Some((limits, at))) => {
            let mut snap = build(limits, at, true);
            snap.stale = true;
            snap.note(t);
            snap
        }
        (Some(Err(t)), None) => SnapshotDTO::failed(provider, true, t),
        (None, Some((limits, at))) => {
            let mut snap = build(limits, at, false);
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
    text.lines().rev().find_map(|line| {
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
    recent_rollouts(sessions)
        .into_iter()
        .filter_map(|file| {
            let (limits, at) = parse_rollout(&read_tail(&file).ok()?)?;
            let at = at.or_else(|| modified_ms(&file))?;
            Some((limits, at))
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
