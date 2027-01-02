use super::{Ctx, Parsed, contains_any, not_installed, parse_iso_ms, run_failure, spend};
use crate::activity;
use crate::model::{ProviderId, SnapshotDTO, Trouble, TroubleSeverity, UsageWindow};
use crate::shared_cache;
use jiff::Timestamp;
use jiff::civil::Date;
use jiff::tz::TimeZone;
use serde_json::Value;
use std::fs;
use std::io::Read;
use std::time::Duration;

pub const STATUS_LINE_FILE: &str = "claude-statusline.json";
const STATUS_LINE_CAP: u64 = 256 * 1024;
const STATUS_LINE_FRESH: i64 = 5 * 60_000;
const STATUS_LINE_AHEAD: i64 = 60_000;
const SECONDS_BELOW: f64 = 10_000_000_000.0;

const ARGS: &[&str] = &[
    "-p",
    "/usage",
    "--output-format",
    "stream-json",
    "--verbose",
    "--model",
    "haiku",
    "--effort",
    "low",
    "--tools",
    "",
    "--strict-mcp-config",
    "--setting-sources",
    "project",
    "--no-session-persistence",
];
const TIMEOUT: Duration = Duration::from_secs(60);
const AUTH_MARKERS: &[&str] = &[
    "\"authentication_failed\"",
    "\"loggedin\":false",
    "\"loggedin\": false",
    "failed to authenticate",
    "not logged in",
    "please run /login",
];

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ClaudeUsage {
    pub five_hour: Option<UsageWindow>,
    pub seven_day: Option<UsageWindow>,
    pub model_weekly: Option<UsageWindow>,
    pub extra_usage: Option<UsageWindow>,
}

impl ClaudeUsage {
    fn is_empty(&self) -> bool {
        self.five_hour.is_none()
            && self.seven_day.is_none()
            && self.model_weekly.is_none()
            && self.extra_usage.is_none()
    }
}

pub(crate) fn read(ctx: &Ctx) -> SnapshotDTO {
    let provider = ProviderId::Claude;
    if !ctx.opts.manual
        && let Some(snap) = from_status_line(ctx)
    {
        return snap;
    }
    if let Some(snap) = shared_cache::read(ctx) {
        return snap;
    }
    let Some(path) = ctx.path else {
        return not_installed(provider, "Claude Code CLI (claude)");
    };
    let req = ctx
        .request(path, ARGS, TIMEOUT)
        .env("CLAUDE_CODE_DISABLE_CLAUDE_MDS", "1")
        .env("CLAUDE_CODE_DISABLE_AUTO_MEMORY", "1")
        .env("DISABLE_AUTOUPDATER", "1");
    let out = match ctx.run(&req) {
        Ok(out) => out,
        Err(t) => return SnapshotDTO::failed(provider, true, t),
    };
    match parse_stream(&out.text(), ctx.now) {
        Parsed::Ok(u) => {
            let mut snap = SnapshotDTO::ok(provider, ctx.now);
            snap.five_hour = u.five_hour.map(|w| w.normalized(ctx.now));
            snap.seven_day = u.seven_day.map(|w| w.normalized(ctx.now));
            snap.model_weekly = u.model_weekly.map(|w| w.normalized(ctx.now));
            snap.extra_usage = u.extra_usage.map(|w| w.normalized(ctx.now));
            snap
        }
        Parsed::ModelSuspected => SnapshotDTO::failed(provider, true, ctx.engage_lock()),
        Parsed::Failed(t) if t.severity == TroubleSeverity::Auth || out.success() => {
            SnapshotDTO::failed(provider, true, t)
        }
        Parsed::Failed(_) => SnapshotDTO::failed(provider, true, run_failure("claude", &out)),
    }
}

