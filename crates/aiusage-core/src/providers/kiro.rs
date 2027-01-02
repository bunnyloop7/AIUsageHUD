use super::{Ctx, Parsed, contains_any, not_installed, run_failure};
use crate::model::{Amount, ProviderId, SnapshotDTO, Trouble, UsageWindow};
use crate::redact::strip_ansi;
use jiff::Timestamp;
use jiff::civil::Date;
use jiff::tz::TimeZone;
use std::time::Duration;

const WHOAMI_TIMEOUT: Duration = Duration::from_secs(15);
const USAGE_TIMEOUT: Duration = Duration::from_secs(45);
const V2_ARGS: &[&str] = &["chat", "--no-interactive", "--v2", "/usage"];
const PLAIN_ARGS: &[&str] = &["chat", "--no-interactive", "/usage"];
const SIGNED_OUT: &[&str] = &[
    "not logged in",
    "not signed in",
    "please log in",
    "please login",
    "login required",
];
const OFFLINE: &[&str] = &[
    "dispatch failure",
    "failed to connect",
    "connection refused",
    "connection reset",
    "connection error",
    "error sending request",
    "dns error",
    "network error",
    "network is unreachable",
];

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Credits {
    pub used: f64,
    pub total: f64,
    pub resets_at: i64,
}

pub(crate) fn read(ctx: &Ctx) -> SnapshotDTO {
    let provider = ProviderId::Kiro;
    let Some(path) = ctx.path else {
        return not_installed(provider, "Kiro CLI (kiro-cli)");
    };
    let failed = |t: Trouble| SnapshotDTO::failed(provider, true, t);
    let who = match ctx.run(&ctx.request(path, &["whoami"], WHOAMI_TIMEOUT)) {
        Ok(out) => out,
        Err(t) => return failed(t),
    };
    if contains_any(&who.text(), SIGNED_OUT) {
        return failed(Trouble::auth(
            "Kiro CLI is not signed in (run: kiro-cli login)",
        ));
    }
    if !who.success() {
        return failed(run_failure("kiro-cli whoami", &who));
    }
    let mut out = match ctx.run(&ctx.request(path, V2_ARGS, USAGE_TIMEOUT)) {
        Ok(out) => out,
        Err(t) => return failed(t),
    };
    if !out.success() && !out.timed_out && rejects_v2(&out.text()) {
        out = match ctx.run(&ctx.request(path, PLAIN_ARGS, USAGE_TIMEOUT)) {
            Ok(out) => out,
            Err(t) => return failed(t),
        };
    }
    match parse_usage(&out.text(), ctx.now) {
        Parsed::Ok(c) => {
            let mut snap = SnapshotDTO::ok(provider, ctx.now);
            snap.monthly = Some(credits_window(c, ctx.now));
            snap
        }
        Parsed::Failed(t) => failed(t),
        Parsed::ModelSuspected
            if !out.success()
                && !out.timed_out
                && !out.cancelled
                && contains_any(&out.text(), OFFLINE) =>
        {
            failed(Trouble::transient("Kiro is not reachable"))
        }
        Parsed::ModelSuspected if out.cancelled => failed(run_failure("kiro-cli chat", &out)),
        Parsed::ModelSuspected => failed(ctx.engage_lock()),
    }
}

pub fn credits_window(c: Credits, now: i64) -> UsageWindow {
    UsageWindow {
        used_percent: (c.used / c.total * 100.0).clamp(0.0, 100.0),
        resets_at: (c.resets_at > now).then_some(c.resets_at),
        label: None,
        amount: Some(Amount {
            used: c.used,
            total: c.total,
        }),
        reset_seen_at: None,
        source_expired: c.resets_at <= now,
    }
}

pub fn rejects_v2(text: &str) -> bool {
    text.lines().any(|line| {
        let lower = line.to_lowercase();
        lower.find("--v2").is_some_and(|at| {
            let head = &lower[..at];
            ["unexpected", "unrecognized", "unknown"]
                .iter()
                .any(|w| head.contains(w))
        })
    })
}

pub fn parse_usage(output: &str, now: i64) -> Parsed<Credits> {
    let text = strip_ansi(output);
    let lower = text.to_lowercase();
    let resets_at = parse_reset(&lower, now);
    if let (Some((used, total)), Some(resets_at)) = (covered_in_plan(&lower), resets_at)
        && used.is_finite()
        && total > 0.0
    {
        return Parsed::Ok(Credits {
            used,
            total,
            resets_at,
        });
    }
    if lower.contains("estimated usage") && credits_used_only(&lower) {
        return Parsed::Failed(Trouble::unsupported(
            "this Kiro plan reports no credit limit",
        ));
    }
    Parsed::ModelSuspected
}

fn number(text: &str) -> Option<f64> {
    let t = text.trim().replace(',', "");
    if t.is_empty() || !t.bytes().all(|b| b.is_ascii_digit() || b == b'.') {
        return None;
    }
    t.parse().ok()
}

fn covered_in_plan(lower: &str) -> Option<(f64, f64)> {
    let end = lower.find("covered in plan")?;
    let open = lower[..end].rfind('(')?;
    let close = lower[end..].find(')')? + end;
    if !lower[end + "covered in plan".len()..close]
        .trim()
        .is_empty()
    {
        return None;
    }
    let (used, total) = lower[open + 1..end].split_once(" of ")?;
    Some((number(used)?, number(total)?))
}

fn credits_used_only(lower: &str) -> bool {
    lower.match_indices("credits (").any(|(i, m)| {
        let rest = &lower[i + m.len()..];
        rest.find(" used)")
            .is_some_and(|end| number(&rest[..end]).is_some())
    })
}

fn parse_reset(lower: &str, now: i64) -> Option<i64> {
    let at = lower
        .find("resets on ")
        .map(|i| i + 10)
        .or_else(|| lower.find("reset on ").map(|i| i + 9))?;
    let token: String = lower[at..]
        .chars()
        .take_while(|c| c.is_ascii_digit() || *c == '-' || *c == '/')
        .collect();
    let utc = |d: Date| {
        TimeZone::UTC
            .to_timestamp(d.at(0, 0, 0, 0))
            .ok()
            .map(Timestamp::as_millisecond)
    };
    let parts: Vec<&str> = token.split(['-', '/']).collect();
    match (token.contains('-'), parts.as_slice()) {
        (true, [y, m, d]) if y.len() == 4 => {
            utc(Date::new(y.parse().ok()?, m.parse().ok()?, d.parse().ok()?).ok()?)
        }
        (false, [m, d]) if m.len() <= 2 && d.len() <= 2 => {
            let (m, d): (i8, i8) = (m.parse().ok()?, d.parse().ok()?);
            let year = TimeZone::UTC
                .to_datetime(Timestamp::from_millisecond(now).ok()?)
                .year();
            let this = utc(Date::new(year, m, d).ok()?)?;
            if this + 24 * 3600 * 1000 > now {
                Some(this)
            } else {
                utc(Date::new(year + 1, m, d).ok()?)
            }
        }
        _ => None,
    }
}
