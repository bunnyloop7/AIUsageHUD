use crate::discover;
use crate::model::{ProviderId, SnapshotDTO, Status};
use crate::providers::{antigravity, codex};
use crate::redact;
use crate::runner::{self, Request};
use crate::store::Store;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::hash_map::RandomState;
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::hash::{BuildHasher, Hasher};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

pub const RESET_PING_FILE: &str = "reset-ping.json";
const VERSION: u64 = 1;
const WINDOW_SHIFT_MS: i64 = 10 * 60_000;
/// Staggered 1-minute slots: Stream Deck fires at +1m, macOS AIUsageHUD at +2m, Windows AIUsageHUD at +3m.
pub const RESET_GRACE_MS: i64 = if cfg!(target_os = "macos") {
    120_000
} else {
    180_000
};
pub const MAX_RESET_AGE_MS: i64 = 30 * 60_000;
pub const MIN_PING_COOLDOWN_MS: i64 = 4 * 3_600_000;
const USER_PROMOTION_DELTA: f64 = 2.0;
const PING_TIMEOUT: Duration = Duration::from_secs(45);
const AGY_MODELS_TIMEOUT: Duration = Duration::from_secs(20);
const AGY_MODELS_CACHE_TTL: Duration = Duration::from_secs(3600);

pub const PING_WORDS: &[&str] = &[
    "hi", "hello", "hey", "no", "yes", "ok", "yo", "sup", "thanks", "cool", "nice", "good", "fine",
    "sure", "yup", "nope", "bye", "cheers", "ready", "check", "wave", "gm", "gn", "hola", "ciao",
    "aloha", "salut", "howdy", "morning", "evening", "ping", "test", "start", "go", "done",
    "great",
];

pub fn pick_ping_word() -> &'static str {
    let bits = RandomState::new().build_hasher().finish() as usize;
    PING_WORDS[bits % PING_WORDS.len()]
}

pub fn is_supported_provider(provider: ProviderId) -> bool {
    matches!(
        provider,
        ProviderId::Claude | ProviderId::Codex | ProviderId::Antigravity
    )
}

#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct PingTarget {
    pub key: String,
    pub provider: ProviderId,
    pub group: Option<String>,
}

