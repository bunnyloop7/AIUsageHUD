use crate::discover;
use crate::headline::{Look, Thresholds};
use crate::model::{ProviderId, is_false};
use crate::store::Store;
use serde::de::DeserializeOwned;
use serde::ser::SerializeStruct;
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use serde_json::{Map, Value};
use std::collections::BTreeMap;
use std::fs;
use std::io;
use std::path::PathBuf;

pub const CONFIG_FILE: &str = "config.json";
pub const CONFIG_VERSION: u64 = 1;
pub const DEFAULT_TOP_OFFSET: f64 = if cfg!(target_os = "macos") {
    112.0
} else {
    120.0
};
pub const DEFAULT_SHORTCUT: &str = if cfg!(target_os = "macos") {
    "Ctrl+Option+U"
} else {
    "Ctrl+Alt+U"
};
const MAX_TOP_OFFSET: f64 = 1000.0;
const MAX_SHORTCUT: usize = 64;
const MAX_GROUP: usize = 128;
const OPACITY: std::ops::RangeInclusive<f64> = 75.0..=100.0;
const KNOWN: [&str; 31] = [
    "version",
    "providers",
    "layout",
    "compactWindows",
    "compactWindow",
    "display",
    "resetFormat",
    "appearance",
    "highContrast",
    "contentProtection",
    "clickThrough",
    "lockPosition",
    "edgeSnap",
    "hideInFullscreen",
    "warnAt",
    "critAt",
    "language",
    "topOffset",
    "cliPaths",
    "pinned",
    "pill",
    "shortcut",
    "positions",
    "lastMonitor",
    "claudeStatusLine",
    "sharedUsageCache",
    "antigravityGroup",
    "notifications",
    "quietHours",
    "resetPing",
    "backgroundOpacity",
];
const READ_ONLY: [&str; 4] = ["version", "pill", "positions", "lastMonitor"];

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Invalid {
    Unknown,
    ReadOnly,
    Type,
    Range,
    Order,
    Relative,
    Missing,
    NotProgram,
    Shortcut,
}

