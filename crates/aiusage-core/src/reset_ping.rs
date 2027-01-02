use crate::discover;
use crate::model::{ProviderId, SnapshotDTO, Status, TroubleSeverity};
use crate::providers::{antigravity, claude, codex};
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
const FIVE_HOURS_MS: i64 = 5 * 3_600_000;
const WINDOW_SHIFT_MS: i64 = 10 * 60_000;
/// Staggered slots: Stream Deck fires at +1m, macOS AIUsageHUD at +2m30s, Windows AIUsageHUD at +4m.
pub const RESET_GRACE_MS: i64 = if cfg!(target_os = "macos") {
    150_000
} else {
    240_000
};
pub const IDLE_SPAN_TOLERANCE_MS: i64 = 60_000;
pub const PROBE_GAP_MS: i64 = 25_000;
const PROBE_MIN_DT_MS: i64 = 20_000;
const PROBE_JITTER_MS: i64 = 8_000;
const MAX_AMBIGUOUS_PROBES: u8 = 2;
const OBSERVE_SLACK_MS: i64 = 15_000;
pub const POST_PING_VERIFY_MS: i64 = 75_000;
pub const MIN_PING_COOLDOWN_MS: i64 = 4 * 3_600_000;
const FAILURE_BACKOFF_MS: [i64; 3] = [15 * 60_000, 60 * 60_000, 4 * 3_600_000];
const SKIP_COOLDOWN_MS: i64 = 60 * 60_000;
const IDLE_USED_EPS: f64 = 1e-6;
const MAX_SHARED_ANCHOR_AGE_MS: i64 = 30 * 60_000;
const NUDGE_MIN_GAP_MS: i64 = 5_000;
const MAX_NUDGES_PER_DUE: u8 = 2;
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
    pub auth_error: bool,
    pub model: Option<String>,
    pub detail: Option<String>,
}