fn from_status_line(ctx: &Ctx) -> Option<SnapshotDTO> {
    let file = ctx.opts.claude_status_line_file.as_deref()?;
    let mtime = activity::file_time(file)?;
    let mut text = String::new();
    fs::File::open(file)
        .ok()?
        .take(STATUS_LINE_CAP)
        .read_to_string(&mut text)
        .ok()?;
    let (usage, observed_at) = parse_status_line(&text, Some(mtime), ctx.now)?;
    let mut snap = SnapshotDTO::ok(ProviderId::Claude, observed_at.min(ctx.now));
    snap.installed = ctx.path.is_some();
    snap.five_hour = usage.five_hour.map(|w| w.normalized(ctx.now));
    snap.seven_day = usage.seven_day.map(|w| w.normalized(ctx.now));
    let previous = ctx.opts.previous.as_ref().filter(|p| p.has_usage());
    if previous
        .is_some_and(|p| p.observed_at > snap.observed_at || !keeps_limits(&snap, p, ctx.now))
    {
        return None;
    }
    Some(snap)
}

fn keeps_limits(fresh: &SnapshotDTO, previous: &SnapshotDTO, now: i64) -> bool {
    let open = |w: &Option<UsageWindow>| {
        w.as_ref()
            .is_some_and(|w| !w.source_expired && w.resets_at.is_none_or(|r| r > now))
    };
    [
        (&fresh.five_hour, &previous.five_hour),
        (&fresh.seven_day, &previous.seven_day),
    ]
    .into_iter()
    .all(|(new, old)| !open(old) || open(new))
}

fn stamp(value: &Value) -> Option<i64> {
    if let Some(text) = value.as_str() {
        return parse_iso_ms(text);
    }
    let n = value.as_f64().filter(|n| n.is_finite() && *n > 0.0)?;
    let ms = if n < SECONDS_BELOW { n * 1000.0 } else { n };
    Some(ms.round() as i64)
}

fn pick<'a>(obj: &'a Value, keys: &[&str]) -> Option<&'a Value> {
    keys.iter().find_map(|k| obj.get(*k))
}

fn status_window(limits: &Value, key: &str) -> Option<UsageWindow> {
    let w = limits.get(key)?;
    let pct = pick(w, &["used_percentage", "usedPercent"])?
        .as_f64()
        .filter(|p| p.is_finite() && (0.0..=100.0).contains(p))?;
    let resets = pick(w, &["resets_at", "resetsAt"]).and_then(stamp);
    Some(UsageWindow::new(pct, resets))
}

pub fn parse_status_line(
    text: &str,
    mtime_ms: Option<i64>,
    now: i64,
) -> Option<(ClaudeUsage, i64)> {
    let v: Value = serde_json::from_str(text).ok()?;
    let limits = v.get("rate_limits").filter(|l| l.is_object())?;
    let observed_at = pick(&v, &["observedAt", "observed_at"])
        .and_then(stamp)
        .or(mtime_ms)?;
    if observed_at > now + STATUS_LINE_AHEAD || now - observed_at > STATUS_LINE_FRESH {
        return None;
    }
    let usage = ClaudeUsage {
        five_hour: status_window(limits, "five_hour"),
        seven_day: status_window(limits, "seven_day"),
        ..ClaudeUsage::default()
    };
    let open = |w: &Option<UsageWindow>| {
        w.as_ref()
            .is_some_and(|w| w.resets_at.is_none_or(|r| r > now))
    };
    (open(&usage.five_hour) || open(&usage.seven_day)).then_some((usage, observed_at))
}

pub fn is_auth_error(text: &str) -> bool {
    contains_any(text, AUTH_MARKERS)
}

