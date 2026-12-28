use crate::headline::Thresholds;
use crate::model::{ProviderId, is_false};
use crate::store::Store;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Deserializer, Serialize};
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
const KNOWN: [&str; 18] = [
    "version",
    "providers",
    "layout",
    "display",
    "resetFormat",
    "appearance",
    "highContrast",
    "contentProtection",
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
];

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Layout {
    #[default]
    Compact1Line,
    Dual2Line,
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
    pub display: Display,
    pub reset_format: ResetFormat,
    pub appearance: Appearance,
    pub high_contrast: bool,
    pub content_protection: bool,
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
            display: Display::default(),
            reset_format: ResetFormat::default(),
            appearance: Appearance::default(),
            high_contrast: false,
            content_protection: false,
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
        HudConfig {
            providers,
            layout: field(obj, "layout", any).unwrap_or(d.layout),
            display: field(obj, "display", any).unwrap_or(d.display),
            reset_format: field(obj, "resetFormat", any).unwrap_or(d.reset_format),
            appearance: field(obj, "appearance", any).unwrap_or(d.appearance),
            high_contrast: field(obj, "highContrast", any).unwrap_or(d.high_contrast),
            content_protection: field(obj, "contentProtection", any)
                .unwrap_or(d.content_protection),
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
            extra: obj
                .iter()
                .filter(|(k, _)| !KNOWN.contains(&k.as_str()))
                .map(|(k, v)| (k.clone(), v.clone()))
                .collect(),
        }
    }

    pub fn validated(&self) -> HudConfig {
        HudConfig::from_value(&serde_json::to_value(self).unwrap_or(Value::Null))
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

    pub fn adopt_edit(&mut self, previous: &HudConfig) {
        for p in &mut self.providers {
            if previous
                .providers
                .iter()
                .any(|old| old.id == p.id && old.enabled != p.enabled)
            {
                p.auto_off = false;
            }
        }
        for (k, v) in &previous.extra {
            self.extra.entry(k.clone()).or_insert_with(|| v.clone());
        }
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
    fn defaults_and_round_trip() {
        let d = HudConfig::default();
        assert_eq!((d.warn_at, d.crit_at), (75.0, 90.0));
        assert!(d.pinned && !d.pill && !d.content_protection);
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
        assert_eq!(v["resetFormat"], "countdown");
        assert_eq!(
            v["providers"][0],
            json!({"id": "claude", "enabled": false, "autoOff": true})
        );
        assert_eq!(HudConfig::from_value(&v), d);
        let dual: HudConfig = serde_json::from_value(
            json!({"layout": "dual2Line", "display": "remaining", "language": "ko"}),
        )
        .unwrap();
        assert_eq!(
            (dual.layout, dual.display, dual.language),
            (Layout::Dual2Line, Display::Remaining, Language::Ko)
        );
    }

    #[test]
    fn invalid_fields_fall_back_alone_and_unknown_fields_survive() {
        let v = json!({
            "version": 1,
            "providers": [{"id": "kiro", "enabled": true}, {"id": "nope", "enabled": true}, {"id": "kiro", "enabled": false}, 7],
            "layout": "triple",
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

        let before = c.clone();
        let mut edit = c.clone();
        edit.providers
            .iter_mut()
            .find(|p| p.id == ProviderId::Kiro)
            .unwrap()
            .enabled = false;
        edit.providers
            .iter_mut()
            .find(|p| p.id == ProviderId::Claude)
            .unwrap()
            .enabled = false;
        edit.extra.clear();
        let mut kept = before.clone();
        kept.extra.insert("x".into(), json!(1));
        edit.adopt_edit(&kept);
        assert_eq!(edit.extra.get("x"), Some(&json!(1)));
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
}