impl PingTarget {
    fn from_key(key: &str) -> Option<PingTarget> {
        match key {
            "claude" => Some(PingTarget {
                key: key.to_string(),
                provider: ProviderId::Claude,
                group: None,
            }),
            "codex" => Some(PingTarget {
                key: key.to_string(),
                provider: ProviderId::Codex,
                group: None,
            }),
            _ => {
                let group = key.strip_prefix("antigravity|")?;
                if group.is_empty() {
                    return None;
                }
                Some(PingTarget {
                    key: key.to_string(),
                    provider: ProviderId::Antigravity,
                    group: Some(group.to_string()),
                })
            }
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PingOutcome {
    pub ok: bool,
    pub skipped: bool,
    pub model: Option<String>,
    pub detail: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Origin {
    User,
    Ping,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ArmedWindow {
    resets_at: i64,
    peak_used: f64,
    #[serde(default)]
    was_high: bool,
    origin: Origin,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    ping_baseline_used: Option<f64>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct TargetState {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    armed: Option<ArmedWindow>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    awaiting_ping_window_at: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    last_pinged_reset_at: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    last_ping_at: Option<i64>,
    #[serde(skip)]
    nudged_reset_at: Option<i64>,
}

#[derive(Serialize, Deserialize)]
struct PersistedFile {
    version: u64,
    targets: BTreeMap<String, TargetState>,
}

struct WindowSample {
    target: PingTarget,
    used_percent: f64,
    resets_at: Option<i64>,
    observed_at: Option<i64>,
    blocked: bool,
}

fn is_full(used: Option<f64>) -> bool {
    used.is_some_and(|p| p.is_finite() && p.round() >= 100.0)
}

fn extract_samples(snap: &SnapshotDTO) -> Vec<WindowSample> {
    if !is_supported_provider(snap.provider)
        || snap.status != Status::Ok
        || snap.stale
        || snap.locked
    {
        return Vec::new();
    }
    if snap.provider == ProviderId::Antigravity {
        let mut out = Vec::new();
        let mut seen = BTreeSet::new();
        for slot in &snap.slots {
            let Some(five) = slot.five_hour.as_ref() else {
                continue;
            };
            if slot.group.is_empty() || !seen.insert(slot.group.clone()) {
                continue;
            }
            let blocked = is_full(slot.seven_day.as_ref().map(|w| w.used_percent));
            out.push(WindowSample {
                target: PingTarget {
                    key: format!("antigravity|{}", slot.group),
                    provider: ProviderId::Antigravity,
                    group: Some(slot.group.clone()),
                },
                used_percent: five.used_percent,
                resets_at: five.resets_at,
                observed_at: snap.observed_at,
                blocked,
            });
        }
        return out;
    }
    let Some(five) = snap.five_hour.as_ref() else {
        return Vec::new();
    };
    let blocked = snap.blocked_by.is_some()
        || is_full(snap.seven_day.as_ref().map(|w| w.used_percent))
        || is_full(snap.monthly.as_ref().map(|w| w.used_percent));
    vec![WindowSample {
        target: PingTarget {
            key: snap.provider.as_str().to_string(),
            provider: snap.provider,
            group: None,
        },
        used_percent: five.used_percent,
        resets_at: five.resets_at,
        observed_at: snap.observed_at,
        blocked,
    }]
}

#[derive(Debug, Default)]
pub struct ResetPinger {
    targets: BTreeMap<String, TargetState>,
    in_flight: BTreeSet<String>,
    frozen: bool,
}

#[derive(Debug, Default)]
pub struct ObserveResult {
    pub trigger: Vec<PingTarget>,
    pub changed: bool,
}

impl ResetPinger {
    pub fn load(store: &Store) -> ResetPinger {
        let value = store
            .read(RESET_PING_FILE)
            .ok()
            .map(|text| text.and_then(|t| serde_json::from_str::<Value>(&t).ok()));
        let Some(value) = value else {
            return ResetPinger {
                frozen: true,
                ..ResetPinger::default()
            };
        };
        let frozen = value
            .as_ref()
            .and_then(|v| v.get("version"))
            .and_then(Value::as_u64)
            .is_some_and(|v| v > VERSION);
        let targets = value
            .and_then(|v| PersistedFile::deserialize(v).ok())
            .filter(|f| f.version == VERSION)
            .map(|f| f.targets)
            .unwrap_or_default();
        ResetPinger {
            targets,
            in_flight: BTreeSet::new(),
            frozen,
        }
    }

    pub fn save(&self, store: &Store) -> io::Result<()> {
        if self.frozen {
            return Ok(());
        }
        let file = PersistedFile {
            version: VERSION,
            targets: self.targets.clone(),
        };
        store.write(RESET_PING_FILE, &serde_json::to_vec(&file)?)
    }

    fn already_pinged(entry: &TargetState, reset_at: i64, now: i64) -> bool {
        if entry
            .last_pinged_reset_at
            .is_some_and(|last| last.abs_diff(reset_at) <= WINDOW_SHIFT_MS as u64)
        {
            return true;
        }
        if entry
            .last_ping_at
            .is_some_and(|last| now.saturating_sub(last) < MIN_PING_COOLDOWN_MS)
        {
            return true;
        }
        false
    }

    /// Earliest future timestamp (`armed.resets_at + RESET_GRACE_MS`) when a red-threshold 5-hour
    /// window needs a fresh 0-token poll so a green reset ping can fire promptly.
    pub fn next_due_at(&self, now: i64) -> Option<i64> {
        self.targets
            .iter()
            .filter_map(|(key, entry)| {
                let armed = entry.armed.as_ref()?;
                if armed.origin != Origin::User || !armed.was_high {
                    return None;
                }
                if now.saturating_sub(armed.resets_at) > MAX_RESET_AGE_MS {
                    return None;
                }
                if Self::already_pinged(entry, armed.resets_at, now)
                    || self.in_flight.contains(key)
                    || entry.nudged_reset_at == Some(armed.resets_at)
                {
                    return None;
                }
                Some(armed.resets_at.saturating_add(RESET_GRACE_MS))
            })
            .min()
    }

    /// Returns providers whose armed red-threshold 5-hour window has passed `resets_at + 30s` and
    /// marks them nudged once so the poller performs one fresh 0-token check.
    pub fn take_due_providers(&mut self, now: i64) -> Vec<ProviderId> {
        let mut out = Vec::new();
        for (key, entry) in &mut self.targets {
            let Some(armed) = entry.armed.as_ref() else {
                continue;
            };
            if armed.origin != Origin::User || !armed.was_high {
                continue;
            }
            if now < armed.resets_at.saturating_add(RESET_GRACE_MS) {
                continue;
            }
            if now.saturating_sub(armed.resets_at) > MAX_RESET_AGE_MS {
                continue;
            }
            if Self::already_pinged(entry, armed.resets_at, now)
                || self.in_flight.contains(key)
                || entry.nudged_reset_at == Some(armed.resets_at)
            {
                continue;
            }
            entry.nudged_reset_at = Some(armed.resets_at);
            if let Some(target) = PingTarget::from_key(key)
                && !out.contains(&target.provider)
            {
                out.push(target.provider);
            }
        }
        out
    }

    /// Processes a snapshot and returns any green-reset targets ready for a single ping.
    /// Callers MUST persist (`save`) BEFORE spawning the ping CLI for returned targets.
    pub fn observe(
        &mut self,
        snap: &SnapshotDTO,
        now: i64,
        enabled: bool,
        crit_at: f64,
    ) -> ObserveResult {
        let mut out = ObserveResult::default();
        let samples = extract_samples(snap);
        if samples.is_empty() {
            return out;
        }
        for sample in samples {
            let key = sample.target.key.clone();
            let entry = self.targets.entry(key.clone()).or_default();

            if entry
                .armed
                .as_ref()
                .is_some_and(|a| now.saturating_sub(a.resets_at) > MAX_RESET_AGE_MS)
            {
                entry.armed = None;
                out.changed = true;
            }

            if let Some(armed) = entry.armed.clone().filter(|a| now >= a.resets_at) {
                let fresh_after_reset = sample.observed_at.is_some_and(|at| at >= armed.resets_at);
                let new_window = sample
                    .resets_at
                    .is_some_and(|r| r.saturating_sub(armed.resets_at) > WINDOW_SHIFT_MS);

                if !fresh_after_reset {
                    continue;
                }

                if let Some(r) = sample.resets_at
                    && r > now
                    && !new_window
                {
                    let peak = armed.peak_used.max(sample.used_percent);
                    entry.armed = Some(ArmedWindow {
                        resets_at: r,
                        peak_used: peak,
                        was_high: armed.was_high || peak.round() >= crit_at,
                        ..armed
                    });
                    out.changed = true;
                    continue;
                }

                if new_window {
                    // Another device/app (or the user) already opened the new 5-hour window: skip pinging.
                    let from_ping = entry
                        .awaiting_ping_window_at
                        .is_some_and(|t| now.saturating_sub(t) <= MAX_RESET_AGE_MS);
                    let tag_as_ping = from_ping || sample.used_percent < 1.0;
                    entry.armed = Some(ArmedWindow {
                        resets_at: sample.resets_at.unwrap_or(now),
                        peak_used: sample.used_percent,
                        was_high: sample.used_percent.round() >= crit_at,
                        origin: if tag_as_ping {
                            Origin::Ping
                        } else {
                            Origin::User
                        },
                        ping_baseline_used: tag_as_ping.then_some(sample.used_percent),
                    });
                    if from_ping {
                        entry.awaiting_ping_window_at = None;
                    }
                    out.changed = true;
                    continue;
                }

                if sample.blocked {
                    entry.armed = None;
                    out.changed = true;
                    continue;
                }

                if armed.origin != Origin::User || !armed.was_high {
                    entry.armed = None;
                    out.changed = true;
                    continue;
                }

                if now < armed.resets_at.saturating_add(RESET_GRACE_MS) {
                    continue;
                }

                if !enabled
                    || Self::already_pinged(entry, armed.resets_at, now)
                    || self.in_flight.contains(&key)
                {
                    entry.armed = None;
                    out.changed = true;
                    continue;
                }

                // Mark attempt before spawning so a restart cannot double-send.
                entry.last_pinged_reset_at = Some(armed.resets_at);
                entry.last_ping_at = Some(now);
                entry.armed = None;
                self.in_flight.insert(key);
                out.changed = true;
                out.trigger.push(sample.target);
                continue;
            }

            if let Some(resets_at) = sample.resets_at.filter(|&r| r > now) {
                let is_high = sample.used_percent.round() >= crit_at;
                let same = entry
                    .armed
                    .as_ref()
                    .is_some_and(|a| a.resets_at.abs_diff(resets_at) <= WINDOW_SHIFT_MS as u64);
                if same {
                    if let Some(armed) = entry.armed.as_mut() {
                        if sample.used_percent > armed.peak_used {
                            armed.peak_used = sample.used_percent;
                            out.changed = true;
                        }
                        if is_high && !armed.was_high {
                            armed.was_high = true;
                            out.changed = true;
                        }
                        if armed.origin == Origin::Ping {
                            match armed.ping_baseline_used {
                                None => {
                                    armed.ping_baseline_used = Some(sample.used_percent);
                                    out.changed = true;
                                }
                                Some(base)
                                    if sample.used_percent >= base + USER_PROMOTION_DELTA =>
                                {
                                    armed.origin = Origin::User;
                                    armed.ping_baseline_used = None;
                                    out.changed = true;
                                }
                                _ => {}
                            }
                        }
                    }
                } else {
                    let from_ping = entry
                        .awaiting_ping_window_at
                        .is_some_and(|t| now.saturating_sub(t) <= MAX_RESET_AGE_MS);
                    if sample.used_percent > 0.0 || from_ping {
                        entry.armed = Some(ArmedWindow {
                            resets_at,
                            peak_used: sample.used_percent,
                            was_high: is_high,
                            origin: if from_ping {
                                Origin::Ping
                            } else {
                                Origin::User
                            },
                            ping_baseline_used: from_ping.then_some(sample.used_percent),
                        });
                        if from_ping {
                            entry.awaiting_ping_window_at = None;
                        }
                        out.changed = true;
                    }
                }
            }
        }
        out
    }

    pub fn finish(&mut self, target: &PingTarget, ok: bool, now: i64) -> bool {
        self.in_flight.remove(&target.key);
        if ok {
            let entry = self.targets.entry(target.key.clone()).or_default();
            entry.awaiting_ping_window_at = Some(now);
            return true;
        }
        false
    }
}

pub fn removed_env_keys(provider: ProviderId) -> &'static [&'static str] {
    match provider {
        ProviderId::Claude => &[
            "ANTHROPIC_API_KEY",
            "ANTHROPIC_AUTH_TOKEN",
            "CLAUDE_API_KEY",
            "CLAUDE_CODE_USE_BEDROCK",
            "CLAUDE_CODE_USE_VERTEX",
            "CLAUDE_CODE_USE_FOUNDRY",
        ],
        ProviderId::Codex => &["OPENAI_API_KEY", "CODEX_API_KEY", "AZURE_OPENAI_API_KEY"],
        ProviderId::Antigravity => &[
            "GEMINI_API_KEY",
            "GOOGLE_API_KEY",
            "GOOGLE_GENAI_USE_VERTEXAI",
        ],
        ProviderId::Kiro | ProviderId::Opencode => &[],
    }
}

fn base_request(
    provider: ProviderId,
    program: &Path,
    args: Vec<String>,
    timeout: Duration,
    cancel: Option<Arc<AtomicBool>>,
) -> Request {
    let mut req = Request::new(program, args, timeout);
    req.cancel = cancel;
    for (k, v) in discover::child_env() {
        req = req.env(k, v);
    }
    for &k in removed_env_keys(provider) {
        req = req.env_remove(k);
    }
    req
}

pub fn claude_ping_args(prompt: &str) -> Vec<String> {
    [
        "-p",
        prompt,
        "--output-format",
        "stream-json",
        "--verbose",
        "--model",
        "haiku",
        "--effort",
        "low",
        "--system-prompt",
        "Reply in one word.",
        "--tools",
        "",
        "--strict-mcp-config",
        "--setting-sources",
        "project",
        "--no-session-persistence",
    ]
    .into_iter()
    .map(String::from)
    .collect()
}

fn effort_rank(effort: &str) -> u8 {
    match effort {
        "none" => 0,
        "minimal" => 1,
        "low" => 2,
        "medium" => 3,
        "high" => 4,
        "xhigh" => 5,
        "max" => 6,
        "ultra" => 7,
        "persistent" => 8,
        _ => 10,
    }
}

fn has_token(text: &str, words: &[&str]) -> bool {
    let lower = text.to_ascii_lowercase();
    lower
        .split(|c: char| !c.is_ascii_alphanumeric())
        .any(|tok| words.contains(&tok))
}

fn codex_light_tier(slug: &str, desc: &str) -> u8 {
    let d = desc.to_ascii_lowercase();
    if has_token(
        slug,
        &["mini", "nano", "spark", "flash", "lite", "haiku", "luna"],
    ) || [
        "affordable",
        "easier tasks",
        "simpler tasks",
        "lightweight",
        "cheapest",
        "budget",
    ]
    .iter()
    .any(|k| d.contains(k))
    {
        return 0;
    }
    if has_token(slug, &["terra", "sol"]) || has_token(&d, &["fast", "efficient"]) {
        return 1;
    }
    2
}

/// Picks the lightest visible Codex model and its lowest supported reasoning effort.
pub fn pick_codex_ping_model(raw: Option<&Value>) -> (Option<String>, String) {
    let Some(list) = raw.and_then(|v| v.get("models")).and_then(Value::as_array) else {
        return (None, "low".to_string());
    };
    let mut ranked: Vec<(u8, u8, u8, i64, String, String)> = Vec::new();
    for item in list {
        let Some(slug) = item
            .get("slug")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
        else {
            continue;
        };
        if item.get("visibility").and_then(Value::as_str) == Some("hide") {
            continue;
        }
        let desc = item
            .get("description")
            .and_then(Value::as_str)
            .unwrap_or("");
        let tier = codex_light_tier(slug, desc);
        let legacy = u8::from(has_token(desc, &["legacy"]));
        let priority = item.get("priority").and_then(Value::as_i64).unwrap_or(999);
        let mut efforts: Vec<String> = item
            .get("supported_reasoning_levels")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(|l| l.get("effort").and_then(Value::as_str))
            .map(str::to_ascii_lowercase)
            .filter(|e| !e.is_empty())
            .collect();
        let effort = if efforts.is_empty() {
            item.get("default_reasoning_level")
                .and_then(Value::as_str)
                .filter(|s| !s.is_empty())
                .map(str::to_ascii_lowercase)
                .unwrap_or_else(|| "low".to_string())
        } else {
            efforts.sort_by_key(|e| effort_rank(e));
            efforts.remove(0)
        };
        ranked.push((
            tier,
            effort_rank(&effort),
            legacy,
            priority,
            slug.to_string(),
            effort,
        ));
    }
    ranked.sort_by_key(|a| (a.0, a.1, a.2, a.3));
    match ranked.into_iter().next() {
        Some((_, _, _, _, slug, effort)) => (Some(slug), effort),
        None => (None, "low".to_string()),
    }
}

pub fn codex_ping_args(
    model: Option<&str>,
    effort: &str,
    work_dir: &Path,
    prompt: &str,
) -> Vec<String> {
    let mut args: Vec<String> = [
        "exec",
        "--ephemeral",
        "--skip-git-repo-check",
        "--ignore-user-config",
        "--ignore-rules",
        "--no-read-memories",
        "--no-subagents",
        "--web-search",
        "disabled",
        "--sandbox",
        "read-only",
        "--effort",
        effort,
        "--verbosity",
        "low",
        "--reasoning-summary",
        "none",
        "-C",
    ]
    .into_iter()
    .map(String::from)
    .collect();
    args.push(work_dir.to_string_lossy().into_owned());
    if let Some(m) = model {
        args.push("-m".to_string());
        args.push(m.to_string());
    }
    args.push(prompt.to_string());
    args
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AgyModelEntry {
    pub id: String,
    pub label: String,
}

pub fn parse_agy_models(text: &str) -> Vec<AgyModelEntry> {
    text.lines()
        .filter_map(|raw| {
            let line = raw.trim();
            let (id, label) = line.split_once('\t')?;
            let id = id.trim();
            let label = label.trim();
            if id.is_empty() || label.is_empty() || id.chars().any(char::is_whitespace) {
                return None;
            }
            Some(AgyModelEntry {
                id: id.to_string(),
                label: label.to_string(),
            })
        })
        .collect()
}

fn agy_effort_rank(entry: &AgyModelEntry) -> u8 {
    let id = entry.id.to_ascii_lowercase();
    let label = entry.label.to_ascii_lowercase();
    if id.ends_with("-none") || label.contains("(none)") {
        0
    } else if id.ends_with("-minimal") || label.contains("(minimal)") {
        1
    } else if id.ends_with("-low") || label.contains("(low)") {
        2
    } else if id.ends_with("-medium") || label.contains("(medium)") {
        4
    } else if id.ends_with("-xhigh") || label.contains("(xhigh)") {
        6
    } else if id.ends_with("-high") || label.contains("(high)") {
        5
    } else if id.ends_with("-max") || label.contains("(max)") {
        7
    } else {
        3
    }
}

fn agy_family_rank(entry: &AgyModelEntry) -> u8 {
    let s = format!("{} {}", entry.id, entry.label).to_ascii_lowercase();
    if s.contains("flash-lite")
        || s.contains("flash lite")
        || has_token(&s, &["nano", "mini", "haiku"])
    {
        0
    } else if has_token(&s, &["flash", "lite", "spark"]) {
        1
    } else if has_token(&s, &["hydrogen", "helium", "sonnet"]) {
        2
    } else if has_token(&s, &["carbon"]) {
        3
    } else if has_token(&s, &["neon", "pro"]) {
        4
    } else if has_token(&s, &["opus", "ultra", "orchestrator"]) {
        5
    } else {
        3
    }
}

fn base_model_name(label: &str) -> String {
    let trimmed = label.trim();
    for suffix in [
        "(none)",
        "(minimal)",
        "(low)",
        "(medium)",
        "(high)",
        "(xhigh)",
        "(max)",
    ] {
        if trimmed.len() > suffix.len() {
            let cut = trimmed.len() - suffix.len();
            if trimmed[cut..].eq_ignore_ascii_case(suffix) {
                return trimmed[..cut].trim().to_string();
            }
        }
    }
    trimmed.to_string()
}

pub fn pick_agy_ping_model(
    models: &[AgyModelEntry],
    group_name: &str,
    group_description: Option<&str>,
) -> Option<String> {
    if models.is_empty() || group_name.is_empty() {
        return None;
    }
    let desc = group_description.unwrap_or("").to_ascii_lowercase();
    let mut matched: Vec<&AgyModelEntry> = if !desc.is_empty() {
        models
            .iter()
            .filter(|m| {
                let base = base_model_name(&m.label).to_ascii_lowercase();
                !base.is_empty() && desc.contains(&base)
            })
            .collect()
    } else {
        Vec::new()
    };
    if matched.is_empty() {
        let g = group_name.to_ascii_lowercase();
        if g.contains("gemini") {
            matched = models
                .iter()
                .filter(|m| {
                    let id = m.id.to_ascii_lowercase();
                    id.starts_with("gemini-") && !id.contains("orchestrator")
                })
                .collect();
        } else if g.contains("claude") || g.contains("gpt") {
            matched = models
                .iter()
                .filter(|m| {
                    let id = m.id.to_ascii_lowercase();
                    id.starts_with("claude-") || id.starts_with("gpt-")
                })
                .collect();
        }
    }
    matched.sort_by(|a, b| {
        (agy_effort_rank(a), agy_family_rank(a), a.id.as_str()).cmp(&(
            agy_effort_rank(b),
            agy_family_rank(b),
            b.id.as_str(),
        ))
    });
    matched.first().map(|m| m.id.clone())
}

pub fn agy_ping_args(model: &str, prompt: &str) -> Vec<String> {
    [
        "--print",
        prompt,
        "--model",
        model,
        "--effort",
        "low",
        "--mode",
        "plan",
        "--disable-slash-commands",
        "--print-timeout",
        "45s",
        "--output-format",
        "json",
    ]
    .into_iter()
    .map(String::from)
    .collect()
}

type AgyModelsCache = Mutex<Option<(Instant, Vec<AgyModelEntry>)>>;

fn agy_models_cache() -> &'static AgyModelsCache {
    static CACHE: OnceLock<AgyModelsCache> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(None))
}

fn read_codex_models_cache() -> Option<Value> {
    let path = codex::codex_home()?.join("models_cache.json");
    let text = fs::read_to_string(path).ok()?;
    serde_json::from_str(&text).ok()
}

fn failure_detail(name: &str, out: &runner::Output) -> String {
    if out.timed_out {
        return format!("{name} timed out");
    }
    if out.cancelled {
        return format!("{name} cancelled");
    }
    let detail = redact::summarize(&out.stderr);
    if !detail.is_empty() {
        return detail;
    }
    let out_line = redact::summarize(&out.stdout);
    if !out_line.is_empty() {
        return out_line;
    }
    format!("{name} ping failed")
}

pub fn send_ping(
    target: &PingTarget,
    custom_paths: &BTreeMap<ProviderId, PathBuf>,
    cancel: Option<Arc<AtomicBool>>,
) -> PingOutcome {
    let custom = custom_paths.get(&target.provider).map(PathBuf::as_path);
    let Some(program) = discover::find(target.provider, custom) else {
        return PingOutcome {
            ok: false,
            skipped: true,
            model: None,
            detail: Some(format!("{} CLI not found", target.provider.as_str())),
        };
    };
    let prompt = pick_ping_word();
    match target.provider {
        ProviderId::Claude => {
            let req = base_request(
                ProviderId::Claude,
                &program,
                claude_ping_args(prompt),
                PING_TIMEOUT,
                cancel,
            )
            .env("DISABLE_AUTOUPDATER", "1")
            .env("CLAUDE_CODE_DISABLE_CLAUDE_MDS", "1")
            .env("CLAUDE_CODE_DISABLE_AUTO_MEMORY", "1");
            match runner::run(&req) {
                Ok(out) if out.success() => PingOutcome {
                    ok: true,
                    skipped: false,
                    model: Some("haiku".to_string()),
                    detail: None,
                },
                Ok(out) => PingOutcome {
                    ok: false,
                    skipped: false,
                    model: Some("haiku".to_string()),
                    detail: Some(failure_detail("claude", &out)),
                },
                Err(e) => PingOutcome {
                    ok: false,
                    skipped: false,
                    model: Some("haiku".to_string()),
                    detail: Some(redact::summarize(&e.to_string())),
                },
            }
        }
        ProviderId::Codex => {
            let cache = read_codex_models_cache();
            let (model, effort) = pick_codex_ping_model(cache.as_ref());
            let args = codex_ping_args(model.as_deref(), &effort, &std::env::temp_dir(), prompt);
            let req = base_request(ProviderId::Codex, &program, args, PING_TIMEOUT, cancel);
            let label = model.unwrap_or_else(|| format!("default({effort})"));
            match runner::run(&req) {
                Ok(out) if out.success() => PingOutcome {
                    ok: true,
                    skipped: false,
                    model: Some(label),
                    detail: None,
                },
                Ok(out) => PingOutcome {
                    ok: false,
                    skipped: false,
                    model: Some(label),
                    detail: Some(failure_detail("codex", &out)),
                },
                Err(e) => PingOutcome {
                    ok: false,
                    skipped: false,
                    model: Some(label),
                    detail: Some(redact::summarize(&e.to_string())),
                },
            }
        }
        ProviderId::Antigravity => {
            let Some(group) = target.group.as_deref() else {
                return PingOutcome {
                    ok: false,
                    skipped: true,
                    model: None,
                    detail: Some("missing Antigravity group".to_string()),
                };
            };
            let models = {
                let cached = agy_models_cache().lock().ok().and_then(|g| {
                    g.as_ref()
                        .filter(|(at, _)| at.elapsed() < AGY_MODELS_CACHE_TTL)
                        .map(|(_, list)| list.clone())
                });
                match cached {
                    Some(list) => list,
                    None => {
                        let list_req = base_request(
                            ProviderId::Antigravity,
                            &program,
                            vec!["models".to_string()],
                            AGY_MODELS_TIMEOUT,
                            cancel.clone(),
                        )
                        .env("AGY_CLI_DISABLE_AUTO_UPDATE", "true");
                        let out = match runner::run(&list_req) {
                            Ok(o) if o.success() => o,
                            Ok(o) => {
                                return PingOutcome {
                                    ok: false,
                                    skipped: false,
                                    model: None,
                                    detail: Some(failure_detail("agy models", &o)),
                                };
                            }
                            Err(e) => {
                                return PingOutcome {
                                    ok: false,
                                    skipped: false,
                                    model: None,
                                    detail: Some(redact::summarize(&e.to_string())),
                                };
                            }
                        };
                        let parsed = parse_agy_models(&out.stdout);
                        if !parsed.is_empty()
                            && let Ok(mut guard) = agy_models_cache().lock()
                        {
                            *guard = Some((Instant::now(), parsed.clone()));
                        }
                        parsed
                    }
                }
            };
            let desc = antigravity::group_description(group);
            let Some(picked) = pick_agy_ping_model(&models, group, desc.as_deref()) else {
                return PingOutcome {
                    ok: false,
                    skipped: true,
                    model: None,
                    detail: Some(format!("no matching agy model for {group}")),
                };
            };
            let req = base_request(
                ProviderId::Antigravity,
                &program,
                agy_ping_args(&picked, prompt),
                PING_TIMEOUT,
                cancel,
            )
            .env("AGY_CLI_DISABLE_AUTO_UPDATE", "true");
            match runner::run(&req) {
                Ok(out) if out.success() => PingOutcome {
                    ok: true,
                    skipped: false,
                    model: Some(picked),
                    detail: None,
                },
                Ok(out) => PingOutcome {
                    ok: false,
                    skipped: false,
                    model: Some(picked),
                    detail: Some(failure_detail("agy", &out)),
                },
                Err(e) => PingOutcome {
                    ok: false,
                    skipped: false,
                    model: Some(picked),
                    detail: Some(redact::summarize(&e.to_string())),
                },
            }
        }
        ProviderId::Kiro | ProviderId::Opencode => PingOutcome {
            ok: false,
            skipped: true,
            model: None,
            detail: Some("provider not enabled for 5-hour reset ping".to_string()),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{BlockedBy, Slot, UsageWindow, WindowKind};
    use crate::store::tests::{remove, scratch};
    use serde_json::json;

    const T: i64 = 1_800_000_000_000;
    const MIN: i64 = 60_000;
    const HOUR: i64 = 60 * MIN;

    fn snap(
        provider: ProviderId,
        observed_at: i64,
        used: f64,
        resets_at: Option<i64>,
        seven_day: Option<f64>,
    ) -> SnapshotDTO {
        let mut s = SnapshotDTO::ok(provider, observed_at);
        s.five_hour = Some(UsageWindow::new(used, resets_at));
        s.seven_day = seven_day.map(|p| UsageWindow::new(p, Some(T + 5 * 24 * HOUR)));
        s
    }

    #[test]
    fn restricts_providers_and_strips_api_key_envs() {
        assert!(is_supported_provider(ProviderId::Claude));
        assert!(is_supported_provider(ProviderId::Codex));
        assert!(is_supported_provider(ProviderId::Antigravity));
        assert!(!is_supported_provider(ProviderId::Kiro));
        assert!(!is_supported_provider(ProviderId::Opencode));

        assert!(removed_env_keys(ProviderId::Claude).contains(&"ANTHROPIC_API_KEY"));
        assert!(removed_env_keys(ProviderId::Codex).contains(&"OPENAI_API_KEY"));
        assert!(removed_env_keys(ProviderId::Antigravity).contains(&"GEMINI_API_KEY"));

        assert_eq!(
            RESET_GRACE_MS,
            if cfg!(target_os = "macos") {
                120_000
            } else {
                180_000
            }
        );
        assert!(PING_WORDS.len() >= 30);
        assert!(
            PING_WORDS.contains(&"hi")
                && PING_WORDS.contains(&"hello")
                && PING_WORDS.contains(&"no")
        );
        assert!(PING_WORDS.contains(&pick_ping_word()));
        assert_eq!(claude_ping_args("hello")[1], "hello");
        assert_eq!(
            codex_ping_args(Some("gpt-6-luna"), "low", Path::new("/tmp"), "no")
                .last()
                .map(String::as_str),
            Some("no")
        );
        assert_eq!(agy_ping_args("gemini-4-hydrogen-low", "hi")[1], "hi");
    }

    #[test]
    fn picks_lightest_codex_model_including_luna_and_lowest_effort() {
        let raw = json!({
            "models": [
                {"slug": "gpt-6.3-astra", "description": "Our most capable model.", "visibility": "list", "priority": 1, "supported_reasoning_levels": [{"effort": "low"}, {"effort": "high"}]},
                {"slug": "gpt-6.2-sol", "description": "Fast, go-to model for coding.", "visibility": "list", "priority": 3, "supported_reasoning_levels": [{"effort": "low"}]},
                {"slug": "gpt-6-luna", "description": "Fast and affordable model for easier tasks.", "visibility": "list", "priority": 9, "supported_reasoning_levels": [{"effort": "low"}, {"effort": "high"}]},
                {"slug": "gpt-5.6-luna", "description": "Legacy fast model for simpler tasks.", "visibility": "list", "priority": 10, "supported_reasoning_levels": [{"effort": "low"}]},
                {"slug": "gpt-hidden-mini", "description": "Fast and affordable.", "visibility": "hide", "priority": 0, "supported_reasoning_levels": [{"effort": "none"}]}
            ]
        });
        assert_eq!(
            pick_codex_ping_model(Some(&raw)),
            (Some("gpt-6-luna".to_string()), "low".to_string())
        );

        let with_mini = json!({
            "models": [
                {"slug": "gpt-6-luna", "description": "Fast and affordable.", "visibility": "list", "priority": 2, "supported_reasoning_levels": [{"effort": "low"}]},
                {"slug": "gpt-6-mini", "description": "Fast and affordable.", "visibility": "list", "priority": 3, "supported_reasoning_levels": [{"effort": "minimal"}, {"effort": "low"}]}
            ]
        });
        assert_eq!(
            pick_codex_ping_model(Some(&with_mini)),
            (Some("gpt-6-mini".to_string()), "minimal".to_string())
        );
    }

    #[test]
    fn picks_lightest_antigravity_low_model_per_group() {
        let sample = "\
Fetching available models...\n\
gemini-4-neon-high\tGemini Neon (High)\n\
gemini-4-neon-low\tGemini Neon (Low)\n\
gemini-4-carbon-low\tGemini Carbon (Low)\n\
gemini-4-hydrogen-low\tGemini Hydrogen (Low)\n\
claude-opus-5-5-low\tClaude Opus 5.5 (Low)\n\
claude-sonnet-5-5-low\tClaude Sonnet 5.5 (Low)\n";
        let models = parse_agy_models(sample);
        assert_eq!(
            pick_agy_ping_model(
                &models,
                "Gemini Models",
                Some("Models within this group: Gemini Neon, Gemini Carbon, Gemini Hydrogen")
            ),
            Some("gemini-4-hydrogen-low".to_string())
        );
        assert_eq!(
            pick_agy_ping_model(
                &models,
                "Claude and GPT models",
                Some("Models within this group: Claude Opus 5.5, Claude Sonnet 5.5")
            ),
            Some("claude-sonnet-5-5-low".to_string())
        );
        assert_eq!(
            pick_agy_ping_model(&models, "Unknown Group", Some("Other")),
            None
        );
    }

    #[test]
    fn fires_once_on_green_reset_survives_normalization_and_blocks_chains() {
        let store = scratch("reset-ping");
        let mut pinger = ResetPinger::load(&store);
        let reset1 = T + HOUR;

        // Moderate use below crit_at does not arm a green reset.
        pinger.observe(
            &snap(ProviderId::Claude, T - 5 * MIN, 55.0, Some(reset1), None),
            T - 5 * MIN,
            true,
            90.0,
        );
        assert_eq!(pinger.next_due_at(T), None);

        // Hitting red (94% >= 90%) arms the green-reset ping.
        pinger.observe(
            &snap(ProviderId::Claude, T, 94.0, Some(reset1), None),
            T,
            true,
            90.0,
        );
        assert_eq!(pinger.next_due_at(T), Some(reset1 + RESET_GRACE_MS));

        // Local normalized 0% tick with pre-reset observed_at must NOT lose armed state.
        let pre = pinger.observe(
            &snap(ProviderId::Claude, T + 55 * MIN, 0.0, None, None),
            reset1 + 10_000,
            true,
            90.0,
        );
        assert!(pre.trigger.is_empty());
        assert_eq!(
            pinger.take_due_providers(reset1 + RESET_GRACE_MS),
            [ProviderId::Claude]
        );
        // Only nudges once per reset window.
        assert!(
            pinger
                .take_due_providers(reset1 + RESET_GRACE_MS + 1000)
                .is_empty()
        );

        // Post-reset observation after 30s grace triggers once and persists before spawn.
        let t_fire = reset1 + RESET_GRACE_MS + 5_000;
        let fired = pinger.observe(
            &snap(ProviderId::Claude, t_fire, 0.0, None, None),
            t_fire,
            true,
            90.0,
        );
        assert_eq!(fired.trigger.len(), 1);
        assert_eq!(fired.trigger[0].provider, ProviderId::Claude);
        pinger.save(&store).unwrap();

        // Reloading after restart must not re-fire for the same reset.
        let mut reloaded = ResetPinger::load(&store);
        let dup = reloaded.observe(
            &snap(ProviderId::Claude, t_fire + 2 * MIN, 0.0, None, None),
            t_fire + 2 * MIN,
            true,
            90.0,
        );
        assert!(dup.trigger.is_empty());

        // Mark ping succeeded -> new window opens with 1% usage -> idle overnight -> never chains.
        pinger.finish(&fired.trigger[0], true, t_fire + 2_000);
        let reset2 = t_fire + 5 * HOUR;
        pinger.observe(
            &snap(ProviderId::Claude, t_fire + 5_000, 1.0, Some(reset2), None),
            t_fire + 5_000,
            true,
            90.0,
        );
        let after2 = reset2 + RESET_GRACE_MS + 5_000;
        let chained = pinger.observe(
            &snap(ProviderId::Claude, after2, 0.0, None, None),
            after2,
            true,
            90.0,
        );
        assert!(chained.trigger.is_empty());
        remove(&store);
    }

    #[test]
    fn skips_below_crit_blocked_weekly_capped_expired_disabled_and_unsupported() {
        let reset = T + HOUR;
        let after = reset + RESET_GRACE_MS + 5_000;

        // Below crit_at -> no ping on reset.
        let mut low = ResetPinger::default();
        low.observe(
            &snap(ProviderId::Codex, T, 70.0, Some(reset), None),
            T,
            true,
            90.0,
        );
        assert!(
            low.observe(
                &snap(ProviderId::Codex, after, 0.0, None, None),
                after,
                true,
                90.0
            )
            .trigger
            .is_empty()
        );

        // Weekly 100% cap -> skipped.
        let mut capped = ResetPinger::default();
        capped.observe(
            &snap(ProviderId::Codex, T, 95.0, Some(reset), Some(95.0)),
            T,
            true,
            90.0,
        );
        assert!(
            capped
                .observe(
                    &snap(ProviderId::Codex, after, 0.0, None, Some(100.0)),
                    after,
                    true,
                    90.0
                )
                .trigger
                .is_empty()
        );

        // blocked_by -> skipped.
        let mut blocked = ResetPinger::default();
        blocked.observe(
            &snap(ProviderId::Codex, T, 95.0, Some(reset), None),
            T,
            true,
            90.0,
        );
        let mut bsnap = snap(ProviderId::Codex, after, 0.0, None, None);
        bsnap.blocked_by = Some(BlockedBy {
            kind: WindowKind::SevenDay,
            label: "7d".into(),
            resets_at: None,
        });
        assert!(
            blocked
                .observe(&bsnap, after, true, 90.0)
                .trigger
                .is_empty()
        );

        // Expired (sleep > 30m) -> skipped.
        let mut slept = ResetPinger::default();
        slept.observe(
            &snap(ProviderId::Codex, T, 95.0, Some(reset), None),
            T,
            true,
            90.0,
        );
        let late = reset + MAX_RESET_AGE_MS + MIN;
        assert!(
            slept
                .observe(
                    &snap(ProviderId::Codex, late, 0.0, None, None),
                    late,
                    true,
                    90.0
                )
                .trigger
                .is_empty()
        );

        // Disabled -> skipped.
        let mut off = ResetPinger::default();
        off.observe(
            &snap(ProviderId::Codex, T, 95.0, Some(reset), None),
            T,
            true,
            90.0,
        );
        assert!(
            off.observe(
                &snap(ProviderId::Codex, after, 0.0, None, None),
                after,
                false,
                90.0
            )
            .trigger
            .is_empty()
        );

        // OpenCode Go -> unsupported, skipped.
        let mut oc = ResetPinger::default();
        oc.observe(
            &snap(ProviderId::Opencode, T, 95.0, Some(reset), None),
            T,
            true,
            90.0,
        );
        assert!(
            oc.observe(
                &snap(ProviderId::Opencode, after, 0.0, None, None),
                after,
                true,
                90.0
            )
            .trigger
            .is_empty()
        );

        // Another device already opened the new 5-hour window (even at 0% used) -> skipped.
        let mut other_dev = ResetPinger::default();
        other_dev.observe(
            &snap(ProviderId::Claude, T, 95.0, Some(reset), None),
            T,
            true,
            90.0,
        );
        assert!(
            other_dev
                .observe(
                    &snap(ProviderId::Claude, after, 0.0, Some(after + 5 * HOUR), None),
                    after,
                    true,
                    90.0
                )
                .trigger
                .is_empty()
        );
    }

    #[test]
    fn tracks_antigravity_groups_independently() {
        let mut pinger = ResetPinger::default();
        let r_gem = T + HOUR;
        let r_cl = T + 2 * HOUR;
        let ag = |at: i64, g_used: f64, g_r: Option<i64>, c_used: f64, c_r: Option<i64>| {
            let mut s = SnapshotDTO::ok(ProviderId::Antigravity, at);
            s.slots = vec![
                Slot {
                    group: "Gemini Models".into(),
                    five_hour: Some(UsageWindow::new(g_used, g_r)),
                    seven_day: Some(UsageWindow::new(30.0, Some(T + 5 * 24 * HOUR))),
                },
                Slot {
                    group: "Claude and GPT models".into(),
                    five_hour: Some(UsageWindow::new(c_used, c_r)),
                    seven_day: Some(UsageWindow::new(20.0, Some(T + 5 * 24 * HOUR))),
                },
            ];
            s
        };
        pinger.observe(&ag(T, 95.0, Some(r_gem), 92.0, Some(r_cl)), T, true, 90.0);
        let t_gem = r_gem + RESET_GRACE_MS + 5_000;
        let first = pinger.observe(&ag(t_gem, 0.0, None, 92.0, Some(r_cl)), t_gem, true, 90.0);
        assert_eq!(first.trigger.len(), 1);
        assert_eq!(first.trigger[0].group.as_deref(), Some("Gemini Models"));

        let t_cl = r_cl + RESET_GRACE_MS + 5_000;
        let second = pinger.observe(
            &ag(t_cl, 0.0, Some(t_gem + 5 * HOUR), 0.0, None),
            t_cl,
            true,
            90.0,
        );
        assert_eq!(second.trigger.len(), 1);
        assert_eq!(
            second.trigger[0].group.as_deref(),
            Some("Claude and GPT models")
        );
    }
}