pub fn parse_stream(text: &str, now: i64) -> Parsed<ClaudeUsage> {
    let mut report: Option<ClaudeUsage> = None;
    let mut turns = 0.0;
    let mut tokens = 0.0;
    let mut model_called = false;
    let mut texts: Vec<String> = Vec::new();
    for line in text.lines() {
        let Ok(v) = serde_json::from_str::<Value>(line.trim()) else {
            continue;
        };
        if v.get("subtype").and_then(Value::as_str) == Some("thinking_tokens") {
            model_called = true;
        }
        if v.get("type").and_then(Value::as_str) == Some("assistant")
            && let Some(message) = v.get("message")
        {
            let real_model = message
                .get("model")
                .and_then(Value::as_str)
                .is_some_and(|m| m != "<synthetic>");
            model_called |= real_model || spend(message).1 > 0.0;
        }
        if let Some(r) = v.get("usage_report") {
            let usage = parse_report(r);
            if !usage.is_empty() {
                report = Some(usage);
            }
        }
        if v.get("type").and_then(Value::as_str) == Some("result") {
            let (t, k) = spend(&v);
            turns += t;
            tokens += k;
            if let Some(s) = v.get("result").and_then(Value::as_str) {
                texts.push(s.to_string());
            }
        }
        if let Some(s) = v.get("local_command_source").and_then(Value::as_str) {
            texts.push(
                s.replace("<local-command-stdout>", "\n")
                    .replace("</local-command-stdout>", "\n"),
            );
        }
    }
    if tokens > 0.0 || model_called {
        return Parsed::ModelSuspected;
    }
    if is_auth_error(text) {
        return Parsed::Failed(Trouble::auth(
            "Claude Code is not signed in (run: claude auth login)",
        ));
    }
    if turns > 0.0 {
        return Parsed::ModelSuspected;
    }
    if let Some(report) = report {
        return Parsed::Ok(report);
    }
    texts
        .iter()
        .map(|t| parse_usage_text(t, now))
        .find(|u| !u.is_empty())
        .map_or_else(
            || Parsed::Failed(Trouble::transient("Claude Code did not report its usage")),
            Parsed::Ok,
        )
}

fn parse_report(report: &Value) -> ClaudeUsage {
    let mut out = ClaudeUsage::default();
    let limits = report
        .pointer("/rate_limits/limits")
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or_default();
    for l in limits {
        let Some(pct) = l
            .get("percent")
            .and_then(Value::as_f64)
            .filter(|p| p.is_finite())
        else {
            continue;
        };
        let resets = l
            .get("resets_at")
            .and_then(Value::as_str)
            .and_then(parse_iso_ms);
        let w = UsageWindow::new(pct, resets);
        match l.get("kind").and_then(Value::as_str) {
            Some("session") => out.five_hour = Some(w),
            Some("weekly_all") => out.seven_day = Some(w),
            Some("weekly_scoped")
                if l.get("is_active").and_then(Value::as_bool) != Some(false)
                    && out
                        .model_weekly
                        .as_ref()
                        .is_none_or(|b| pct > b.used_percent) =>
            {
                out.model_weekly = Some(UsageWindow {
                    label: scoped_label(l),
                    ..w
                });
            }
            _ => {}
        }
    }
    if let Some(eu) = report.pointer("/rate_limits/extra_usage")
        && eu.get("is_enabled").and_then(Value::as_bool) == Some(true)
    {
        let num = |k: &str| eu.get(k).and_then(Value::as_f64).filter(|n| n.is_finite());
        let pct = match (
            num("utilization"),
            num("used_credits"),
            num("monthly_limit"),
        ) {
            (Some(u), _, _) if u >= 0.0 => Some(u),
            (_, Some(used), Some(limit)) if used >= 0.0 && limit > 0.0 => {
                Some(used / limit * 100.0)
            }
            _ => None,
        };
        if let Some(p) = pct {
            let resets = eu
                .get("resets_at")
                .and_then(Value::as_str)
                .and_then(parse_iso_ms);
            out.extra_usage = Some(UsageWindow::new(
                (p.clamp(0.0, 100.0) * 10.0).round() / 10.0,
                resets,
            ));
        }
    }
    out
}

