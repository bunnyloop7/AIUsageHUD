use super::{Ctx, contains_any, not_installed, run_failure};
use crate::model::{ProviderId, SnapshotDTO, Trouble, UsageWindow};
use serde_json::Value;
use std::time::Duration;

const SHORT_TIMEOUT: Duration = Duration::from_secs(15);
const API_TIMEOUT: Duration = Duration::from_secs(45);
const OPERATION: &str = "experimental.usage.limits";
const FIVE_HOURS_MS: i64 = 5 * 3600 * 1000;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct OpencodeLimits {
    pub five_hour: Option<UsageWindow>,
    pub seven_day: Option<UsageWindow>,
    pub monthly: Option<UsageWindow>,
}

pub(crate) fn read(ctx: &Ctx) -> SnapshotDTO {
    let provider = ProviderId::Opencode;
    let Some(path) = ctx.path else {
        return not_installed(provider, "OpenCode CLI (opencode)");
    };
    let failed = |t: Trouble| SnapshotDTO::failed(provider, true, t);
    let version = match ctx.run(&ctx.request(path, &["--version"], SHORT_TIMEOUT)) {
        Ok(out) => out,
        Err(t) => return failed(t),
    };
    let major = parse_major_version(&version.text());
    let Some(major) = major.filter(|_| version.success()) else {
        return failed(run_failure("opencode --version", &version));
    };
    if major < 2 {
        return failed(Trouble::unsupported("OpenCode CLI 2 or later is needed"));
    }
    if !ctx.opts.manual {
        let service = match ctx.run(&ctx.request(path, &["service", "status"], SHORT_TIMEOUT)) {
            Ok(out) => out,
            Err(t) => return failed(t),
        };
        if !service.success() {
            return failed(run_failure("opencode service status", &service));
        }
        if !service_running(&service.text()) {
            return failed(Trouble::setup(
                "the OpenCode background service is not running (a manual refresh starts it)",
            ));
        }
    }
    let limits = match ctx.run(&ctx.request(path, &["api", OPERATION], API_TIMEOUT)) {
        Ok(out) => out,
        Err(t) => return failed(t),
    };
    if contains_any(&limits.text(), &["operation not found"]) {
        return failed(Trouble::unsupported(
            "this OpenCode version does not report usage limits",
        ));
    }
    if !limits.success() {
        return failed(run_failure("opencode api", &limits));
    }
    match parse_limits(&limits.stdout, ctx.now) {
        Ok(l) => {
            let mut snap = SnapshotDTO::ok(provider, ctx.now);
            snap.five_hour = l.five_hour.map(|w| w.normalized(ctx.now));
            snap.seven_day = l.seven_day.map(|w| w.normalized(ctx.now));
            snap.monthly = l.monthly.map(|w| w.normalized(ctx.now));
            snap
        }
        Err(t) => failed(t),
    }
}

pub fn service_running(text: &str) -> bool {
    text.contains("http://") || text.contains("https://")
}

pub fn parse_major_version(text: &str) -> Option<u32> {
    let b = text.as_bytes();
    (0..b.len()).find_map(|i| {
        if !b[i].is_ascii_digit() || (i > 0 && (b[i - 1].is_ascii_digit() || b[i - 1] == b'.')) {
            return None;
        }
        let parts: Vec<&str> = text[i..]
            .split(|c: char| !(c.is_ascii_digit() || c == '.'))
            .next()?
            .split('.')
            .collect();
        (parts.len() >= 3 && parts[..3].iter().all(|p| !p.is_empty()))
            .then(|| parts[0].parse().ok())
            .flatten()
    })
}

pub fn parse_limits(stdout: &str, now: i64) -> Result<OpencodeLimits, Trouble> {
    let answer: Option<Value> = serde_json::from_str(stdout.trim()).ok();
    let data = answer
        .as_ref()
        .and_then(|a| a.as_object())
        .and_then(|a| a.get("data"));
    match data {
        Some(Value::Null) => {
            return Err(Trouble::auth(
                "OpenCode is not signed in (run: opencode auth login)",
            ));
        }
        Some(Value::Object(_)) => {}
        _ => {
            return Err(Trouble::transient(
                "OpenCode did not report its usage limits",
            ));
        }
    }
    let Some(go) = data.and_then(|d| d.get("go")).filter(|g| g.is_object()) else {
        return Err(Trouble::unsupported(
            "no OpenCode Go plan in this OpenCode workspace",
        ));
    };
    let meter = |key: &str| {
        let m = go.get(key)?;
        let pct = m
            .get("percent")
            .and_then(Value::as_f64)
            .filter(|p| p.is_finite())?;
        let limited = m.get("limited").and_then(Value::as_bool) == Some(true);
        let resets = m.get("resetsAt").and_then(Value::as_i64);
        Some(UsageWindow::new(if limited { 100.0 } else { pct }, resets))
    };
    let mut out = OpencodeLimits {
        five_hour: meter("rolling"),
        seven_day: meter("weekly"),
        monthly: meter("monthly"),
    };
    if out.five_hour.is_none() && out.seven_day.is_none() && out.monthly.is_none() {
        return Err(Trouble::transient("OpenCode reported no usable limits"));
    }
    if let Some(w) = out.five_hour.as_mut()
        && w.used_percent == 0.0
        && w.resets_at.unwrap_or(0) > now + FIVE_HOURS_MS - 60_000
    {
        w.resets_at = None;
    }
    Ok(out)
}
