use super::{Ctx, Parsed, contains_any, not_installed, parse_iso_ms, run_failure, spend};
use crate::model::{ProviderId, Slot, SnapshotDTO, Status, Trouble, TroubleSeverity, UsageWindow};
use crate::runner::Output;
use serde_json::Value;
use std::collections::BTreeMap;
use std::sync::{Mutex, OnceLock};
use std::time::Duration;

fn group_descriptions() -> &'static Mutex<BTreeMap<String, String>> {
    static MAP: OnceLock<Mutex<BTreeMap<String, String>>> = OnceLock::new();
    MAP.get_or_init(|| Mutex::new(BTreeMap::new()))
}

pub fn group_description(group: &str) -> Option<String> {
    group_descriptions()
        .lock()
        .ok()
        .and_then(|m| m.get(group).cloned())
}

const USAGE_ARGS: &[&str] = &["usage", "--json"];
const LEGACY_ARGS: &[&str] = &[
    "--print",
    "/usage",
    "--print-timeout",
    "20s",
    "--output-format",
    "json",
];
const TIMEOUT: Duration = Duration::from_secs(30);
const AUTH_MARKERS: &[&str] = &[
    "not logged in",
    "not signed in",
    "sign in",
    "login required",
    "unauthenticated",
    "authentication failed",
    "agy login",
];
const LEGACY_MARKERS: &[&str] = &[
    "unknown command",
    "unrecognized subcommand",
    "invalid command",
    "unexpected argument 'usage",
    "unexpected argument \"usage",
    "unexpected argument `usage",
    "unexpected argument usage",
];

pub(crate) fn read(ctx: &Ctx) -> SnapshotDTO {
    let provider = ProviderId::Antigravity;
    let Some(path) = ctx.path else {
        return not_installed(provider, "Antigravity CLI (agy)");
    };
    let run = |args: &[&str]| {
        ctx.run(
            &ctx.request(path, args, TIMEOUT)
                .env("AGY_CLI_DISABLE_AUTO_UPDATE", "true"),
        )
    };
    let mut out = match run(USAGE_ARGS) {
        Ok(out) => out,
        Err(t) => return SnapshotDTO::failed(provider, true, t),
    };
    let first = parse_usage(&out.stdout, ctx.now);
    if !matches!(first, Parsed::Ok(_)) && needs_legacy_args(&out.text()) {
        out = match run(LEGACY_ARGS) {
            Ok(out) => out,
            Err(t) => return SnapshotDTO::failed(provider, true, t),
        };
    }
    finish(ctx, &out, parse_usage(&out.stdout, ctx.now))
}

fn finish(ctx: &Ctx, out: &Output, parsed: Parsed<Vec<Slot>>) -> SnapshotDTO {
    let provider = ProviderId::Antigravity;
    match parsed {
        Parsed::Ok(slots) => {
            let mut snap = SnapshotDTO::ok(provider, ctx.now);
            snap.slots = slots;
            snap
        }
        Parsed::ModelSuspected => SnapshotDTO::failed(provider, true, ctx.engage_lock()),
        Parsed::Failed(_) if is_auth_error(&out.text()) => {
            SnapshotDTO::failed(provider, true, signed_out())
        }
        Parsed::Failed(t) if out.success() || t.severity == TroubleSeverity::Auth => {
            SnapshotDTO::failed(provider, true, t)
        }
        Parsed::Failed(_) => SnapshotDTO::failed(provider, true, run_failure("agy", out)),
    }
}

pub fn is_auth_error(text: &str) -> bool {
    contains_any(text, AUTH_MARKERS)
}

pub fn needs_legacy_args(text: &str) -> bool {
    contains_any(text, LEGACY_MARKERS)
}

fn signed_out() -> Trouble {
    Trouble::auth("Antigravity CLI is not signed in (run: agy login)")
}

pub fn parse_usage(text: &str, now: i64) -> Parsed<Vec<Slot>> {
    let Ok(out) = serde_json::from_str::<Value>(text.trim()) else {
        if is_auth_error(text) {
            return Parsed::Failed(signed_out());
        }
        return Parsed::Failed(Trouble::transient("agy returned non-JSON output"));
    };
    let (turns, tokens) = spend(&out);
    if turns > 0.0 || tokens > 0.0 {
        return Parsed::ModelSuspected;
    }
    let status = out.get("status").and_then(Value::as_str);
    let groups = out
        .pointer("/command/data/groups")
        .or_else(|| {
            out.get("groups")
                .filter(|_| status.is_none_or(|s| s == "SUCCESS"))
        })
        .and_then(Value::as_array);
    let groups = match groups {
        Some(groups) if status.is_none_or(|s| s == "SUCCESS") => groups,
        _ => {
            let detail = ["error", "message"]
                .iter()
                .filter_map(|k| out.get(*k).and_then(Value::as_str))
                .collect::<Vec<_>>()
                .join(" ");
            if is_auth_error(&detail) {
                return Parsed::Failed(signed_out());
            }
            return Parsed::Failed(Trouble::transient(format!(
                "agy usage unavailable ({})",
                status.unwrap_or("unknown")
            )));
        }
    };
    let slots: Vec<Slot> = groups
        .iter()
        .filter_map(|g| {
            let group = g.get("name").and_then(Value::as_str)?.to_string();
            if let Some(desc) = g.get("description").and_then(Value::as_str)
                && let Ok(mut map) = group_descriptions().lock()
            {
                map.insert(group.clone(), desc.to_string());
            }
            let buckets = g.get("buckets").and_then(Value::as_array);
            let bucket = |window: &str| {
                buckets?
                    .iter()
                    .find(|b| b.get("window").and_then(Value::as_str) == Some(window))
                    .and_then(|b| bucket_window(b, now))
            };
            Some(Slot {
                five_hour: bucket("5h"),
                seven_day: bucket("weekly"),
                group,
            })
        })
        .collect();
    if slots.is_empty() {
        return Parsed::Failed(Trouble {
            status: Status::NoData,
            severity: TroubleSeverity::Transient,
            message: "agy reported no model groups".into(),
        });
    }
    Parsed::Ok(slots)
}

fn bucket_window(b: &Value, now: i64) -> Option<UsageWindow> {
    let field = |a: &str, c: &str| b.get(a).or_else(|| b.get(c));
    let remaining = field("remaining_fraction", "remainingFraction")
        .and_then(Value::as_f64)
        .filter(|r| r.is_finite())?;
    let resets = field("reset_time", "resetTime")
        .and_then(Value::as_str)
        .and_then(parse_iso_ms);
    Some(UsageWindow::new((1.0 - remaining) * 100.0, resets).normalized(now))
}