fn scoped_label(l: &Value) -> Option<String> {
    fn s(v: Option<&Value>) -> Option<&str> {
        v.and_then(Value::as_str).filter(|s| !s.is_empty())
    }
    let scope = l.get("scope");
    let raw = s(l.get("model_name"))
        .or_else(|| s(l.get("label")))
        .or_else(|| s(scope))
        .or_else(|| {
            let scope = scope?;
            s(scope.get("model_name"))
                .or_else(|| s(scope.get("label")))
                .or_else(|| s(scope.get("name")))
        })?;
    clean_label(raw)
}

fn clean_label(raw: &str) -> Option<String> {
    let mut label = raw.trim();
    for suffix in [" only", " models", " model"] {
        let cut = label.len().saturating_sub(suffix.len());
        if cut > 0
            && let (Some(head), Some(tail)) = (label.get(..cut), label.get(cut..))
            && tail.eq_ignore_ascii_case(suffix)
        {
            label = head.trim_end();
        }
    }
    let squashed: String = label.chars().filter(|c| c.is_alphanumeric()).collect();
    if label.is_empty()
        || squashed.eq_ignore_ascii_case("allmodels")
        || squashed.eq_ignore_ascii_case("all")
    {
        None
    } else {
        Some(label.to_string())
    }
}

#[derive(Clone, PartialEq)]
enum Section {
    Session,
    Week,
    Scoped(Option<String>),
    Extra,
}

pub fn parse_usage_text(text: &str, now: i64) -> ClaudeUsage {
    let mut entries: Vec<(Section, Option<f64>, Option<i64>)> = Vec::new();
    for line in text.lines() {
        if let Some(section) = section_of(line) {
            entries.push((section, None, None));
        }
        let Some((_, pct, reset)) = entries.last_mut() else {
            continue;
        };
        if pct.is_none() {
            *pct = percent_used(line);
        }
        if reset.is_none() {
            *reset = find_ci(line, "resets").and_then(|i| parse_reset_phrase(&line[i + 6..], now));
        }
    }
    let mut out = ClaudeUsage::default();
    for (section, pct, reset) in entries {
        let Some(pct) = pct else {
            continue;
        };
        let w = UsageWindow::new(pct, reset);
        match section {
            Section::Session => out.five_hour = Some(w),
            Section::Week => out.seven_day = Some(w),
            Section::Scoped(label) => {
                if out
                    .model_weekly
                    .as_ref()
                    .is_none_or(|b| pct > b.used_percent)
                {
                    out.model_weekly = Some(UsageWindow { label, ..w });
                }
            }
            Section::Extra => out.extra_usage = Some(w),
        }
    }
    out
}

fn section_of(line: &str) -> Option<Section> {
    if find_ci(line, "current session").is_some() {
        return Some(Section::Session);
    }
    if find_ci(line, "extra usage").is_some() {
        return Some(Section::Extra);
    }
    let i = find_ci(line, "current week")?;
    let rest = &line[i..];
    let scope = rest
        .find('(')
        .and_then(|o| rest[o + 1..].find(')').map(|c| &rest[o + 1..o + 1 + c]));
    match scope.map(clean_label) {
        Some(Some(label)) => Some(Section::Scoped(Some(label))),
        _ => Some(Section::Week),
    }
}

fn percent_used(line: &str) -> Option<f64> {
    let i = find_ci(line, "% used")?;
    let head = &line[..i];
    let start = head
        .rfind(|c: char| !(c.is_ascii_digit() || c == '.'))
        .map_or(0, |p| {
            p + head[p..].chars().next().map_or(1, char::len_utf8)
        });
    head[start..].parse().ok()
}

fn find_ci(hay: &str, needle: &str) -> Option<usize> {
    let n = needle.len();
    hay.as_bytes()
        .windows(n)
        .position(|w| w.eq_ignore_ascii_case(needle.as_bytes()))
}