pub type Rejected = BTreeMap<String, Invalid>;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Layout {
    #[default]
    Compact1Line,
    Dual2Line,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum CompactWindow {
    #[default]
    FiveHour,
    SevenDay,
    Monthly,
    Auto,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Display {
    #[default]
    Used,
    Remaining,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ResetFormat {
    #[default]
    Countdown,
    Datetime,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Appearance {
    #[default]
    Auto,
    Light,
    Dark,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Language {
    #[default]
    Auto,
    Ko,
    En,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum NotifyMode {
    #[default]
    Off,
    WhenHidden,
    Always,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct QuietHours {
    pub start: u16,
    pub end: u16,
}

impl QuietHours {
    pub fn contains(self, minute: u16) -> bool {
        if self.start <= self.end {
            (self.start..self.end).contains(&minute)
        } else {
            minute >= self.start || minute < self.end
        }
    }
}

fn clock(minute: u16) -> String {
    format!("{:02}:{:02}", minute / 60, minute % 60)
}

fn minute_of(text: &str) -> Option<u16> {
    let (hour, minute) = text.split_once(':')?;
    let digits = |s: &str| s.len() == 2 && s.bytes().all(|b| b.is_ascii_digit());
    if !digits(hour) || !digits(minute) {
        return None;
    }
    let (hour, minute) = (hour.parse::<u16>().ok()?, minute.parse::<u16>().ok()?);
    (hour < 24 && minute < 60).then_some(hour * 60 + minute)
}

impl Serialize for QuietHours {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        let mut out = s.serialize_struct("QuietHours", 2)?;
        out.serialize_field("start", &clock(self.start))?;
        out.serialize_field("end", &clock(self.end))?;
        out.end()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProviderEntry {
    pub id: ProviderId,
    pub enabled: bool,
    #[serde(default, skip_serializing_if = "is_false")]
    pub auto_off: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Offset {
    pub right: f64,
    pub top: f64,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HudConfig {
    pub providers: Vec<ProviderEntry>,
    pub layout: Layout,
    pub compact_windows: BTreeMap<ProviderId, CompactWindow>,
    pub display: Display,
    pub reset_format: ResetFormat,
    pub appearance: Appearance,
    pub high_contrast: bool,
    pub content_protection: bool,
    pub click_through: bool,
    pub lock_position: bool,
    pub edge_snap: bool,
    pub hide_in_fullscreen: bool,
    pub warn_at: f64,
    pub crit_at: f64,
    pub language: Language,
    pub top_offset: f64,
    pub cli_paths: BTreeMap<ProviderId, PathBuf>,
    pub pinned: bool,
    pub pill: bool,
    pub shortcut: Option<String>,
    pub positions: BTreeMap<String, Offset>,
    pub last_monitor: Option<String>,
    pub claude_status_line: bool,
    pub shared_usage_cache: bool,
    pub antigravity_group: Option<String>,
    pub notifications: NotifyMode,
    pub quiet_hours: Option<QuietHours>,
    pub reset_ping: bool,
    pub background_opacity: Option<f64>,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Default for HudConfig {
    fn default() -> HudConfig {
        let th = Thresholds::default();
        HudConfig {
            providers: ProviderId::ALL
                .into_iter()
                .map(|id| ProviderEntry {
                    id,
                    enabled: false,
                    auto_off: true,
                })
                .collect(),
            layout: Layout::default(),
            compact_windows: ProviderId::ALL
                .into_iter()
                .map(|id| (id, CompactWindow::default()))
                .collect(),
            display: Display::default(),
            reset_format: ResetFormat::default(),
            appearance: Appearance::default(),
            high_contrast: false,
            content_protection: false,
            click_through: false,
            lock_position: false,
            edge_snap: false,
            hide_in_fullscreen: false,
            warn_at: th.warn_at,
            crit_at: th.crit_at,
            language: Language::default(),
            top_offset: DEFAULT_TOP_OFFSET,
            cli_paths: BTreeMap::new(),
            pinned: true,
            pill: false,
            shortcut: Some(DEFAULT_SHORTCUT.to_string()),
            positions: BTreeMap::new(),
            last_monitor: None,
            claude_status_line: false,
            shared_usage_cache: false,
            antigravity_group: None,
            notifications: NotifyMode::default(),
            quiet_hours: None,
            reset_ping: true,
            background_opacity: None,
            extra: Map::new(),
        }
    }
}

impl<'de> Deserialize<'de> for HudConfig {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<HudConfig, D::Error> {
        Value::deserialize(d).map(|v| HudConfig::from_value(&v))
    }
}

fn field<T: DeserializeOwned>(
    obj: &Map<String, Value>,
    key: &str,
    ok: impl Fn(&T) -> bool,
) -> Option<T> {
    obj.get(key)
        .and_then(|v| T::deserialize(v).ok())
        .filter(|v| ok(v))
}

fn any<T>(_: &T) -> bool {
    true
}

fn entries<T>(
    obj: &Map<String, Value>,
    key: &str,
    parse: impl Fn(&str, &Value) -> Option<T>,
) -> Vec<T> {
    obj.get(key)
        .and_then(Value::as_object)
        .into_iter()
        .flatten()
        .filter_map(|(k, v)| parse(k, v))
        .collect()
}

impl HudConfig {
    pub fn from_value(value: &Value) -> HudConfig {
        let empty = Map::new();
        let obj = value.as_object().unwrap_or(&empty);
        let d = HudConfig::default();
        let mut providers: Vec<ProviderEntry> = Vec::new();
        for entry in obj
            .get("providers")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
        {
            if let Ok(mut e) = ProviderEntry::deserialize(entry)
                && !providers.iter().any(|p| p.id == e.id)
            {
                e.auto_off &= !e.enabled;
                providers.push(e);
            }
        }
        for entry in d.providers {
            if !providers.iter().any(|p| p.id == entry.id) {
                providers.push(entry);
            }
        }
        let pct = |v: &f64| v.is_finite() && *v > 0.0 && *v <= 100.0;
        let mut warn_at = field(obj, "warnAt", |v: &f64| pct(v) && *v < 100.0).unwrap_or(d.warn_at);
        let mut crit_at = field(obj, "critAt", pct).unwrap_or(d.crit_at);
        if warn_at >= crit_at {
            (warn_at, crit_at) = (d.warn_at, d.crit_at);
        }
        let legacy: CompactWindow = field(obj, "compactWindow", any).unwrap_or_default();
        HudConfig {
            providers,
            layout: field(obj, "layout", any).unwrap_or(d.layout),
            compact_windows: ProviderId::ALL
                .into_iter()
                .map(|id| {
                    let chosen = obj
                        .get("compactWindows")
                        .and_then(|m| m.get(id.as_str()))
                        .and_then(|v| CompactWindow::deserialize(v).ok());
                    (id, chosen.unwrap_or(legacy))
                })
                .collect(),
            display: field(obj, "display", any).unwrap_or(d.display),
            reset_format: field(obj, "resetFormat", any).unwrap_or(d.reset_format),
            appearance: field(obj, "appearance", any).unwrap_or(d.appearance),
            high_contrast: field(obj, "highContrast", any).unwrap_or(d.high_contrast),
            content_protection: field(obj, "contentProtection", any)
                .unwrap_or(d.content_protection),
            click_through: field(obj, "clickThrough", any).unwrap_or(d.click_through),
            lock_position: field(obj, "lockPosition", any).unwrap_or(d.lock_position),
            edge_snap: field(obj, "edgeSnap", any).unwrap_or(d.edge_snap),
            hide_in_fullscreen: field(obj, "hideInFullscreen", any).unwrap_or(d.hide_in_fullscreen),
            warn_at,
            crit_at,
            language: field(obj, "language", any).unwrap_or(d.language),
            top_offset: field(obj, "topOffset", |v: &f64| {
                v.is_finite() && (0.0..=MAX_TOP_OFFSET).contains(v)
            })
            .unwrap_or(d.top_offset),
            cli_paths: entries(obj, "cliPaths", |k, v| {
                let id = ProviderId::deserialize(&Value::String(k.to_string())).ok()?;
                let path = PathBuf::from(v.as_str()?);
                path.is_absolute().then_some((id, path))
            })
            .into_iter()
            .collect(),
            pinned: field(obj, "pinned", any).unwrap_or(d.pinned),
            pill: field(obj, "pill", any).unwrap_or(d.pill),
            shortcut: field(obj, "shortcut", |s: &Option<String>| {
                s.as_ref()
                    .is_none_or(|s| !s.trim().is_empty() && s.len() <= MAX_SHORTCUT)
            })
            .unwrap_or(d.shortcut),
            positions: entries(obj, "positions", |k, v| {
                let o = Offset::deserialize(v).ok()?;
                (!k.is_empty() && o.right.is_finite() && o.top.is_finite())
                    .then(|| (k.to_string(), o))
            })
            .into_iter()
            .collect(),
            last_monitor: field(obj, "lastMonitor", |s: &Option<String>| {
                s.as_ref().is_none_or(|s| !s.is_empty())
            })
            .unwrap_or(d.last_monitor),
            claude_status_line: field(obj, "claudeStatusLine", any).unwrap_or(d.claude_status_line),
            shared_usage_cache: field(obj, "sharedUsageCache", any).unwrap_or(d.shared_usage_cache),
            antigravity_group: obj
                .get("antigravityGroup")
                .and_then(|v| group_patch(v).ok())
                .unwrap_or(d.antigravity_group),
            notifications: field(obj, "notifications", any).unwrap_or(d.notifications),
            quiet_hours: obj
                .get("quietHours")
                .and_then(|v| quiet_patch(v).ok())
                .unwrap_or(d.quiet_hours),
            reset_ping: field(obj, "resetPing", any).unwrap_or(d.reset_ping),
            background_opacity: field(obj, "backgroundOpacity", |v: &f64| OPACITY.contains(v)),
            extra: obj
                .iter()
                .filter(|(k, _)| !KNOWN.contains(&k.as_str()))
                .map(|(k, v)| (k.clone(), v.clone()))
                .collect(),
        }
    }

    pub fn patched(&self, patch: &Map<String, Value>) -> Result<HudConfig, Rejected> {
        let mut next = self.clone();
        let mut errors = Rejected::new();
        for (key, value) in patch {
            let applied = match key.as_str() {
                "providers" => provider_patch(value, &self.providers).map(|p| next.providers = p),
                "layout" => parse(value).map(|v| next.layout = v),
                "compactWindows" => window_patch(value, &mut next.compact_windows, &mut errors),
                "display" => parse(value).map(|v| next.display = v),
                "resetFormat" => parse(value).map(|v| next.reset_format = v),
                "appearance" => parse(value).map(|v| next.appearance = v),
                "language" => parse(value).map(|v| next.language = v),
                "highContrast" => parse(value).map(|v| next.high_contrast = v),
                "contentProtection" => parse(value).map(|v| next.content_protection = v),
                "clickThrough" => parse(value).map(|v| next.click_through = v),
                "lockPosition" => parse(value).map(|v| next.lock_position = v),
                "edgeSnap" => parse(value).map(|v| next.edge_snap = v),
                "hideInFullscreen" => parse(value).map(|v| next.hide_in_fullscreen = v),
                "pinned" => parse(value).map(|v| next.pinned = v),
                "claudeStatusLine" => parse(value).map(|v| next.claude_status_line = v),
                "sharedUsageCache" => parse(value).map(|v| next.shared_usage_cache = v),
                "warnAt" => ranged(value, |v| v > 0.0 && v < 100.0).map(|v| next.warn_at = v),
                "critAt" => ranged(value, |v| v > 0.0 && v <= 100.0).map(|v| next.crit_at = v),
                "topOffset" => ranged(value, |v| (0.0..=MAX_TOP_OFFSET).contains(&v))
                    .map(|v| next.top_offset = v),
                "shortcut" => shortcut_patch(value).map(|v| next.shortcut = v),
                "antigravityGroup" => group_patch(value).map(|v| next.antigravity_group = v),
                "notifications" => parse(value).map(|v| next.notifications = v),
                "quietHours" => quiet_patch(value).map(|v| next.quiet_hours = v),
                "resetPing" => parse(value).map(|v| next.reset_ping = v),
                "backgroundOpacity" => opacity_patch(value).map(|v| next.background_opacity = v),
                "cliPaths" => cli_patch(value, &mut next.cli_paths, &mut errors),
                k if READ_ONLY.contains(&k) => Err(Invalid::ReadOnly),
                _ => Err(Invalid::Unknown),
            };
            if let Err(e) = applied {
                errors.insert(key.clone(), e);
            }
        }
        if next.warn_at >= next.crit_at {
            for key in ["warnAt", "critAt"]
                .into_iter()
                .filter(|k| patch.contains_key(*k))
            {
                errors.entry(key.to_string()).or_insert(Invalid::Order);
            }
        }
        if errors.is_empty() {
            Ok(next)
        } else {
            Err(errors)
        }
    }

    pub fn to_json(&self) -> String {
        let mut value = serde_json::to_value(self).unwrap_or(Value::Null);
        if let Some(obj) = value.as_object_mut() {
            obj.insert("version".into(), CONFIG_VERSION.into());
        }
        serde_json::to_string_pretty(&value).unwrap_or_default()
    }

    pub fn thresholds(&self) -> Thresholds {
        Thresholds {
            warn_at: self.warn_at,
            crit_at: self.crit_at,
        }
    }

    pub fn look(&self, provider: ProviderId) -> Look {
        Look {
            thresholds: self.thresholds(),
            compact: self
                .compact_windows
                .get(&provider)
                .copied()
                .unwrap_or_default(),
            group: self
                .antigravity_group
                .clone()
                .filter(|_| provider == ProviderId::Antigravity),
        }
    }

    pub fn enabled(&self) -> Vec<ProviderId> {
        self.providers
            .iter()
            .filter(|p| p.enabled)
            .map(|p| p.id)
            .collect()
    }

    pub fn is_enabled(&self, provider: ProviderId) -> bool {
        self.providers.iter().any(|p| p.id == provider && p.enabled)
    }

    pub fn awaiting_install(&self) -> Vec<ProviderId> {
        self.providers
            .iter()
            .filter(|p| p.auto_off)
            .map(|p| p.id)
            .collect()
    }

    pub fn reconcile(&mut self, installed: &[ProviderId]) -> bool {
        let mut changed = false;
        for p in &mut self.providers {
            if p.auto_off && installed.contains(&p.id) {
                p.enabled = true;
                p.auto_off = false;
                changed = true;
            }
        }
        changed
    }
}

fn parse<T: DeserializeOwned>(value: &Value) -> Result<T, Invalid> {
    T::deserialize(value).map_err(|_| Invalid::Type)
}

fn ranged(value: &Value, ok: impl Fn(f64) -> bool) -> Result<f64, Invalid> {
    let v = value.as_f64().ok_or(Invalid::Type)?;
    if v.is_finite() && ok(v) {
        Ok(v)
    } else {
        Err(Invalid::Range)
    }
}

fn opacity_patch(value: &Value) -> Result<Option<f64>, Invalid> {
    if value.is_null() {
        return Ok(None);
    }
    ranged(value, |v| OPACITY.contains(&v)).map(Some)
}

fn provider_patch(
    value: &Value,
    previous: &[ProviderEntry],
) -> Result<Vec<ProviderEntry>, Invalid> {
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Entry {
        id: ProviderId,
        enabled: bool,
    }
    let list: Vec<Entry> = parse(value)?;
    let mut out: Vec<ProviderEntry> = Vec::new();
    for e in list {
        if out.iter().any(|p| p.id == e.id) {
            return Err(Invalid::Type);
        }
        let kept = previous
            .iter()
            .any(|p| p.id == e.id && p.auto_off && p.enabled == e.enabled);
        out.push(ProviderEntry {
            id: e.id,
            enabled: e.enabled,
            auto_off: kept && !e.enabled,
        });
    }
    for p in previous {
        if !out.iter().any(|o| o.id == p.id) {
            out.push(*p);
        }
    }
    Ok(out)
}

fn shortcut_patch(value: &Value) -> Result<Option<String>, Invalid> {
    match value {
        Value::Null => Ok(None),
        Value::String(s) if !s.trim().is_empty() && s.trim().len() <= MAX_SHORTCUT => {
            Ok(Some(s.trim().to_string()))
        }
        Value::String(_) => Err(Invalid::Range),
        _ => Err(Invalid::Type),
    }
}

fn group_patch(value: &Value) -> Result<Option<String>, Invalid> {
    match value {
        Value::Null => Ok(None),
        Value::String(s) if !s.trim().is_empty() && s.trim().chars().count() <= MAX_GROUP => {
            Ok(Some(s.trim().to_string()))
        }
        Value::String(_) => Err(Invalid::Range),
        _ => Err(Invalid::Type),
    }
}

fn quiet_patch(value: &Value) -> Result<Option<QuietHours>, Invalid> {
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Span {
        start: String,
        end: String,
    }
    if value.is_null() {
        return Ok(None);
    }
    let span: Span = parse(value)?;
    match (minute_of(&span.start), minute_of(&span.end)) {
        (Some(start), Some(end)) if start != end => Ok(Some(QuietHours { start, end })),
        _ => Err(Invalid::Range),
    }
}

fn cli_patch(
    value: &Value,
    paths: &mut BTreeMap<ProviderId, PathBuf>,
    errors: &mut Rejected,
) -> Result<(), Invalid> {
    let obj = value.as_object().ok_or(Invalid::Type)?;
    for (k, v) in obj {
        let checked = ProviderId::deserialize(&Value::String(k.clone()))
            .map_err(|_| Invalid::Unknown)
            .and_then(|id| match v {
                Value::Null => Ok((id, None)),
                Value::String(s) => check_program(s).map(|p| (id, p)),
                _ => Err(Invalid::Type),
            });
        match checked {
            Ok((id, Some(path))) => {
                paths.insert(id, path);
            }
            Ok((id, None)) => {
                paths.remove(&id);
            }
            Err(e) => {
                errors.insert(format!("cliPaths.{k}"), e);
            }
        }
    }
    Ok(())
}

fn window_patch(
    value: &Value,
    windows: &mut BTreeMap<ProviderId, CompactWindow>,
    errors: &mut Rejected,
) -> Result<(), Invalid> {
    let obj = value.as_object().ok_or(Invalid::Type)?;
    for (k, v) in obj {
        let checked = ProviderId::deserialize(&Value::String(k.clone()))
            .map_err(|_| Invalid::Unknown)
            .and_then(|id| parse(v).map(|w| (id, w)));
        match checked {
            Ok((id, w)) => {
                windows.insert(id, w);
            }
            Err(e) => {
                errors.insert(format!("compactWindows.{k}"), e);
            }
        }
    }
    Ok(())
}

pub fn check_program(path: &str) -> Result<Option<PathBuf>, Invalid> {
    let path = path.trim();
    if path.is_empty() {
        return Ok(None);
    }
    let path = PathBuf::from(path);
    if !path.is_absolute() {
        Err(Invalid::Relative)
    } else if !path.exists() {
        Err(Invalid::Missing)
    } else if !discover::is_program(&path) {
        Err(Invalid::NotProgram)
    } else {
        Ok(Some(path))
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ConfigState {
    Fresh,
    Loaded,
    Recovered(PathBuf),
    Newer(u64),
    Unreadable,
}

#[derive(Clone, Debug, PartialEq)]
pub struct LoadedConfig {
    pub config: HudConfig,
    pub state: ConfigState,
}

impl LoadedConfig {
    pub fn writable(&self) -> bool {
        !matches!(self.state, ConfigState::Newer(_) | ConfigState::Unreadable)
    }
}

pub fn load_config(store: &Store, now: i64) -> LoadedConfig {
    let text = match store.read(CONFIG_FILE) {
        Ok(Some(text)) => text,
        Ok(None) => {
            return LoadedConfig {
                config: HudConfig::default(),
                state: ConfigState::Fresh,
            };
        }
        Err(_) => {
            return LoadedConfig {
                config: HudConfig::default(),
                state: ConfigState::Unreadable,
            };
        }
    };
    match serde_json::from_str::<Value>(&text) {
        Ok(value @ Value::Object(_)) => {
            let version = value
                .get("version")
                .map_or(Some(CONFIG_VERSION), Value::as_u64);
            LoadedConfig {
                config: HudConfig::from_value(&value),
                state: match version {
                    Some(v) if v > CONFIG_VERSION => ConfigState::Newer(v),
                    _ => ConfigState::Loaded,
                },
            }
        }
        _ => {
            let stamp = jiff::Timestamp::from_millisecond(now)
                .unwrap_or(jiff::Timestamp::UNIX_EPOCH)
                .strftime("%Y%m%dT%H%M%SZ");
            let aside = store.path(&format!("config.corrupt-{stamp}.json"));
            LoadedConfig {
                config: HudConfig::default(),
                state: match fs::rename(store.path(CONFIG_FILE), &aside) {
                    Ok(()) => ConfigState::Recovered(aside),
                    Err(_) => ConfigState::Unreadable,
                },
            }
        }
    }
}

pub fn save_config(store: &Store, config: &HudConfig) -> io::Result<()> {
    store.write(CONFIG_FILE, config.to_json().as_bytes())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::tests::{remove, scratch};
    use serde_json::json;

    #[test]
    fn notifications_default_off_and_round_trip_with_quiet_hours() {
        let d = HudConfig::default();
        assert_eq!((d.notifications, d.quiet_hours), (NotifyMode::Off, None));
        let old = HudConfig::from_value(&serde_json::json!({"version": 1, "pinned": false}));
        assert_eq!(
            (old.notifications, old.quiet_hours),
            (NotifyMode::Off, None)
        );

        let patch = serde_json::json!({"notifications": "whenHidden", "quietHours": {"start": "22:30", "end": "07:05"}});
        let on = d.patched(patch.as_object().unwrap()).unwrap();
        assert_eq!(on.notifications, NotifyMode::WhenHidden);
        assert_eq!(
            on.quiet_hours,
            Some(QuietHours {
                start: 1350,
                end: 425
            })
        );
        let value: Value = serde_json::from_str(&on.to_json()).unwrap();
        assert_eq!(value["notifications"], "whenHidden");
        assert_eq!(
            value["quietHours"],
            serde_json::json!({"start": "22:30", "end": "07:05"})
        );
        assert_eq!(HudConfig::from_value(&value), on);

        let off = on
            .patched(serde_json::json!({"quietHours": null}).as_object().unwrap())
            .unwrap();
        assert_eq!(off.quiet_hours, None);
    }

    #[test]
    fn bad_notification_settings_are_refused_or_ignored() {
        for (value, code) in [
            (
                serde_json::json!({"notifications": "loud"}),
                ("notifications", Invalid::Type),
            ),
            (
                serde_json::json!({"quietHours": "22-07"}),
                ("quietHours", Invalid::Type),
            ),
            (
                serde_json::json!({"quietHours": {"start": "24:00", "end": "07:00"}}),
                ("quietHours", Invalid::Range),
            ),
            (
                serde_json::json!({"quietHours": {"start": "7:00", "end": "08:00"}}),
                ("quietHours", Invalid::Range),
            ),
            (
                serde_json::json!({"quietHours": {"start": "08:00", "end": "08:00"}}),
                ("quietHours", Invalid::Range),
            ),
        ] {
            let errors = HudConfig::default()
                .patched(value.as_object().unwrap())
                .unwrap_err();
            assert_eq!(
                errors,
                Rejected::from([(code.0.to_string(), code.1)]),
                "{value}"
            );
            let loaded = HudConfig::from_value(&value);
            assert_eq!(
                (loaded.notifications, loaded.quiet_hours),
                (NotifyMode::Off, None)
            );
        }
    }

    fn every(w: CompactWindow) -> BTreeMap<ProviderId, CompactWindow> {
        ProviderId::ALL.into_iter().map(|id| (id, w)).collect()
    }

    #[test]
    fn defaults_and_round_trip() {
        let d = HudConfig::default();
        assert_eq!((d.warn_at, d.crit_at), (75.0, 90.0));
        assert!(d.pinned && !d.pill && !d.content_protection && !d.claude_status_line);
        assert!(!d.click_through && !d.lock_position);
        assert_eq!(d.shortcut.as_deref(), Some(DEFAULT_SHORTCUT));
        assert_eq!(
            d.top_offset,
            if cfg!(target_os = "macos") {
                112.0
            } else {
                120.0
            }
        );
        let v: Value = serde_json::from_str(&d.to_json()).unwrap();
        assert_eq!(v["version"], 1);
        assert_eq!(v["layout"], "compact1Line");
        assert_eq!(v["compactWindows"]["opencode"], "fiveHour");
        assert_eq!(v["compactWindows"].as_object().unwrap().len(), 5);
        assert!(v.get("compactWindow").is_none());
        assert_eq!(v["resetFormat"], "countdown");
        assert_eq!(v["claudeStatusLine"], false);
        assert_eq!(
            (&v["clickThrough"], &v["lockPosition"]),
            (&json!(false), &json!(false))
        );
        assert_eq!(
            v["providers"][0],
            json!({"id": "claude", "enabled": false, "autoOff": true})
        );
        assert_eq!(HudConfig::from_value(&v), d);
        let dual: HudConfig = serde_json::from_value(
            json!({"layout": "dual2Line", "display": "remaining", "language": "ko", "compactWindow": "monthly"}),
        )
        .unwrap();
        assert_eq!(
            (
                dual.layout,
                dual.display,
                dual.language,
                dual.compact_windows[&ProviderId::Kiro]
            ),
            (
                Layout::Dual2Line,
                Display::Remaining,
                Language::Ko,
                CompactWindow::Monthly
            )
        );
    }

    #[test]
    fn invalid_fields_fall_back_alone_and_unknown_fields_survive() {
        let v = json!({
            "version": 1,
            "providers": [{"id": "kiro", "enabled": true}, {"id": "nope", "enabled": true}, {"id": "kiro", "enabled": false}, 7],
            "layout": "triple",
            "compactWindow": "weekly",
            "warnAt": 95,
            "critAt": 80,
            "topOffset": -5,
            "highContrast": "yes",
            "appearance": "dark",
            "cliPaths": {"codex": "relative/codex", "kiro": if cfg!(windows) { "C:\\tools\\kiro-cli.exe" } else { "/opt/kiro-cli" }, "bogus": "/x"},
            "shortcut": null,
            "positions": {"m1": {"right": 14, "top": 120}, "m2": {"right": "x"}, "": {"right": 1, "top": 2}},
            "lastMonitor": "m1",
            "futureFlag": {"a": 1}
        });
        let c = HudConfig::from_value(&v);
        assert_eq!(
            c.providers[0],
            ProviderEntry {
                id: ProviderId::Kiro,
                enabled: true,
                auto_off: false
            }
        );
        assert_eq!(c.providers.len(), 5);
        assert_eq!(c.providers[1].id, ProviderId::Claude);
        assert_eq!(c.layout, Layout::Compact1Line);
        assert_eq!(c.compact_windows, every(CompactWindow::FiveHour));
        assert_eq!((c.warn_at, c.crit_at), (75.0, 90.0));
        assert_eq!(c.top_offset, DEFAULT_TOP_OFFSET);
        assert!(!c.high_contrast);
        assert_eq!(c.appearance, Appearance::Dark);
        assert_eq!(
            c.cli_paths.keys().copied().collect::<Vec<_>>(),
            [ProviderId::Kiro]
        );
        assert_eq!(c.shortcut, None);
        assert_eq!(c.positions.keys().collect::<Vec<_>>(), ["m1"]);
        assert_eq!(c.last_monitor.as_deref(), Some("m1"));
        let back: Value = serde_json::from_str(&c.to_json()).unwrap();
        assert_eq!(back["futureFlag"], json!({"a": 1}));
        assert_eq!(back["shortcut"], Value::Null);

        let ok = HudConfig::from_value(&json!({"warnAt": 50, "critAt": 60}));
        assert_eq!((ok.warn_at, ok.crit_at), (50.0, 60.0));
        let only_crit = HudConfig::from_value(&json!({"critAt": 70}));
        assert_eq!((only_crit.warn_at, only_crit.crit_at), (75.0, 90.0));
    }

    #[test]
    fn detection_turns_on_tools_the_user_never_turned_off() {
        let mut c = HudConfig::default();
        assert!(c.reconcile(&[ProviderId::Codex, ProviderId::Kiro]));
        assert_eq!(c.enabled(), [ProviderId::Codex, ProviderId::Kiro]);
        assert!(!c.reconcile(&[ProviderId::Codex, ProviderId::Kiro]));

        let mut before = c.clone();
        before.extra.insert("x".into(), json!(1));
        let patch = json!({"providers": [
            {"id": "kiro", "enabled": false},
            {"id": "claude", "enabled": false},
            {"id": "codex", "enabled": true}
        ]});
        let edit = before.patched(patch.as_object().unwrap()).unwrap();
        assert_eq!(edit.extra.get("x"), Some(&json!(1)));
        assert_eq!(
            edit.providers.iter().map(|p| p.id).collect::<Vec<_>>(),
            [
                ProviderId::Kiro,
                ProviderId::Claude,
                ProviderId::Codex,
                ProviderId::Antigravity,
                ProviderId::Opencode
            ]
        );
        let mut edit = edit;
        assert_eq!(
            edit.awaiting_install(),
            [
                ProviderId::Claude,
                ProviderId::Antigravity,
                ProviderId::Opencode
            ]
        );
        assert!(edit.reconcile(&ProviderId::ALL));
        assert_eq!(
            edit.enabled(),
            [
                ProviderId::Claude,
                ProviderId::Codex,
                ProviderId::Antigravity,
                ProviderId::Opencode
            ]
        );
    }

    #[test]
    fn patches_change_only_their_fields_and_report_each_reason() {
        let mut base = HudConfig::default();
        base.positions.insert(
            "m1".into(),
            Offset {
                right: 20.0,
                top: 30.0,
            },
        );
        base.last_monitor = Some("m1".into());
        base.pill = true;
        let patch = |v: Value| v.as_object().cloned().unwrap();

        let next = base
            .patched(&patch(json!({
                "layout": "dual2Line",
                "compactWindows": {"codex": "auto"},
                "display": "remaining",
                "resetFormat": "datetime",
                "warnAt": 60,
                "topOffset": 40,
                "shortcut": " Ctrl+Shift+K ",
                "pinned": false,
                "claudeStatusLine": true,
                "clickThrough": true,
                "lockPosition": true
            })))
            .unwrap();
        assert!(next.click_through && next.lock_position);
        assert!(!base.click_through && !base.lock_position);
        let back = HudConfig::from_value(&serde_json::from_str(&next.to_json()).unwrap());
        assert_eq!(back, next);
        assert!(back.extra.is_empty());
        assert!(next.claude_status_line && !base.claude_status_line);
        assert_eq!(next.layout, Layout::Dual2Line);
        assert_eq!(
            next.look(ProviderId::Claude).compact,
            CompactWindow::FiveHour
        );
        assert_eq!(
            next.look(ProviderId::Codex),
            Look {
                thresholds: Thresholds {
                    warn_at: 60.0,
                    crit_at: 90.0
                },
                compact: CompactWindow::Auto,
                group: None
            }
        );
        assert_eq!(next.display, Display::Remaining);
        assert_eq!(next.reset_format, ResetFormat::Datetime);
        assert_eq!((next.warn_at, next.top_offset), (60.0, 40.0));
        assert_eq!(next.shortcut.as_deref(), Some("Ctrl+Shift+K"));
        assert!(!next.pinned && next.pill);
        assert_eq!(next.positions, base.positions);
        assert_eq!(next.last_monitor.as_deref(), Some("m1"));
        let off = base.patched(&patch(json!({"shortcut": null}))).unwrap();
        assert_eq!(off.shortcut, None);

        let errors = base
            .patched(&patch(json!({
                "layout": "triple",
                "compactWindow": "monthly",
                "compactWindows": {"kiro": "yearly", "nope": "auto", "codex": "monthly"},
                "warnAt": 95,
                "critAt": 120,
                "topOffset": "x",
                "highContrast": 1,
                "claudeStatusLine": "yes",
                "clickThrough": "on",
                "lockPosition": 1,
                "positions": {},
                "lastMonitor": "m2",
                "pill": false,
                "brandNew": true,
                "shortcut": "  ",
                "providers": [{"id": "kiro", "enabled": true}, {"id": "kiro", "enabled": false}]
            })))
            .unwrap_err();
        assert_eq!(
            errors,
            Rejected::from([
                ("brandNew".into(), Invalid::Unknown),
                ("claudeStatusLine".into(), Invalid::Type),
                ("clickThrough".into(), Invalid::Type),
                ("compactWindow".into(), Invalid::Unknown),
                ("compactWindows.kiro".into(), Invalid::Type),
                ("compactWindows.nope".into(), Invalid::Unknown),
                ("critAt".into(), Invalid::Range),
                ("highContrast".into(), Invalid::Type),
                ("lastMonitor".into(), Invalid::ReadOnly),
                ("layout".into(), Invalid::Type),
                ("lockPosition".into(), Invalid::Type),
                ("pill".into(), Invalid::ReadOnly),
                ("positions".into(), Invalid::ReadOnly),
                ("providers".into(), Invalid::Type),
                ("shortcut".into(), Invalid::Range),
                ("topOffset".into(), Invalid::Type),
                ("warnAt".into(), Invalid::Order),
            ])
        );
        let crossed = base.patched(&patch(json!({"critAt": 70}))).unwrap_err();
        assert_eq!(crossed, Rejected::from([("critAt".into(), Invalid::Order)]));
        let both = base
            .patched(&patch(json!({"warnAt": 50, "critAt": 70})))
            .unwrap();
        assert_eq!((both.warn_at, both.crit_at), (50.0, 70.0));
    }

    #[test]
    fn each_tool_keeps_its_own_window() {
        let store = scratch("windows");
        store
            .write(
                CONFIG_FILE,
                br#"{"version": 1, "compactWindow": "monthly"}"#,
            )
            .unwrap();
        let old = load_config(&store, 0).config;
        assert_eq!(old.compact_windows, every(CompactWindow::Monthly));
        assert!(old.extra.is_empty());
        save_config(&store, &old).unwrap();
        let saved: Value =
            serde_json::from_str(&store.read(CONFIG_FILE).unwrap().unwrap()).unwrap();
        assert!(saved.get("compactWindow").is_none());
        assert_eq!(saved["version"], 1);
        assert_eq!(
            saved["compactWindows"],
            json!({
                "claude": "monthly", "codex": "monthly", "antigravity": "monthly", "kiro": "monthly", "opencode": "monthly"
            })
        );
        remove(&store);

        let mixed = HudConfig::from_value(&json!({
            "compactWindow": "sevenDay",
            "compactWindows": {"kiro": "monthly", "codex": "yearly", "claude": 5, "bogus": "auto"}
        }));
        let mut want = every(CompactWindow::SevenDay);
        want.insert(ProviderId::Kiro, CompactWindow::Monthly);
        assert_eq!(mixed.compact_windows, want);
        assert!(mixed.extra.is_empty());

        for shape in [Value::Null, json!(["monthly"]), json!(7), json!("monthly")] {
            let c =
                HudConfig::from_value(&json!({"compactWindows": shape, "compactWindow": "yearly"}));
            assert_eq!(c.compact_windows, every(CompactWindow::FiveHour));
            assert!(c.extra.is_empty());
            let back: Value = serde_json::from_str(&c.to_json()).unwrap();
            assert!(back.get("compactWindow").is_none());
        }

        let patch = |v: Value| v.as_object().cloned().unwrap();
        let one = mixed
            .patched(&patch(json!({"compactWindows": {"codex": "auto"}})))
            .unwrap();
        want.insert(ProviderId::Codex, CompactWindow::Auto);
        assert_eq!(one.compact_windows, want);
        assert_eq!(
            one.patched(&patch(
                json!({"compactWindows": {"claude": "auto", "codex": "yearly", "nope": "auto"}})
            )),
            Err(Rejected::from([
                ("compactWindows.codex".into(), Invalid::Type),
                ("compactWindows.nope".into(), Invalid::Unknown),
            ]))
        );
        assert_eq!(
            one.patched(&patch(json!({"compactWindows": "monthly"}))),
            Err(Rejected::from([("compactWindows".into(), Invalid::Type)]))
        );
        assert_eq!(
            one.patched(&patch(json!({"compactWindow": "monthly"}))),
            Err(Rejected::from([("compactWindow".into(), Invalid::Unknown)]))
        );
        let reordered = one
            .patched(&patch(json!({"providers": [
                {"id": "kiro", "enabled": true},
                {"id": "codex", "enabled": false}
            ]})))
            .unwrap();
        assert_eq!(reordered.providers[0].id, ProviderId::Kiro);
        assert_eq!(reordered.compact_windows, want);
        assert_eq!(
            reordered.look(ProviderId::Kiro).compact,
            CompactWindow::Monthly
        );
    }

    #[test]
    fn the_antigravity_group_is_kept_checked_and_only_given_to_antigravity() {
        let d = HudConfig::default();
        assert_eq!(d.antigravity_group, None);
        let v: Value = serde_json::from_str(&d.to_json()).unwrap();
        assert_eq!(v["antigravityGroup"], Value::Null);
        let patch = |v: Value| v.as_object().cloned().unwrap();
        let set = d
            .patched(&patch(json!({"antigravityGroup": "  Gemini Models "})))
            .unwrap();
        assert_eq!(set.antigravity_group.as_deref(), Some("Gemini Models"));
        assert_eq!(
            set.look(ProviderId::Antigravity).group.as_deref(),
            Some("Gemini Models")
        );
        assert_eq!(set.look(ProviderId::Claude).group, None);
        let back = HudConfig::from_value(&serde_json::from_str(&set.to_json()).unwrap());
        assert_eq!(back, set);
        assert!(back.extra.is_empty());
        let cleared = set
            .patched(&patch(json!({"antigravityGroup": null})))
            .unwrap();
        assert_eq!(cleared.antigravity_group, None);
        let long = "g".repeat(129);
        assert_eq!(
            d.patched(&patch(json!({"antigravityGroup": "   "}))),
            Err(Rejected::from([(
                "antigravityGroup".into(),
                Invalid::Range
            )]))
        );
        assert_eq!(
            d.patched(&patch(json!({"antigravityGroup": long}))),
            Err(Rejected::from([(
                "antigravityGroup".into(),
                Invalid::Range
            )]))
        );
        assert_eq!(
            d.patched(&patch(json!({"antigravityGroup": 3}))),
            Err(Rejected::from([("antigravityGroup".into(), Invalid::Type)]))
        );
        assert!(
            d.patched(&patch(json!({"antigravityGroup": "가".repeat(128)})))
                .is_ok()
        );
        for odd in [json!(""), json!(5), json!(["x"])] {
            let c = HudConfig::from_value(&json!({"antigravityGroup": odd}));
            assert_eq!(c.antigravity_group, None);
            assert!(c.extra.is_empty());
        }
    }

    #[test]
    fn cli_paths_are_checked_without_running_them() {
        let store = scratch("cli");
        fs::create_dir_all(store.dir()).unwrap();
        let name = if cfg!(windows) { "tool.exe" } else { "tool" };
        let program = store.path(name);
        fs::write(&program, b"x").unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&program, fs::Permissions::from_mode(0o755)).unwrap();
        }
        let plain = store.path("notes.txt");
        fs::write(&plain, b"x").unwrap();
        let text = |p: &std::path::Path| p.to_string_lossy().into_owned();
        let base = HudConfig::default();
        let patch = |v: Value| v.as_object().cloned().unwrap();

        let set = base
            .patched(&patch(json!({"cliPaths": {"kiro": text(&program)}})))
            .unwrap();
        assert_eq!(set.cli_paths.get(&ProviderId::Kiro), Some(&program));
        let cleared = set
            .patched(&patch(json!({"cliPaths": {"kiro": ""}})))
            .unwrap();
        assert!(cleared.cli_paths.is_empty());
        let errors = base
            .patched(&patch(json!({"cliPaths": {
                "kiro": "relative/kiro-cli",
                "codex": text(&store.path("missing.exe")),
                "claude": text(&plain),
                "nope": text(&program),
                "opencode": 5
            }})))
            .unwrap_err();
        assert_eq!(
            errors,
            Rejected::from([
                ("cliPaths.claude".into(), Invalid::NotProgram),
                ("cliPaths.codex".into(), Invalid::Missing),
                ("cliPaths.kiro".into(), Invalid::Relative),
                ("cliPaths.nope".into(), Invalid::Unknown),
                ("cliPaths.opencode".into(), Invalid::Type),
            ])
        );
        assert_eq!(check_program("  "), Ok(None));
        remove(&store);
    }

    #[test]
    fn background_opacity_is_optional_bounded_saved_and_reset() {
        let d = HudConfig::default();
        assert_eq!(d.background_opacity, None);
        let patch = |v: Value| v.as_object().cloned().unwrap();
        for good in [75.0, 80.5, 92.0, 100.0] {
            let set = d
                .patched(&patch(json!({"backgroundOpacity": good})))
                .unwrap();
            assert_eq!(set.background_opacity, Some(good));
            let saved: Value = serde_json::from_str(&set.to_json()).unwrap();
            assert_eq!(saved["backgroundOpacity"], good);
            assert_eq!(HudConfig::from_value(&saved), set);
            assert!(set.extra.is_empty());
            let reset = set
                .patched(&patch(json!({"backgroundOpacity": null})))
                .unwrap();
            assert_eq!(reset, d);
        }
        for (bad, why) in [
            (json!(74.9), Invalid::Range),
            (json!(100.1), Invalid::Range),
            (json!(0), Invalid::Range),
            (json!(-80), Invalid::Range),
            (json!("80"), Invalid::Type),
            (json!(true), Invalid::Type),
            (json!([80]), Invalid::Type),
        ] {
            assert_eq!(
                d.patched(&patch(json!({"backgroundOpacity": bad}))),
                Err(Rejected::from([("backgroundOpacity".into(), why)]))
            );
        }
        for odd in [json!(74), json!(101), json!("80"), json!(null), json!({})] {
            let c = HudConfig::from_value(&json!({"backgroundOpacity": odd}));
            assert_eq!(c.background_opacity, None);
            assert!(c.extra.is_empty());
        }
        assert_eq!(
            HudConfig::from_value(&json!({"version": 1})).background_opacity,
            None
        );
    }

    #[test]
    fn settings_from_the_previous_version_still_load() {
        let store = scratch("previous");
        let old = r#"{"version": 1, "providers": [{"id": "codex", "enabled": true}], "layout": "dual2Line", "display": "remaining", "resetFormat": "countdown", "appearance": "auto", "highContrast": false, "contentProtection": false, "warnAt": 70, "critAt": 85, "language": "en", "topOffset": 120, "cliPaths": {}, "pinned": true, "pill": false, "shortcut": "Ctrl+Alt+U", "positions": {}}"#;
        store.write(CONFIG_FILE, old.as_bytes()).unwrap();
        let loaded = load_config(&store, 0);
        assert_eq!(loaded.state, ConfigState::Loaded);
        let c = loaded.config;
        assert_eq!(c.compact_windows, every(CompactWindow::FiveHour));
        assert_eq!(
            (c.layout, c.warn_at, c.crit_at),
            (Layout::Dual2Line, 70.0, 85.0)
        );
        assert!(c.extra.is_empty());
        assert!(!c.claude_status_line);
        let on = HudConfig::from_value(&json!({"claudeStatusLine": true}));
        assert!(on.claude_status_line && on.extra.is_empty());
        let odd = HudConfig::from_value(&json!({"claudeStatusLine": "on"}));
        assert!(!odd.claude_status_line && odd.extra.is_empty());
        assert!(!c.click_through && !c.lock_position);
        let ghost = HudConfig::from_value(&json!({"clickThrough": true, "lockPosition": true}));
        assert!(ghost.click_through && ghost.lock_position && ghost.extra.is_empty());
        let junk = HudConfig::from_value(&json!({"clickThrough": "yes", "lockPosition": 0}));
        assert!(!junk.click_through && !junk.lock_position && junk.extra.is_empty());
        remove(&store);
    }

    #[test]
    fn corrupt_and_newer_files() {
        let store = scratch("config");
        assert_eq!(load_config(&store, 0).state, ConfigState::Fresh);

        let c = HudConfig {
            warn_at: 60.0,
            ..HudConfig::default()
        };
        save_config(&store, &c).unwrap();
        let loaded = load_config(&store, 0);
        assert_eq!(
            (loaded.state.clone(), loaded.config.warn_at),
            (ConfigState::Loaded, 60.0)
        );
        assert!(loaded.writable());

        store.write(CONFIG_FILE, b"{ not json").unwrap();
        let broken = load_config(&store, 1_798_454_734_000);
        let ConfigState::Recovered(aside) = &broken.state else {
            panic!("{:?}", broken.state);
        };
        assert!(aside.ends_with("config.corrupt-20261228T104534Z.json"));
        assert_eq!(fs::read_to_string(aside).unwrap(), "{ not json");
        assert_eq!(store.read(CONFIG_FILE).unwrap(), None);
        assert_eq!(broken.config, HudConfig::default());

        let newer = r#"{"version": 2, "warnAt": 55, "pinned": false, "brandNew": true}"#;
        store.write(CONFIG_FILE, newer.as_bytes()).unwrap();
        let future = load_config(&store, 0);
        assert_eq!(future.state, ConfigState::Newer(2));
        assert!(!future.writable());
        assert_eq!((future.config.warn_at, future.config.pinned), (55.0, false));
        remove(&store);
    }

    #[test]
    fn fullscreen_auto_hide_is_off_unless_a_saved_config_turns_it_on() {
        let key = "hideInFullscreen";
        let saved = |c: &HudConfig| -> Value { serde_json::from_str(&c.to_json()).unwrap() };
        assert_eq!(saved(&HudConfig::default())[key], false);
        assert_eq!(
            saved(&HudConfig::from_value(
                &json!({"version": 1, "edgeSnap": true})
            ))[key],
            false
        );
        assert_eq!(
            saved(&HudConfig::from_value(&json!({"hideInFullscreen": "yes"})))[key],
            false
        );
        let on = HudConfig::default()
            .patched(json!({"hideInFullscreen": true}).as_object().unwrap())
            .unwrap();
        assert!(!on.extra.contains_key(key));
        assert_eq!(saved(&on)[key], true);
        assert_eq!(HudConfig::from_value(&saved(&on)), on);
        assert_eq!(
            on.patched(json!({"hideInFullscreen": 1}).as_object().unwrap())
                .unwrap_err(),
            Rejected::from([(key.to_string(), Invalid::Type)])
        );
    }

    #[test]
    fn edge_snap_is_off_unless_a_saved_config_turns_it_on() {
        assert!(!HudConfig::default().edge_snap);
        assert!(!HudConfig::from_value(&json!({"version": 1, "lockPosition": true})).edge_snap);
        assert!(!HudConfig::from_value(&json!({"edgeSnap": "yes"})).edge_snap);
        let on = HudConfig::default()
            .patched(json!({"edgeSnap": true}).as_object().unwrap())
            .unwrap();
        assert!(on.edge_snap && !on.extra.contains_key("edgeSnap"));
        let saved: Value = serde_json::from_str(&on.to_json()).unwrap();
        assert_eq!(saved["edgeSnap"], true);
        assert_eq!(HudConfig::from_value(&saved), on);
        assert_eq!(
            on.patched(json!({"edgeSnap": 1}).as_object().unwrap())
                .unwrap_err(),
            Rejected::from([("edgeSnap".to_string(), Invalid::Type)])
        );
    }

    #[test]
    fn the_shared_usage_cache_is_off_until_chosen() {
        let d = HudConfig::default();
        assert!(!d.shared_usage_cache);
        assert_eq!(
            serde_json::to_value(&d).unwrap()["sharedUsageCache"],
            json!(false)
        );
        let on = HudConfig::from_value(&json!({"sharedUsageCache": true}));
        assert!(on.shared_usage_cache && on.extra.is_empty());
        let odd = HudConfig::from_value(&json!({"sharedUsageCache": "on"}));
        assert!(!odd.shared_usage_cache && odd.extra.is_empty());
        let patch = json!({"sharedUsageCache": true});
        let next = d.patched(patch.as_object().unwrap()).unwrap();
        assert!(next.shared_usage_cache);
        let bad = json!({"sharedUsageCache": 1});
        assert!(d.patched(bad.as_object().unwrap()).is_err());
    }
}
