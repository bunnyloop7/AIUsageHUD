use crate::model::{ProviderId, SnapshotDTO, Status};
use crate::store::Store;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::io;

pub const CACHE_FILE: &str = "cache.json";
const CACHE_VERSION: u32 = 1;

#[derive(Serialize, Deserialize)]
struct CacheFile {
    version: u32,
    snapshots: Vec<SnapshotDTO>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Cache {
    entries: BTreeMap<ProviderId, SnapshotDTO>,
}

fn keepable(snap: &SnapshotDTO) -> Option<SnapshotDTO> {
    (snap.status == Status::Ok && !snap.stale && snap.has_usage()).then(|| SnapshotDTO {
        trouble: None,
        trouble_severity: None,
        locked: false,
        name: String::new(),
        short: String::new(),
        headline: None,
        rows: Vec::new(),
        compact: None,
        recommended_next: false,
        blocked_by: None,
        active_group: None,
        details: Vec::new(),
        alert: None,
        ..snap.clone()
    })
}

fn same_values(a: &SnapshotDTO, b: &SnapshotDTO) -> bool {
    SnapshotDTO {
        observed_at: None,
        ..a.clone()
    } == SnapshotDTO {
        observed_at: None,
        ..b.clone()
    }
}

impl Cache {
    pub fn load(store: &Store) -> Cache {
        let file = store
            .read(CACHE_FILE)
            .ok()
            .flatten()
            .and_then(|text| serde_json::from_str::<CacheFile>(&text).ok())
            .filter(|f| f.version == CACHE_VERSION);
        let mut cache = Cache::default();
        for snap in file.into_iter().flat_map(|f| f.snapshots) {
            if let Some(kept) = keepable(&snap) {
                cache.entries.insert(kept.provider, kept);
            }
        }
        cache
    }

    pub fn restored(&self, now: i64) -> Vec<SnapshotDTO> {
        self.entries
            .values()
            .filter(|s| !s.is_ahead_of(now))
            .map(|s| SnapshotDTO {
                stale: true,
                ..s.clone().normalized(now)
            })
            .collect()
    }

    pub fn get(&self, provider: ProviderId) -> Option<&SnapshotDTO> {
        self.entries.get(&provider)
    }

    pub fn record(&mut self, snap: &SnapshotDTO) -> bool {
        let Some(kept) = keepable(snap) else {
            return false;
        };
        if self.entries.get(&kept.provider).is_some_and(|old| {
            same_values(old, &kept) && !kept.observed_at.is_some_and(|at| old.is_ahead_of(at))
        }) {
            return false;
        }
        self.entries.insert(kept.provider, kept);
        true
    }

    pub fn to_json(&self) -> String {
        serde_json::to_string(&CacheFile {
            version: CACHE_VERSION,
            snapshots: self.entries.values().cloned().collect(),
        })
        .unwrap_or_default()
    }

    pub fn save(&self, store: &Store) -> io::Result<()> {
        store.write(CACHE_FILE, self.to_json().as_bytes())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Trouble, UsageWindow};
    use crate::store::tests::{remove, scratch};

    fn good(observed: i64, pct: f64) -> SnapshotDTO {
        let mut s = SnapshotDTO::ok(ProviderId::Codex, observed);
        s.five_hour = Some(UsageWindow::new(pct, Some(5_000)));
        s.seven_day = Some(UsageWindow::new(10.0, Some(50_000)));
        s.trouble = Some("note".into());
        s
    }