pub fn parse_reset_phrase(phrase: &str, now: i64) -> Option<i64> {
    let (body, tz_name) = match phrase.find('(') {
        Some(open) => {
            let close = phrase[open..].find(')').map_or(phrase.len(), |c| open + c);
            (&phrase[..open], Some(phrase[open + 1..close].trim()))
        }
        None => (phrase, None),
    };
    let tz = tz_name
        .and_then(|n| TimeZone::get(n).ok())
        .unwrap_or_else(TimeZone::system);
    let tokens: Vec<String> = body
        .split(|c: char| c == ',' || c.is_whitespace())
        .filter(|t| !t.is_empty())
        .map(str::to_ascii_lowercase)
        .collect();
    let mut month = None;
    let mut day = None;
    let mut year = None;
    let mut time = None;
    for (i, tok) in tokens.iter().enumerate() {
        let next = tokens.get(i + 1).map(String::as_str);
        if month.is_none()
            && let Some(m) = month_of(tok)
        {
            month = Some(m);
        } else if tok.bytes().all(|b| b.is_ascii_digit()) {
            let n: i32 = tok.parse().ok()?;
            if tok.len() == 4 {
                year = Some(i16::try_from(n).ok()?);
            } else if matches!(next, Some("am" | "pm")) && time.is_none() {
                time = clock(&format!("{tok}{}", next.unwrap_or_default()));
            } else if month.is_some() && day.is_none() && (1..=31).contains(&n) {
                day = Some(n as i8);
            }
        } else if time.is_none() {
            time = clock(tok);
        }
    }
    let now_ts = Timestamp::from_millisecond(now).ok()?;
    let today = tz.to_datetime(now_ts).date();
    let (hour, minute) = time.unwrap_or((0, 0));
    let dates: Vec<Date> = match (month, day) {
        (Some(m), Some(d)) => {
            let years = match year {
                Some(y) => vec![y],
                None => vec![today.year() - 1, today.year(), today.year() + 1],
            };
            years
                .into_iter()
                .filter_map(|y| Date::new(y, m, d).ok())
                .collect()
        }
        (None, None) if time.is_some() => {
            [today.yesterday().ok(), Some(today), today.tomorrow().ok()]
                .into_iter()
                .flatten()
                .collect()
        }
        _ => return None,
    };
    dates
        .into_iter()
        .filter_map(|d| tz.to_timestamp(d.at(hour, minute, 0, 0)).ok())
        .map(Timestamp::as_millisecond)
        .min_by_key(|ms| (ms - now).abs())
}

fn month_of(tok: &str) -> Option<i8> {
    const MONTHS: [&str; 12] = [
        "jan", "feb", "mar", "apr", "may", "jun", "jul", "aug", "sep", "oct", "nov", "dec",
    ];
    let word = tok.trim_end_matches('.');
    if word.len() < 3 || !word.bytes().all(|b| b.is_ascii_alphabetic()) {
        return None;
    }
    MONTHS
        .iter()
        .position(|m| word.starts_with(m))
        .map(|i| i as i8 + 1)
}

fn clock(tok: &str) -> Option<(i8, i8)> {
    let (digits, meridiem) = if let Some(d) = tok.strip_suffix("am") {
        (d, Some(false))
    } else if let Some(d) = tok.strip_suffix("pm") {
        (d, Some(true))
    } else {
        (tok, None)
    };
    if meridiem.is_none() && !digits.contains(':') {
        return None;
    }
    let (h, m) = digits.split_once(':').unwrap_or((digits, "0"));
    let mut hour: i8 = h.parse().ok()?;
    let minute: i8 = m.parse().ok()?;
    match meridiem {
        Some(_) if !(1..=12).contains(&hour) => return None,
        Some(true) if hour < 12 => hour += 12,
        Some(false) if hour == 12 => hour = 0,
        _ => {}
    }
    ((0..24).contains(&hour) && (0..60).contains(&minute)).then_some((hour, minute))
}