impl PingOutcome {
    pub fn failed(detail: impl Into<String>) -> PingOutcome {
        PingOutcome {
            ok: false,
            skipped: false,
            auth_error: false,
            model: None,
            detail: Some(detail.into()),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct IdleWatch {
    anchor_at: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    probe_at: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    probe_resets_at: Option<i64>,
    #[serde(default, skip_serializing_if = "is_zero_u8")]
    ambiguous_count: u8,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
struct LegacyArmed {
    resets_at: i64,
}

fn is_zero_u8(v: &u8) -> bool {
    *v == 0
}

fn is_zero_u32(v: &u32) -> bool {
    *v == 0
}

fn is_false_ref(v: &bool) -> bool {
    !*v
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct TargetState {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    active_resets_at: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    idle: Option<IdleWatch>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    last_attempt_at: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pending_verify_at: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pending_verify_observed_at: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pending_verify_resets_at: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    last_confirmed_at: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    cooldown_until: Option<i64>,
    #[serde(default, skip_serializing_if = "is_zero_u32")]
    consecutive_failures: u32,
    #[serde(default, skip_serializing_if = "is_false_ref")]
    auth_blocked: bool,
    #[serde(default, skip_serializing)]
    armed: Option<LegacyArmed>,
    #[serde(default, skip_serializing)]
    last_ping_at: Option<i64>,
    #[serde(skip)]
    in_flight_observed_at: Option<i64>,
    #[serde(skip)]
    in_flight_resets_at: Option<i64>,
    #[serde(skip)]
    nudged_due_at: Option<i64>,
    #[serde(skip)]
    nudged_count: u8,
    #[serde(skip)]
    last_nudge_at: Option<i64>,
}

impl TargetState {
    fn migrate_legacy(&mut self) {
        if self.active_resets_at.is_none()
            && let Some(armed) = self.armed.take()
        {
            self.active_resets_at = Some(armed.resets_at);
        } else {
            self.armed = None;
        }
        if self.last_attempt_at.is_none()
            && let Some(last) = self.last_ping_at.take()
        {
            self.last_attempt_at = Some(last);
        } else {
            self.last_ping_at = None;
        }
    }

    fn effective_cooldown_until(&self) -> i64 {
        let mut until = self.cooldown_until.unwrap_or(0);
        if let Some(confirmed) = self.last_confirmed_at {
            until = until.max(confirmed.saturating_add(MIN_PING_COOLDOWN_MS));
        }
        if let Some(attempt) = self.last_attempt_at
            && self.pending_verify_at.is_none()
            && self.cooldown_until.is_none()
            && self.last_confirmed_at.is_none_or(|c| attempt > c)
        {
            until = until.max(attempt.saturating_add(FAILURE_BACKOFF_MS[0]));
        }
        until
    }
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

fn is_rolling_idle_candidate(sample: &WindowSample) -> bool {
    if sample.target.provider == ProviderId::Claude {
        return false;
    }
    if !sample.used_percent.is_finite() || sample.used_percent > IDLE_USED_EPS {
        return false;
    }
    let (Some(resets_at), Some(observed_at)) = (sample.resets_at, sample.observed_at) else {
        return false;
    };
    resets_at.saturating_sub(observed_at) >= FIVE_HOURS_MS - IDLE_SPAN_TOLERANCE_MS
}

fn is_missing_reset_idle(sample: &WindowSample) -> bool {
    sample.used_percent.is_finite()
        && sample.used_percent <= IDLE_USED_EPS
        && sample.resets_at.is_none()
        && sample.observed_at.is_some()
}

fn is_idle_candidate(sample: &WindowSample) -> bool {
    is_missing_reset_idle(sample) || is_rolling_idle_candidate(sample)
}

fn failure_backoff_ms(failures: u32) -> i64 {
    let idx = (failures.saturating_sub(1) as usize).min(FAILURE_BACKOFF_MS.len() - 1);
    FAILURE_BACKOFF_MS[idx]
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
        let mut targets = value
            .and_then(|v| PersistedFile::deserialize(v).ok())
            .filter(|f| f.version == VERSION)
            .map(|f| f.targets)
            .unwrap_or_default();
        for entry in targets.values_mut() {
            entry.migrate_legacy();
        }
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

    fn target_due_at(&self, key: &str, entry: &TargetState) -> Option<i64> {
        if self.in_flight.contains(key) || entry.auth_blocked {
            return None;
        }
        if let Some(verify_at) = entry.pending_verify_at {
            return Some(verify_at.saturating_add(POST_PING_VERIFY_MS));
        }
        let cooldown = entry.effective_cooldown_until();
        if let Some(idle) = entry.idle.as_ref() {
            let base = match idle.probe_at {
                Some(probe_at) => probe_at.saturating_add(PROBE_GAP_MS),
                None => idle.anchor_at.saturating_add(RESET_GRACE_MS),
            };
            return Some(base.max(cooldown));
        }
        entry
            .active_resets_at
            .map(|r| r.saturating_add(RESET_GRACE_MS).max(cooldown))
    }

    /// Earliest timestamp when any tracked 5-hour target needs a fresh 0-token poll.
    pub fn next_due_at(&self, _now: i64) -> Option<i64> {
        self.targets
            .iter()
            .filter_map(|(key, entry)| {
                let due = self.target_due_at(key, entry)?;
                if entry.nudged_due_at == Some(due) {
                    if entry.nudged_count >= MAX_NUDGES_PER_DUE {
                        return None;
                    }
                    if let Some(last) = entry.last_nudge_at {
                        return Some(due.max(last.saturating_add(NUDGE_MIN_GAP_MS)));
                    }
                }
                Some(due)
            })
            .min()
    }

    /// Returns providers whose stagger slot, two-probe gap, or post-ping verification check is due.
    pub fn take_due_providers(&mut self, now: i64) -> Vec<ProviderId> {
        let mut out = Vec::new();
        let keys: Vec<String> = self.targets.keys().cloned().collect();
        for key in keys {
            let due = {
                let Some(entry) = self.targets.get(&key) else {
                    continue;
                };
                self.target_due_at(&key, entry)
            };
            let Some(due) = due else {
                continue;
            };
            if now < due {
                continue;
            }
            let Some(entry) = self.targets.get_mut(&key) else {
                continue;
            };
            if entry.nudged_due_at == Some(due) {
                if entry.nudged_count >= MAX_NUDGES_PER_DUE {
                    continue;
                }
                if entry
                    .last_nudge_at
                    .is_some_and(|last| now.saturating_sub(last) < NUDGE_MIN_GAP_MS)
                {
                    continue;
                }
                entry.nudged_count = entry.nudged_count.saturating_add(1);
            } else {
                entry.nudged_due_at = Some(due);
                entry.nudged_count = 1;
            }
            entry.last_nudge_at = Some(now);
            if let Some(target) = PingTarget::from_key(&key)
                && !out.contains(&target.provider)
            {
                out.push(target.provider);
            }
        }
        out
    }

    pub fn clear_auth_block(&mut self, provider: ProviderId) -> bool {
        let mut changed = false;
        for (key, entry) in &mut self.targets {
            if PingTarget::from_key(key).is_some_and(|t| t.provider == provider)
                && entry.auth_blocked
            {
                entry.auth_blocked = false;
                entry.cooldown_until = None;
                entry.consecutive_failures = 0;
                changed = true;
            }
        }
        changed
    }

    /// Processes a snapshot and returns targets whose 5-hour timer is confirmed stopped.
    /// Callers MUST persist (`save`) BEFORE spawning the ping CLI for returned targets.
    pub fn observe(&mut self, snap: &SnapshotDTO, now: i64, enabled: bool) -> ObserveResult {
        let mut out = ObserveResult::default();
        if snap.status == Status::Setup && snap.trouble_severity == Some(TroubleSeverity::Auth) {
            out.changed = self.clear_auth_block(snap.provider);
            return out;
        }
        let samples = extract_samples(snap);
        if samples.is_empty() {
            return out;
        }
        for sample in samples {
            let key = sample.target.key.clone();
            let entry = self.targets.entry(key.clone()).or_default();

            // 1. Tracked active window whose reset time has passed:
            if let Some(prev_reset) = entry.active_resets_at.filter(|&r| now >= r) {
                let fresh_after_reset = sample.observed_at.is_some_and(|at| at >= prev_reset);
                if !fresh_after_reset {
                    continue;
                }
                if let Some(r) = sample.resets_at
                    && r > now
                    && r.saturating_sub(prev_reset) <= WINDOW_SHIFT_MS
                    && !is_rolling_idle_candidate(&sample)
                {
                    entry.active_resets_at = Some(r);
                    out.changed = true;
                    continue;
                }
                entry.active_resets_at = None;
                out.changed = true;
                if is_idle_candidate(&sample) && !sample.blocked && enabled {
                    let anchor_at = if now.saturating_sub(prev_reset) <= MAX_SHARED_ANCHOR_AGE_MS {
                        prev_reset
                    } else {
                        sample.observed_at.unwrap_or(now)
                    };
                    entry.idle = Some(IdleWatch {
                        anchor_at,
                        probe_at: None,
                        probe_resets_at: None,
                        ambiguous_count: 0,
                    });
                }
            }

            // 2. Active (ticking) 5-hour window: record reset time and confirm any pending ping.
            if !is_idle_candidate(&sample) {
                if let Some(resets_at) = sample.resets_at.filter(|&r| r > now) {
                    if entry.active_resets_at != Some(resets_at) {
                        entry.active_resets_at = Some(resets_at);
                        out.changed = true;
                    }
                    if entry.idle.is_some() {
                        entry.idle = None;
                        out.changed = true;
                    }
                    if entry.pending_verify_at.is_some() {
                        entry.last_confirmed_at = Some(now);
                        entry.pending_verify_at = None;
                        entry.pending_verify_observed_at = None;
                        entry.pending_verify_resets_at = None;
                        entry.cooldown_until = None;
                        entry.consecutive_failures = 0;
                        out.changed = true;
                    } else if entry.consecutive_failures > 0
                        || entry.cooldown_until.is_some()
                        || entry.auth_blocked
                    {
                        entry.consecutive_failures = 0;
                        entry.cooldown_until = None;
                        entry.auth_blocked = false;
                        out.changed = true;
                    }
                }
                continue;
            }

            // 3. Idle candidate (0% used / 100% remaining, missing reset or rolling ~5h reset).
            if sample.blocked || !enabled {
                if entry.idle.is_some() {
                    entry.idle = None;
                    out.changed = true;
                }
                continue;
            }

            if self.in_flight.contains(&key) || entry.auth_blocked {
                continue;
            }

            // 3a. Post-ping verification window.
            if let Some(verify_at) = entry.pending_verify_at {
                let verify_due = verify_at.saturating_add(POST_PING_VERIFY_MS);
                if now < verify_due
                    || sample
                        .observed_at
                        .is_none_or(|at| at < verify_due.saturating_sub(OBSERVE_SLACK_MS))
                {
                    continue;
                }
                let shrank = matches!(
                    (
                        entry.pending_verify_resets_at,
                        entry.pending_verify_observed_at,
                        sample.resets_at,
                        sample.observed_at,
                    ),
                    (Some(pre_r), Some(pre_t), Some(post_r), Some(post_t))
                        if pre_r.saturating_sub(pre_t) - post_r.saturating_sub(post_t) >= PROBE_MIN_DT_MS
                );
                entry.pending_verify_at = None;
                entry.pending_verify_observed_at = None;
                entry.pending_verify_resets_at = None;
                entry.idle = None;
                if shrank && let Some(r) = sample.resets_at {
                    entry.active_resets_at = Some(r);
                    entry.last_confirmed_at = Some(now);
                    entry.cooldown_until = None;
                    entry.consecutive_failures = 0;
                } else {
                    entry.consecutive_failures = entry.consecutive_failures.saturating_add(1);
                    entry.cooldown_until =
                        Some(now.saturating_add(failure_backoff_ms(entry.consecutive_failures)));
                }
                out.changed = true;
                continue;
            }

            let Some(observed_at) = sample.observed_at else {
                continue;
            };
            if entry.idle.is_none() {
                entry.idle = Some(IdleWatch {
                    anchor_at: observed_at,
                    probe_at: None,
                    probe_resets_at: None,
                    ambiguous_count: 0,
                });
                out.changed = true;
            }

            let cooldown = entry.effective_cooldown_until();
            if now < cooldown {
                continue;
            }

            let anchor_at = entry.idle.as_ref().map_or(observed_at, |i| i.anchor_at);
            let stagger_due = anchor_at.saturating_add(RESET_GRACE_MS).max(cooldown);
            if now < stagger_due || observed_at < stagger_due.saturating_sub(OBSERVE_SLACK_MS) {
                continue;
            }

            // 3c. Rolling-reset providers require a 25s two-probe check right before sending.
            if is_rolling_idle_candidate(&sample) {
                let Some(resets_at) = sample.resets_at else {
                    continue;
                };
                let Some(idle) = entry.idle.as_mut() else {
                    continue;
                };
                match (idle.probe_at, idle.probe_resets_at) {
                    (None, _) | (_, None) => {
                        idle.probe_at = Some(observed_at);
                        idle.probe_resets_at = Some(resets_at);
                        out.changed = true;
                        continue;
                    }
                    (Some(probe_at), Some(probe_resets_at)) => {
                        let dt = observed_at.saturating_sub(probe_at);
                        if dt < PROBE_MIN_DT_MS {
                            continue;
                        }
                        let dr = resets_at.saturating_sub(probe_resets_at);
                        if dr.abs() <= PROBE_JITTER_MS {
                            // `resets_at` stayed pinned -> timer IS ticking.
                            entry.active_resets_at = Some(resets_at);
                            entry.idle = None;
                            entry.consecutive_failures = 0;
                            entry.cooldown_until = None;
                            out.changed = true;
                            continue;
                        }
                        let sliding = (dr - dt).abs() <= PROBE_JITTER_MS;
                        if !sliding {
                            let next_amb = idle.ambiguous_count.saturating_add(1);
                            if next_amb <= MAX_AMBIGUOUS_PROBES {
                                idle.probe_at = Some(observed_at);
                                idle.probe_resets_at = Some(resets_at);
                                idle.ambiguous_count = next_amb;
                                out.changed = true;
                                continue;
                            }
                        }
                    }
                }
            }

            // 3d. Confirmed stopped 5-hour timer -> persist attempt BEFORE spawning the CLI.
            entry.last_attempt_at = Some(now);
            entry.idle = None;
            entry.cooldown_until = None;
            entry.in_flight_observed_at = Some(observed_at);
            entry.in_flight_resets_at = sample.resets_at;
            self.in_flight.insert(key);
            out.changed = true;
            out.trigger.push(sample.target);
        }
        out
    }

    pub fn finish(&mut self, target: &PingTarget, outcome: &PingOutcome, now: i64) -> bool {
        self.in_flight.remove(&target.key);
        let entry = self.targets.entry(target.key.clone()).or_default();
        let pre_obs = entry.in_flight_observed_at.take();
        let pre_res = entry.in_flight_resets_at.take();
        if outcome.ok {
            entry.pending_verify_at = Some(now);
            entry.pending_verify_observed_at = pre_obs;
            entry.pending_verify_resets_at = pre_res;
            entry.cooldown_until = None;
            entry.auth_blocked = false;
            true
        } else if outcome.auth_error {
            entry.auth_blocked = true;
            entry.idle = None;
            true
        } else {
            entry.consecutive_failures = entry.consecutive_failures.saturating_add(1);
            let wait = failure_backoff_ms(entry.consecutive_failures);
            let wait = if outcome.skipped {
                wait.max(SKIP_COOLDOWN_MS)
            } else {
                wait
            };
            entry.cooldown_until = Some(now.saturating_add(wait));
            true
        }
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

fn claude_stream_error(stdout: &str) -> Option<String> {
    for line in stdout.lines() {
        let trimmed = line.trim();
        if !trimmed.starts_with('{') {
            continue;
        }
        let Ok(v) = serde_json::from_str::<Value>(trimmed) else {
            continue;
        };
        if v.get("is_error").and_then(Value::as_bool) == Some(true) {
            if let Some(s) = v
                .get("result")
                .or_else(|| v.get("error"))
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
            {
                return Some(s.to_string());
            }
            return Some("claude reported an error result".to_string());
        }
    }
    None
}

fn agy_json_error(stdout: &str) -> Option<String> {
    let trimmed = stdout.trim();
    if !trimmed.starts_with('{') {
        return None;
    }
    let v = serde_json::from_str::<Value>(trimmed).ok()?;
    let status = v.get("status").and_then(Value::as_str)?;
    if status == "SUCCESS" {
        return None;
    }
    let detail = ["error", "message"]
        .iter()
        .filter_map(|k| v.get(*k).and_then(Value::as_str).map(str::trim))
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join(" ");
    Some(if detail.is_empty() {
        format!("agy status {status}")
    } else {
        detail
    })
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
            auth_error: false,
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
                Ok(out) => {
                    let combined = out.text();
                    let auth_error = claude::is_auth_error(&combined);
                    let stream_err = claude_stream_error(&out.stdout);
                    if out.success() && !auth_error && stream_err.is_none() {
                        PingOutcome {
                            ok: true,
                            skipped: false,
                            auth_error: false,
                            model: Some("haiku".to_string()),
                            detail: None,
                        }
                    } else {
                        PingOutcome {
                            ok: false,
                            skipped: false,
                            auth_error,
                            model: Some("haiku".to_string()),
                            detail: Some(
                                stream_err
                                    .map(|s| redact::summarize(&s))
                                    .filter(|s| !s.is_empty())
                                    .unwrap_or_else(|| failure_detail("claude", &out)),
                            ),
                        }
                    }
                }
                Err(e) => PingOutcome {
                    ok: false,
                    skipped: false,
                    auth_error: false,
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
                    auth_error: false,
                    model: Some(label),
                    detail: None,
                },
                Ok(out) => {
                    let auth_error = codex::is_auth_error(&out.text());
                    PingOutcome {
                        ok: false,
                        skipped: false,
                        auth_error,
                        model: Some(label),
                        detail: Some(failure_detail("codex", &out)),
                    }
                }
                Err(e) => PingOutcome {
                    ok: false,
                    skipped: false,
                    auth_error: false,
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
                    auth_error: false,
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
                                    auth_error: antigravity::is_auth_error(&o.text()),
                                    model: None,
                                    detail: Some(failure_detail("agy models", &o)),
                                };
                            }
                            Err(e) => {
                                return PingOutcome {
                                    ok: false,
                                    skipped: false,
                                    auth_error: false,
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
                    auth_error: false,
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
                Ok(out) => {
                    let combined = out.text();
                    let auth_error = antigravity::is_auth_error(&combined);
                    let json_err = agy_json_error(&out.stdout);
                    if out.success() && !auth_error && json_err.is_none() {
                        PingOutcome {
                            ok: true,
                            skipped: false,
                            auth_error: false,
                            model: Some(picked),
                            detail: None,
                        }
                    } else {
                        PingOutcome {
                            ok: false,
                            skipped: false,
                            auth_error,
                            model: Some(picked),
                            detail: Some(
                                json_err
                                    .map(|s| redact::summarize(&s))
                                    .filter(|s| !s.is_empty())
                                    .unwrap_or_else(|| failure_detail("agy", &out)),
                            ),
                        }
                    }
                }
                Err(e) => PingOutcome {
                    ok: false,
                    skipped: false,
                    auth_error: false,
                    model: Some(picked),
                    detail: Some(redact::summarize(&e.to_string())),
                },
            }
        }
        ProviderId::Kiro | ProviderId::Opencode => PingOutcome {
            ok: false,
            skipped: true,
            auth_error: false,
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
    const SEC: i64 = 1_000;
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

    fn ok_outcome() -> PingOutcome {
        PingOutcome {
            ok: true,
            skipped: false,
            auth_error: false,
            model: Some("test".into()),
            detail: None,
        }
    }

    #[test]
    fn restricts_providers_strips_api_keys_and_checks_stagger_slots() {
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
                150_000
            } else {
                240_000
            }
        );
        assert_eq!(PROBE_GAP_MS, 25_000);
        assert_eq!(POST_PING_VERIFY_MS, 75_000);
        assert!(PING_WORDS.len() >= 30);
        assert!(PING_WORDS.contains(&pick_ping_word()));
        assert_eq!(claude_ping_args("hello")[1], "hello");
        assert_eq!(
            codex_ping_args(Some("gpt-6-luna"), "low", Path::new("/tmp"), "no")
                .last()
                .map(String::as_str),
            Some("no")
        );
        assert_eq!(agy_ping_args("gemini-4-hydrogen-low", "hi")[1], "hi");
        assert!(
            claude_stream_error(r#"{"type":"result","is_error":true,"result":"Not logged in"}"#)
                .is_some()
        );
        assert!(agy_json_error(r#"{"status":"ERROR","message":"not signed in"}"#).is_some());
        assert!(agy_json_error(r#"{"status":"SUCCESS","response":"ok"}"#).is_none());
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
    fn starts_idle_rolling_codex_via_two_probes_verifies_and_keeps_running_24_7() {
        let store = scratch("reset-ping-rolling");
        let mut pinger = ResetPinger::load(&store);
        let mut now = T;

        // 1. Already idle at startup (0% used, rolling resets_at = now + 5h + 1.5s).
        let r0 = pinger.observe(
            &snap(
                ProviderId::Codex,
                now,
                0.0,
                Some(now + 5 * HOUR + 1500),
                None,
            ),
            now,
            true,
        );
        assert!(r0.trigger.is_empty());
        assert_eq!(pinger.next_due_at(now), Some(T + RESET_GRACE_MS));

        // 2. At stagger slot -> nudges -> Probe 1 records rolling baseline.
        now = T + RESET_GRACE_MS;
        assert_eq!(pinger.take_due_providers(now), [ProviderId::Codex]);
        let r1 = pinger.observe(
            &snap(
                ProviderId::Codex,
                now,
                0.0,
                Some(now + 5 * HOUR + 1000),
                None,
            ),
            now,
            true,
        );
        assert!(r1.trigger.is_empty());
        assert_eq!(pinger.next_due_at(now), Some(now + PROBE_GAP_MS));

        // 3. At +25s -> Probe 2 shows resets_at slid forward (-0.6s jitter) -> confirmed stopped -> fires!
        now += PROBE_GAP_MS;
        assert_eq!(pinger.take_due_providers(now), [ProviderId::Codex]);
        let r2 = pinger.observe(
            &snap(
                ProviderId::Codex,
                now,
                0.0,
                Some(now + 5 * HOUR - 600),
                None,
            ),
            now,
            true,
        );
        assert_eq!(r2.trigger.len(), 1);
        assert_eq!(r2.trigger[0].provider, ProviderId::Codex);
        pinger.save(&store).unwrap();

        // Reload mid-attempt (crash recovery) must not immediately double-send.
        let mut crashed = ResetPinger::load(&store);
        assert!(
            crashed
                .observe(
                    &snap(
                        ProviderId::Codex,
                        now + MIN,
                        0.0,
                        Some(now + MIN + 5 * HOUR),
                        None
                    ),
                    now + MIN,
                    true,
                )
                .trigger
                .is_empty()
        );

        // 4. Ping finishes ok -> waits 75s verify window -> confirms active even at 0% used.
        let ping_time = now;
        let pinned_reset = ping_time + 5 * HOUR + 2000;
        pinger.finish(&r2.trigger[0], &ok_outcome(), ping_time);
        now = ping_time + 25 * SEC;
        assert!(
            pinger
                .observe(
                    &snap(ProviderId::Codex, now, 0.0, Some(pinned_reset), None),
                    now,
                    true
                )
                .trigger
                .is_empty()
        );
        now = ping_time + POST_PING_VERIFY_MS;
        assert_eq!(pinger.take_due_providers(now), [ProviderId::Codex]);
        assert!(
            pinger
                .observe(
                    &snap(ProviderId::Codex, now, 0.0, Some(pinned_reset), None),
                    now,
                    true
                )
                .trigger
                .is_empty()
        );
        assert_eq!(pinger.next_due_at(now), Some(pinned_reset + RESET_GRACE_MS));

        // 5. 5 hours later (24/7 unattended): starts the next 5-hour window automatically!
        now = pinned_reset + RESET_GRACE_MS;
        assert_eq!(pinger.take_due_providers(now), [ProviderId::Codex]);
        assert!(
            pinger
                .observe(
                    &snap(
                        ProviderId::Codex,
                        now,
                        0.0,
                        Some(now + 5 * HOUR + 1000),
                        None
                    ),
                    now,
                    true,
                )
                .trigger
                .is_empty()
        );
        now += PROBE_GAP_MS;
        assert_eq!(pinger.take_due_providers(now), [ProviderId::Codex]);
        let next_fire = pinger.observe(
            &snap(
                ProviderId::Codex,
                now,
                0.0,
                Some(now + 5 * HOUR + 1200),
                None,
            ),
            now,
            true,
        );
        assert_eq!(next_fire.trigger.len(), 1);
        remove(&store);
    }

    #[test]
    fn skips_rolling_when_pinned_by_other_device_and_handles_mid_gap_ambiguity() {
        // Case A: Another device already pinned resets_at (dr == 0 across 25s).
        let mut pinger = ResetPinger::default();
        let mut now = T;
        pinger.observe(
            &snap(
                ProviderId::Codex,
                now,
                0.0,
                Some(now + 5 * HOUR - 15 * SEC),
                None,
            ),
            now,
            true,
        );
        now = T + RESET_GRACE_MS;
        let pinned = now + 5 * HOUR - 20 * SEC;
        pinger.observe(
            &snap(ProviderId::Codex, now, 0.0, Some(pinned), None),
            now,
            true,
        );
        now += PROBE_GAP_MS;
        let res = pinger.observe(
            &snap(ProviderId::Codex, now, 0.0, Some(pinned), None),
            now,
            true,
        );
        assert!(res.trigger.is_empty());
        assert_eq!(pinger.next_due_at(now), Some(pinned + RESET_GRACE_MS));

        // Case B: Another device pings 13s into the 25s gap -> ambiguous -> re-probe -> pinned -> cancel!
        let mut mid = ResetPinger::default();
        now = T;
        mid.observe(
            &snap(ProviderId::Codex, now, 0.0, Some(now + 5 * HOUR), None),
            now,
            true,
        );
        now = T + RESET_GRACE_MS;
        mid.observe(
            &snap(ProviderId::Codex, now, 0.0, Some(now + 5 * HOUR), None),
            now,
            true,
        );
        let pinned_mid = now + 13 * SEC + 5 * HOUR;
        now += PROBE_GAP_MS;
        assert!(
            mid.observe(
                &snap(ProviderId::Codex, now, 0.0, Some(pinned_mid), None),
                now,
                true
            )
            .trigger
            .is_empty()
        );
        now += PROBE_GAP_MS;
        assert!(
            mid.observe(
                &snap(ProviderId::Codex, now, 0.0, Some(pinned_mid), None),
                now,
                true
            )
            .trigger
            .is_empty()
        );
        assert_eq!(mid.next_due_at(now), Some(pinned_mid + RESET_GRACE_MS));
    }

    #[test]
    fn handles_claude_missing_reset_pre_reset_normalization_and_sleep_recovery() {
        let mut pinger = ResetPinger::default();
        let reset1 = T + HOUR;
        let mut now = T;

        // 0.1% is real usage, not idle.
        pinger.observe(
            &snap(ProviderId::Claude, now, 0.1, Some(reset1), None),
            now,
            true,
        );
        assert_eq!(pinger.next_due_at(now), Some(reset1 + RESET_GRACE_MS));

        // Pre-reset locally normalized 0% tick does NOT fire.
        now = reset1 + RESET_GRACE_MS + 5 * SEC;
        assert!(
            pinger
                .observe(
                    &snap(ProviderId::Claude, T + 55 * MIN, 0.0, None, None),
                    now,
                    true
                )
                .trigger
                .is_empty()
        );

        // Fresh post-reset observation fires immediately at R + grace.
        let fired = pinger.observe(&snap(ProviderId::Claude, now, 0.0, None, None), now, true);
        assert_eq!(fired.trigger.len(), 1);
        pinger.finish(&fired.trigger[0], &ok_outcome(), now);

        // Waking 2 hours past reset2 starts Claude after stagger delay.
        let reset2 = now + 5 * HOUR;
        now += 10 * SEC;
        pinger.observe(
            &snap(ProviderId::Claude, now, 0.0, Some(reset2), None),
            now,
            true,
        );
        let wake = reset2 + 2 * HOUR;
        now = wake;
        assert!(
            pinger
                .observe(&snap(ProviderId::Claude, now, 0.0, None, None), now, true)
                .trigger
                .is_empty()
        );
        now = wake + RESET_GRACE_MS;
        let fired2 = pinger.observe(&snap(ProviderId::Claude, now, 0.0, None, None), now, true);
        assert_eq!(fired2.trigger.len(), 1);
    }

    #[test]
    fn skips_exhausted_blocked_stale_disabled_unsupported_and_backs_off() {
        let mut now = T;

        // Weekly 100% cap -> never arms.
        let mut weekly = ResetPinger::default();
        weekly.observe(
            &snap(ProviderId::Claude, now, 0.0, None, Some(100.0)),
            now,
            true,
        );
        assert_eq!(weekly.next_due_at(now), None);

        // 5h 100% used -> active, never triggers before reset.
        let mut full5 = ResetPinger::default();
        full5.observe(
            &snap(ProviderId::Codex, now, 100.0, Some(now + HOUR), None),
            now,
            true,
        );
        assert!(full5.take_due_providers(now).is_empty());

        // blocked_by -> skipped.
        let mut blocked = ResetPinger::default();
        let mut bsnap = snap(ProviderId::Claude, now, 0.0, None, None);
        bsnap.blocked_by = Some(BlockedBy {
            kind: WindowKind::SevenDay,
            label: "7d".into(),
            resets_at: None,
        });
        blocked.observe(&bsnap, now, true);
        assert_eq!(blocked.next_due_at(now), None);

        // Disabled & unsupported -> skipped.
        let mut off = ResetPinger::default();
        off.observe(&snap(ProviderId::Claude, now, 0.0, None, None), now, false);
        assert_eq!(off.next_due_at(now), None);
        off.observe(&snap(ProviderId::Opencode, now, 0.0, None, None), now, true);
        assert_eq!(off.next_due_at(now), None);

        // Failure exponential backoff (15m -> 1h -> 4h) and auth pause.
        let mut fail = ResetPinger::default();
        fail.observe(&snap(ProviderId::Claude, now, 0.0, None, None), now, true);
        now += RESET_GRACE_MS;
        let f1 = fail.observe(&snap(ProviderId::Claude, now, 0.0, None, None), now, true);
        assert_eq!(f1.trigger.len(), 1);
        fail.finish(&f1.trigger[0], &PingOutcome::failed("timeout"), now);
        now += 10 * MIN;
        assert!(
            fail.observe(&snap(ProviderId::Claude, now, 0.0, None, None), now, true)
                .trigger
                .is_empty()
        );
        now += 5 * MIN;
        let f2 = fail.observe(&snap(ProviderId::Claude, now, 0.0, None, None), now, true);
        assert_eq!(f2.trigger.len(), 1);
        fail.finish(
            &f2.trigger[0],
            &PingOutcome {
                ok: false,
                skipped: false,
                auth_error: true,
                model: None,
                detail: Some("not logged in".into()),
            },
            now,
        );
        assert_eq!(fail.next_due_at(now), None);
        now += 5 * HOUR;
        assert!(
            fail.observe(&snap(ProviderId::Claude, now, 0.0, None, None), now, true)
                .trigger
                .is_empty()
        );

        // Unverified exit-0 ping backs off 15m after 75s instead of 4h lockout.
        let mut nopin = ResetPinger::default();
        nopin.observe(&snap(ProviderId::Claude, now, 0.0, None, None), now, true);
        now += RESET_GRACE_MS;
        let p1 = nopin.observe(&snap(ProviderId::Claude, now, 0.0, None, None), now, true);
        assert_eq!(p1.trigger.len(), 1);
        nopin.finish(&p1.trigger[0], &ok_outcome(), now);
        now += POST_PING_VERIFY_MS;
        assert!(
            nopin
                .observe(&snap(ProviderId::Claude, now, 0.0, None, None), now, true)
                .trigger
                .is_empty()
        );
        now += 15 * MIN;
        assert!(
            nopin
                .observe(&snap(ProviderId::Claude, now, 0.0, None, None), now, true)
                .trigger
                .is_empty()
        );
        now += RESET_GRACE_MS;
        let p2 = nopin.observe(&snap(ProviderId::Claude, now, 0.0, None, None), now, true);
        assert_eq!(p2.trigger.len(), 1);
    }

    #[test]
    fn loads_legacy_v1_state_and_tracks_antigravity_groups_independently() {
        let store = scratch("reset-ping-legacy");
        let reset1 = T + HOUR;
        let legacy = json!({
            "version": 1,
            "targets": {
                "claude": {
                    "armed": { "resetsAt": reset1, "peakUsed": 40.0, "wasHigh": false, "origin": "ping" },
                    "lastPingAt": T - 2 * HOUR
                }
            }
        });
        store
            .write(RESET_PING_FILE, legacy.to_string().as_bytes())
            .unwrap();
        let mut pinger = ResetPinger::load(&store);
        assert_eq!(pinger.next_due_at(T), Some(reset1 + RESET_GRACE_MS));

        let mut now = reset1 + RESET_GRACE_MS;
        let fired = pinger.observe(&snap(ProviderId::Claude, now, 0.0, None, None), now, true);
        assert_eq!(fired.trigger.len(), 1);
        assert_eq!(fired.trigger[0].provider, ProviderId::Claude);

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
        pinger.observe(&ag(now, 0.0, Some(now + 5 * HOUR), 0.0, None), now, true);
        now += RESET_GRACE_MS;
        let first = pinger.observe(&ag(now, 0.0, Some(now + 5 * HOUR), 0.0, None), now, true);
        assert_eq!(first.trigger.len(), 1);
        assert_eq!(
            first.trigger[0].group.as_deref(),
            Some("Claude and GPT models")
        );
        now += PROBE_GAP_MS;
        let second = pinger.observe(
            &ag(now, 0.0, Some(now + 5 * HOUR), 1.0, Some(now + 5 * HOUR)),
            now,
            true,
        );
        assert_eq!(second.trigger.len(), 1);
        assert_eq!(second.trigger[0].group.as_deref(), Some("Gemini Models"));
        remove(&store);
    }
}
