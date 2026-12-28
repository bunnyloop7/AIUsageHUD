use aiusage_core::{ProviderId, QueryOptions, SnapshotDTO, UsageWindow, merge_snapshot, query};
use std::collections::BTreeMap;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

pub const PERIOD: Duration = Duration::from_secs(300);

type Publish = Box<dyn Fn(&SnapshotDTO, Vec<SnapshotDTO>) + Send + Sync>;

pub struct Hub {
    snapshots: Mutex<BTreeMap<ProviderId, SnapshotDTO>>,
    busy: [AtomicBool; 5],
    fixture: Option<Vec<SnapshotDTO>>,
    publish: Publish,
}

struct Busy<'a>(&'a AtomicBool);

impl Drop for Busy<'_> {
    fn drop(&mut self) {
        self.0.store(false, Ordering::SeqCst);
    }
}

pub fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as i64)
}

pub fn load_fixture(path: &Path) -> Vec<SnapshotDTO> {
    match std::fs::read_to_string(path)
        .map_err(|e| e.to_string())
        .and_then(|text| serde_json::from_str(&text).map_err(|e| e.to_string()))
    {
        Ok(list) => list,
        Err(e) => {
            eprintln!("AIUSAGEHUD_FIXTURE could not be read: {e}");
            Vec::new()
        }
    }
}

pub fn rebase_fixture(list: &[SnapshotDTO], now: i64) -> Vec<SnapshotDTO> {
    let Some(latest) = list.iter().filter_map(|s| s.observed_at).max() else {
        return list.to_vec();
    };
    let shift = now - latest;
    let move_window = |w: &mut Option<UsageWindow>| {
        if let Some(r) = w.as_mut().and_then(|w| w.resets_at.as_mut()) {
            *r += shift;
        }
    };
    list.iter()
        .cloned()
        .map(|mut s| {
            s.observed_at = s.observed_at.map(|t| t + shift);
            for w in [
                &mut s.five_hour,
                &mut s.seven_day,
                &mut s.model_weekly,
                &mut s.extra_usage,
                &mut s.monthly,
            ] {
                move_window(w);
            }
            for slot in &mut s.slots {
                move_window(&mut slot.five_hour);
                move_window(&mut slot.seven_day);
            }
            s
        })
        .collect()
}

impl Hub {
    pub fn new(
        fixture: Option<Vec<SnapshotDTO>>,
        publish: impl Fn(&SnapshotDTO, Vec<SnapshotDTO>) + Send + Sync + 'static,
    ) -> Hub {
        Hub {
            snapshots: Mutex::new(BTreeMap::new()),
            busy: [const { AtomicBool::new(false) }; 5],
            fixture,
            publish: Box::new(publish),
        }
    }

    pub fn providers(&self) -> Vec<ProviderId> {
        match &self.fixture {
            Some(list) => list.iter().map(|s| s.provider).collect(),
            None => ProviderId::ALL.to_vec(),
        }
    }

    pub fn snapshots(&self) -> Vec<SnapshotDTO> {
        self.snapshots
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .values()
            .cloned()
            .collect()
    }

    pub fn start(self: &Arc<Self>) {
        let hub = Arc::clone(self);
        let _ = thread::Builder::new()
            .name("poll-timer".into())
            .spawn(move || {
                loop {
                    hub.refresh(false);
                    thread::sleep(PERIOD);
                }
            });
    }

    pub fn refresh(self: &Arc<Self>, manual: bool) {
        if let Some(list) = &self.fixture {
            for snap in rebase_fixture(list, now_ms()) {
                self.store(snap, false);
            }
            return;
        }
        for (slot, provider) in ProviderId::ALL.into_iter().enumerate() {
            if self.busy[slot].swap(true, Ordering::SeqCst) {
                continue;
            }
            let hub = Arc::clone(self);
            let spawned = thread::Builder::new()
                .name(format!("query-{}", provider.as_str()))
                .spawn(move || {
                    let _busy = Busy(&hub.busy[slot]);
                    let opts = QueryOptions {
                        manual,
                        ..QueryOptions::default()
                    };
                    let fresh = query(provider, &opts);
                    hub.store(fresh, true);
                });
            if spawned.is_err() {
                self.busy[slot].store(false, Ordering::SeqCst);
            }
        }
    }

