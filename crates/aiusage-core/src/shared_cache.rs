use crate::discover;
use crate::model::{Amount, ProviderId, SnapshotDTO, UsageWindow};
use crate::providers::{Ctx, Parsed, antigravity, parse_iso_ms};
use serde_json::{Value, json};
use std::collections::BTreeSet;
use std::fs::{self, Metadata, OpenOptions};
use std::io::Read;
use std::path::{Path, PathBuf};

const DIR: &str = ".streamdeck-aiusage";
const CAP: u64 = 256 * 1024;
const FRESH: i64 = 5 * 60_000;
const SECONDS_BELOW: f64 = 10_000_000_000.0;
const LABEL_CHARS: usize = 40;
const GROUP_CHARS: usize = 128;
const MAX_AHEAD: i64 = 366 * 24 * 60 * 60_000;
const MAX_CREDITS: f64 = ((1_u64 << 53) - 1) as f64 / 100.0;

pub fn default_dir() -> Option<PathBuf> {
    discover::home()
        .filter(|h| h.is_absolute())
        .map(|h| h.join(DIR))
}

fn file_name(provider: ProviderId) -> &'static str {
    match provider {
        ProviderId::Claude => "claude-rate-limits.json",
        ProviderId::Codex => "codex-limits.json",
        ProviderId::Antigravity => "antigravity-groups.json",
        ProviderId::Kiro => "kiro-credits.json",
        ProviderId::Opencode => "opencode-limits.json",
    }
}

fn account_vars(provider: ProviderId) -> &'static [&'static str] {
    match provider {
        ProviderId::Claude => &[
            "CLAUDE_CONFIG_DIR",
            "ANTHROPIC_API_KEY",
            "ANTHROPIC_AUTH_TOKEN",
        ],
        ProviderId::Codex => &["CODEX_HOME"],
        ProviderId::Antigravity => &["ANTIGRAVITY_CLI_PATH"],
        ProviderId::Kiro => &["KIRO_HOME", "KIRO_API_KEY"],
        ProviderId::Opencode => &["XDG_DATA_HOME", "XDG_CONFIG_HOME", "OPENCODE_CONFIG_DIR"],
    }
}

pub(crate) fn read(ctx: &Ctx) -> Option<SnapshotDTO> {
    let dir = ctx.opts.shared_cache_dir.as_deref()?;
    let provider = ctx.provider;
    if ctx.opts.manual
        || ctx.opts.custom_paths.contains_key(&provider)
        || account_vars(provider)
            .iter()
            .any(|k| std::env::var_os(k).is_some_and(|v| !v.is_empty()))
        || crate::locks::is_locked(provider)
    {
        return None;
    }
    let mut snap = load(provider, dir, ctx.now)?;
    let previous = ctx.opts.previous.as_ref().filter(|p| p.has_usage());
    if previous.is_some_and(|p| p.observed_at >= snap.observed_at || !covers(&snap, p)) {
        return None;
    }
    snap.installed = ctx.path.is_some();
    Some(snap)
}

fn covers(fresh: &SnapshotDTO, previous: &SnapshotDTO) -> bool {
    let kept =
        |new: &Option<UsageWindow>, old: &Option<UsageWindow>| old.is_none() || new.is_some();
    kept(&fresh.five_hour, &previous.five_hour)
        && kept(&fresh.seven_day, &previous.seven_day)
        && kept(&fresh.model_weekly, &previous.model_weekly)
        && kept(&fresh.extra_usage, &previous.extra_usage)
        && kept(&fresh.monthly, &previous.monthly)
        && previous.slots.iter().all(|old| {
            fresh.slots.iter().any(|new| {
                new.group == old.group
                    && kept(&new.five_hour, &old.five_hour)
                    && kept(&new.seven_day, &old.seven_day)
            })
        })
}

pub fn load(provider: ProviderId, dir: &Path, now: i64) -> Option<SnapshotDTO> {
    let root: Value = serde_json::from_str(&read_plain(dir, file_name(provider))?).ok()?;
    let root_at = match provider {
        ProviderId::Claude => seconds(root.get("observed_at")?)?,
        _ => root.get("at")?.as_i64()?,
    };
    if root_at <= 0 || root_at > now || now - root_at > FRESH {
        return None;
    }
    let mut snap = SnapshotDTO::ok(provider, root_at);
    if provider == ProviderId::Claude {
        claude(&root, now, &mut snap)?;
    } else {
        let value = root.get("value")?;
        match provider {
            ProviderId::Codex => limits(value, now, &mut snap, false)?,
            ProviderId::Opencode => limits(value, now, &mut snap, true)?,
            ProviderId::Kiro => snap.monthly = Some(credits(value, now)?),
            ProviderId::Antigravity => snap.slots = groups(value, now)?,
            ProviderId::Claude => return None,
        }
    }
    Some(snap)
}

#[cfg(windows)]
fn is_link(meta: &Metadata) -> bool {
    use std::os::windows::fs::MetadataExt;
    const REPARSE_POINT: u32 = 0x0000_0400;
    meta.file_type().is_symlink() || meta.file_attributes() & REPARSE_POINT != 0
}

#[cfg(not(windows))]
fn is_link(meta: &Metadata) -> bool {
    meta.file_type().is_symlink()
}