    #[test]
    fn keeps_only_good_values_and_writes_on_real_changes() {
        let mut cache = Cache::default();
        assert!(cache.record(&good(1_000, 40.0)));
        assert!(!cache.record(&good(2_000, 40.0)));
        assert!(cache.record(&good(3_000, 41.0)));
        let failed = SnapshotDTO::failed(ProviderId::Kiro, true, Trouble::transient("x"));
        assert!(!cache.record(&failed));
        let mut stale = good(4_000, 99.0);
        stale.stale = true;
        assert!(!cache.record(&stale));
        assert!(!cache.record(&SnapshotDTO::ok(ProviderId::Claude, 1)));
        assert!(!cache.to_json().contains("note"));

        let store = scratch("cache");
        cache.save(&store).unwrap();
        let back = Cache::load(&store);
        assert_eq!(back, cache);
        let restored = back.restored(10_000);
        assert_eq!(restored.len(), 1);
        let r = &restored[0];
        assert!(r.stale && r.trouble.is_none());
        assert_eq!(r.observed_at, Some(3_000));
        assert_eq!(r.five_hour, Some(UsageWindow::new(0.0, None)));
        assert_eq!(r.seven_day, Some(UsageWindow::new(10.0, Some(50_000))));

        let mut shown = good(5_000, 50.0);
        crate::headline::decorate(
            &mut shown,
            crate::headline::Look::default(),
            &crate::pace::Pace::default(),
            5_000,
        );
        assert!(shown.compact.is_some() && shown.headline.is_some());
        shown.alert = Some(crate::alerts::AlertKind::Limit);
        assert!(cache.record(&shown));
        let text = cache.to_json();
        assert!(!text.contains("\"alert\""));
        assert!(
            !text.contains("compact") && !text.contains("headline") && !text.contains("outlook")
        );

        store.write(CACHE_FILE, b"[1, 2").unwrap();
        assert_eq!(Cache::load(&store), Cache::default());
        remove(&store);
    }

    #[test]
    fn a_codex_time_from_the_future_is_hidden_and_corrected() {
        let mut claude = good(9_000, 30.0);
        claude.provider = ProviderId::Claude;
        let mut cache = Cache::default();
        assert!(cache.record(&good(9_000, 40.0)));
        assert!(cache.record(&claude));
        let shown = |c: &Cache, now| {
            c.restored(now)
                .into_iter()
                .map(|s| s.provider)
                .collect::<Vec<_>>()
        };
        assert_eq!(shown(&cache, 8_999), [ProviderId::Claude]);
        assert_eq!(
            shown(&cache, 9_000),
            [ProviderId::Claude, ProviderId::Codex]
        );

        claude.observed_at = Some(2_000);
        assert!(!cache.record(&claude));
        assert!(cache.record(&good(2_000, 40.0)));
        assert_eq!(
            cache.get(ProviderId::Codex).unwrap().observed_at,
            Some(2_000)
        );
        assert!(!cache.record(&good(3_000, 40.0)));
        assert_eq!(
            cache.get(ProviderId::Codex).unwrap().observed_at,
            Some(2_000)
        );
    }

    #[test]
    fn a_cache_from_the_previous_version_still_loads() {
        let store = scratch("cache-previous");
        let old = r#"{"version":1,"snapshots":[{"provider":"claude","status":"ok","installed":true,"fiveHour":{"usedPercent":42.0,"resetsAt":9000},"stale":false,"observedAt":1000,"headline":{"name":"Claude","short":"Cl","kind":"fiveHour","label":"5h","percent":42.0,"level":"normal"},"rows":[]}]}"#;
        store.write(CACHE_FILE, old.as_bytes()).unwrap();
        let restored = Cache::load(&store).restored(2_000);
        assert_eq!(restored.len(), 1);
        let r = &restored[0];
        assert_eq!(r.five_hour, Some(UsageWindow::new(42.0, Some(9000))));
        assert!(r.headline.is_none() && r.compact.is_none());
        let head: crate::headline::Headline = serde_json::from_str(
            r#"{"name":"Claude","short":"Cl","kind":"fiveHour","label":"5h","percent":42.0,"level":"normal"}"#,
        )
        .unwrap();
        assert_eq!(
            (head.outlook, head.runs_out_at, head.instead),
            (crate::pace::Outlook::Unknown, None, None)
        );
        remove(&store);
    }
}