    fn store(&self, fresh: SnapshotDTO, merge: bool) {
        let (merged, all) = {
            let mut map = self
                .snapshots
                .lock()
                .unwrap_or_else(PoisonError::into_inner);
            let merged = if merge {
                merge_snapshot(map.get(&fresh.provider), fresh, now_ms())
            } else {
                fresh
            };
            map.insert(merged.provider, merged.clone());
            (merged, map.values().cloned().collect::<Vec<_>>())
        };
        (self.publish)(&merged, all);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use aiusage_core::{Slot, Status};

    fn fixture() -> Vec<SnapshotDTO> {
        let path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../../tests/fixtures/hud_snapshots.json");
        load_fixture(&path)
    }

    #[test]
    fn hud_fixture_covers_every_state() {
        let list = fixture();
        assert_eq!(list.len(), 5);
        let mut providers: Vec<_> = list.iter().map(|s| s.provider).collect();
        providers.dedup();
        assert_eq!(providers, ProviderId::ALL);
        let tight = |s: &SnapshotDTO| s.tightest().map(|(_, w)| w.used_percent);
        assert!(
            list.iter()
                .any(|s| s.status == Status::Ok && !s.stale && tight(s) < Some(75.0))
        );
        assert!(
            list.iter()
                .any(|s| tight(s).is_some_and(|p| (75.0..90.0).contains(&p)))
        );
        assert!(
            list.iter()
                .any(|s| tight(s).is_some_and(|p| (90.0..100.0).contains(&p)))
        );
        assert!(list.iter().any(|s| s.stale && s.has_usage()));
        assert!(
            list.iter()
                .any(|s| s.status == Status::Error && !s.has_usage())
        );
        assert!(list.iter().any(|s| s.status == Status::Setup));
    }

    #[test]
    fn fixture_is_rebased_to_now() {
        let list = fixture();
        let now = 1_900_000_000_000;
        let moved = rebase_fixture(&list, now);
        assert_eq!(moved.iter().filter_map(|s| s.observed_at).max(), Some(now));
        let gap = |l: &[SnapshotDTO]| {
            l.iter()
                .find(|s| s.provider == ProviderId::Claude)
                .and_then(|s| Some(s.five_hour.as_ref()?.resets_at? - s.observed_at?))
        };
        assert_eq!(gap(&list), gap(&moved));
        let mut grouped = SnapshotDTO::ok(ProviderId::Antigravity, 10);
        grouped.slots = vec![Slot {
            group: "g".into(),
            five_hour: Some(UsageWindow::new(1.0, Some(20))),
            seven_day: None,
        }];
        let out = rebase_fixture(&[grouped], 110);
        assert_eq!(
            out[0].slots[0].five_hour.as_ref().unwrap().resets_at,
            Some(120)
        );
    }

    #[test]
    fn failures_keep_the_last_good_values() {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let sink = Arc::clone(&seen);
        let hub = Hub::new(None, move |s, _| sink.lock().unwrap().push(s.clone()));
        let mut good = SnapshotDTO::ok(ProviderId::Kiro, now_ms());
        good.monthly = Some(UsageWindow::new(30.0, Some(now_ms() + 3_600_000)));
        hub.store(good, true);
        hub.store(
            SnapshotDTO::failed(
                ProviderId::Kiro,
                true,
                aiusage_core::Trouble::transient("Kiro is not reachable"),
            ),
            true,
        );
        let last = seen.lock().unwrap().last().cloned().unwrap();
        assert!(last.stale);
        assert_eq!(last.monthly.unwrap().used_percent, 30.0);
        assert_eq!(hub.snapshots().len(), 1);
    }
}