fn read_plain(dir: &Path, name: &str) -> Option<String> {
    let folder = fs::symlink_metadata(dir).ok()?;
    if is_link(&folder) || !folder.is_dir() {
        return None;
    }
    let path = dir.join(name);
    let plain = |m: &Metadata| !is_link(m) && m.is_file() && m.len() <= CAP;
    if !plain(&fs::symlink_metadata(&path).ok()?) {
        return None;
    }
    let mut options = OpenOptions::new();
    options.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK);
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        const OPEN_REPARSE_POINT: u32 = 0x0020_0000;
        options.custom_flags(OPEN_REPARSE_POINT);
    }
    let file = options.open(&path).ok()?;
    if !plain(&file.metadata().ok()?) {
        return None;
    }
    let mut text = String::new();
    file.take(CAP + 1).read_to_string(&mut text).ok()?;
    (text.len() as u64 <= CAP).then_some(text)
}

fn seconds(value: &Value) -> Option<i64> {
    let n = value.as_f64().filter(|n| *n > 0.0 && *n < SECONDS_BELOW)?;
    Some((n * 1000.0).round() as i64)
}

fn optional<'a>(obj: &'a Value, key: &str) -> Option<&'a Value> {
    obj.get(key).filter(|v| !v.is_null())
}

fn percent(value: &Value) -> Option<f64> {
    value.as_f64().filter(|p| (0.0..=100.0).contains(p))
}

fn ahead(value: Option<i64>, now: i64) -> Option<i64> {
    value.filter(|&r| r > now && r - now <= MAX_AHEAD)
}

fn claude_window(root: &Value, key: &str, now: i64) -> Option<Option<UsageWindow>> {
    let Some(w) = optional(root, key) else {
        return Some(None);
    };
    let used = percent(w.get("used_percentage")?)?;
    let resets = match optional(w, "resets_at") {
        Some(v) => Some(ahead(seconds(v), now)?),
        None => None,
    };
    let label = match optional(w, "label") {
        Some(v) => {
            let text = v.as_str()?.trim();
            if text.chars().count() > LABEL_CHARS || text.chars().any(char::is_control) {
                return None;
            }
            (!text.is_empty()).then(|| text.to_string())
        }
        None => None,
    };
    Some(Some(UsageWindow {
        label,
        ..UsageWindow::new(used, resets)
    }))
}

fn claude(root: &Value, now: i64, snap: &mut SnapshotDTO) -> Option<()> {
    snap.five_hour = claude_window(root, "five_hour", now)?;
    snap.seven_day = claude_window(root, "seven_day", now)?;
    snap.model_weekly = claude_window(root, "model_weekly", now)?;
    snap.extra_usage = claude_window(root, "extra_usage", now)?;
    (snap.five_hour.is_some() || snap.seven_day.is_some()).then_some(())
}

fn reset_ms(obj: &Value, now: i64) -> Option<Option<i64>> {
    match optional(obj, "resetsAt") {
        Some(v) => Some(Some(ahead(v.as_i64(), now)?)),
        None => Some(None),
    }
}

fn limits(value: &Value, now: i64, snap: &mut SnapshotDTO, monthly: bool) -> Option<()> {
    let window = |key: &str| -> Option<Option<UsageWindow>> {
        let Some(w) = optional(value, key) else {
            return Some(None);
        };
        let used = percent(w.get("usedPercent")?)?;
        Some(Some(UsageWindow::new(used, reset_ms(w, now)?)))
    };
    snap.five_hour = window("fiveHour")?;
    snap.seven_day = window("sevenDay")?;
    if monthly {
        snap.monthly = window("monthly")?;
    }
    snap.has_usage().then_some(())
}

fn credits(value: &Value, now: i64) -> Option<UsageWindow> {
    let used = value.get("used")?.as_f64()?;
    let total = value.get("total")?.as_f64()?;
    if !(total > 0.0 && total <= MAX_CREDITS && (0.0..=total).contains(&used)) {
        return None;
    }
    Some(UsageWindow {
        amount: Some(Amount { used, total }),
        ..UsageWindow::new(used / total * 100.0, reset_ms(value, now)?)
    })
}

fn either<'a>(obj: &'a Value, snake: &str, camel: &str) -> Option<&'a Value> {
    obj.get(snake).or_else(|| obj.get(camel))
}

fn storable(name: &str) -> bool {
    !name.is_empty()
        && name == name.trim()
        && name.chars().count() <= GROUP_CHARS
        && !name.chars().any(char::is_control)
}

fn groups(value: &Value, now: i64) -> Option<Vec<crate::model::Slot>> {
    let mut names = BTreeSet::new();
    for group in value.as_array()? {
        let name = group.get("name")?.as_str()?;
        if !storable(name) || !names.insert(name) {
            return None;
        }
        let mut windows = BTreeSet::new();
        for bucket in group.get("buckets")?.as_array()? {
            let window = bucket.get("window")?.as_str()?;
            either(bucket, "remaining_fraction", "remainingFraction")?
                .as_f64()
                .filter(|r| (0.0..=1.0).contains(r))?;
            if let Some(reset) = either(bucket, "reset_time", "resetTime").filter(|v| !v.is_null())
            {
                ahead(reset.as_str().and_then(parse_iso_ms), now)?;
            }
            if matches!(window, "5h" | "weekly") && !windows.insert(window) {
                return None;
            }
        }
        if windows.is_empty() {
            return None;
        }
    }
    match antigravity::parse_usage(&json!({"groups": value}).to_string(), now) {
        Parsed::Ok(slots) => Some(slots),
        _ => None,
    }
}
