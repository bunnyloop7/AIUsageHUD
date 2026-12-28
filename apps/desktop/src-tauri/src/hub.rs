use aiusage_core::cache::CACHE_FILE;
use aiusage_core::config::ConfigState;
use aiusage_core::locks::LOCKS_FILE;
use aiusage_core::poll::SCAN_EVERY;
use aiusage_core::{
    Cache, HudConfig, Outcome, Poller, ProviderId, QueryOptions, SnapshotDTO, Start, Store,
    UsageWindow, activity, decorate, discover, load_config, merge_snapshot, persist_locks, query,
    save_config,
};
use std::collections::BTreeMap;
use std::collections::hash_map::RandomState;
use std::hash::{BuildHasher, Hasher};
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

const SHUTDOWN_WAIT: Duration = Duration::from_secs(5);

type Publish = Box<dyn Fn(Option<&SnapshotDTO>, &[ProviderId], &[SnapshotDTO]) + Send + Sync>;

pub struct Hub {
    inner: Mutex<Inner>,
    wake: Condvar,
    fixture: Option<Vec<SnapshotDTO>>,
    store: Option<Store>,
    cancel: Arc<AtomicBool>,
    running: AtomicUsize,
    publish: Publish,
}

struct Inner {
    config: HudConfig,
    writable: bool,
    poller: Poller,
    snapshots: BTreeMap<ProviderId, SnapshotDTO>,
    cache: Cache,
    next_scan: i64,
    dirty: bool,
    stopped: bool,
}

impl Inner {
    fn providers(&self) -> Vec<ProviderId> {
        self.config.enabled()
    }

    fn ordered(&self) -> Vec<SnapshotDTO> {
        self.providers()
            .iter()
            .filter_map(|p| self.snapshots.get(p).cloned())
            .collect()
    }
}

pub fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as i64)
}

fn jitter() -> f64 {
    let bits = RandomState::new().build_hasher().finish();
    (bits % 2001) as f64 / 10_000.0 - 0.1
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
            s.windows_mut().for_each(move_window);
            s
        })
        .collect()
}

impl Hub {
    pub fn new(
        fixture: Option<Vec<SnapshotDTO>>,
        store: Option<Store>,
        publish: impl Fn(Option<&SnapshotDTO>, &[ProviderId], &[SnapshotDTO]) + Send + Sync + 'static,
    ) -> Hub {
        let now = now_ms();
        let store = store.filter(|_| fixture.is_none());
        let mut config = HudConfig::default();
        let mut writable = false;
        let mut cache = Cache::default();
        if let Some(list) = &fixture {
            for p in &mut config.providers {
                p.enabled = list.iter().any(|s| s.provider == p.id);
                p.auto_off = false;
            }
        } else if let Some(store) = &store {
            store.clean_temp();
            let loaded = load_config(store, now);
            match &loaded.state {
                ConfigState::Recovered(aside) => {
                    eprintln!(
                        "settings were unreadable and were moved to {}",
                        aside.display()
                    );
                }
                ConfigState::Newer(v) => {
                    eprintln!(
                        "settings were written by a newer version ({v}); changes will not be saved"
                    );
                }
                ConfigState::Unreadable => {
                    eprintln!("settings could not be read; changes will not be saved")
                }
                ConfigState::Fresh | ConfigState::Loaded => {}
            }
            writable = loaded.writable();
            config = loaded.config;
            cache = Cache::load(store);
            persist_locks(store.path(LOCKS_FILE));
        }
        let th = config.thresholds();
        let snapshots = cache
            .restored(now)
            .into_iter()
            .map(|mut s| {
                decorate(&mut s, th);
                (s.provider, s)
            })
            .collect();
        Hub {
            inner: Mutex::new(Inner {
                config,
                writable,
                poller: Poller::new(),
                snapshots,
                cache,
                next_scan: now,
                dirty: false,
                stopped: false,
            }),
            wake: Condvar::new(),
            fixture,
            store,
            cancel: Arc::new(AtomicBool::new(false)),
            running: AtomicUsize::new(0),
            publish: Box::new(publish),
        }
    }

    fn lock(&self) -> MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn poke(&self, mut inner: MutexGuard<'_, Inner>) {
        inner.dirty = true;
        drop(inner);
        self.wake.notify_all();
    }

    pub fn providers(&self) -> Vec<ProviderId> {
        self.lock().providers()
    }

    pub fn snapshots(&self) -> Vec<SnapshotDTO> {
        self.lock().ordered()
    }

    pub fn config(&self) -> HudConfig {
        self.lock().config.clone()
    }

    pub fn saves_config(&self) -> bool {
        self.lock().writable
    }

    pub fn start(self: &Arc<Self>) {
        let hub = Arc::clone(self);
        let _ = thread::Builder::new()
            .name("poll-timer".into())
            .spawn(move || {
                if hub.fixture.is_some() {
                    hub.refresh();
                    return;
                }
                hub.detect();
                hub.run();
            });
    }

    fn detect(&self) {
        let (waiting, paths) = {
            let inner = self.lock();
            (
                inner.config.awaiting_install(),
                inner.config.cli_paths.clone(),
            )
        };
        let installed: Vec<ProviderId> = waiting
            .into_iter()
            .filter(|&p| discover::find(p, paths.get(&p).map(|x| x.as_path())).is_some())
            .collect();
        let mut inner = self.lock();
        let now = now_ms();
        if inner.config.reconcile(&installed)
            && let Err(e) = self.save(&inner)
        {
            eprintln!("detected tools were not saved: {e}");
        }
        for p in inner.providers() {
            inner.poller.set_enabled(p, true, now);
        }
        let (providers, all) = (inner.providers(), inner.ordered());
        drop(inner);
        (self.publish)(None, &providers, &all);
    }

    fn save(&self, inner: &Inner) -> Result<(), String> {
        let Some(store) = self.store.as_ref().filter(|_| inner.writable) else {
            return Err("settings are not saved in this session".into());
        };
        save_config(store, &inner.config).map_err(|e| e.to_string())
    }

    fn run(self: &Arc<Self>) {
        loop {
            let scan = {
                let inner = self.lock();
                if inner.stopped {
                    return;
                }
                (now_ms() >= inner.next_scan)
                    .then(|| (inner.providers(), inner.config.cli_paths.clone()))
            };
            if let Some((providers, paths)) = scan {
                self.scan(&providers, &paths);
            }
            let (plan, paths, until) = {
                let mut inner = self.lock();
                inner.dirty = false;
                let plan = inner.poller.poll(now_ms());
                self.running.fetch_add(plan.start.len(), Ordering::SeqCst);
                let until = plan
                    .wake_at
                    .map_or(inner.next_scan, |w| w.min(inner.next_scan));
                (plan.start, inner.config.cli_paths.clone(), until)
            };
            for start in plan {
                self.spawn(start, paths.clone());
            }
            let inner = self.lock();
            let wait = Duration::from_millis(until.saturating_sub(now_ms()).max(0) as u64);
            if !inner.dirty && !inner.stopped {
                drop(
                    self.wake
                        .wait_timeout_while(inner, wait, |i| !i.dirty && !i.stopped),
                );
            }
        }
    }

    fn scan(&self, providers: &[ProviderId], paths: &BTreeMap<ProviderId, std::path::PathBuf>) {
        let found: Vec<(ProviderId, i64)> = providers
            .iter()
            .filter_map(|&p| activity::latest(p).map(|at| (p, at)))
            .collect();
        let locked: Vec<ProviderId> = {
            let inner = self.lock();
            providers
                .iter()
                .copied()
                .filter(|p| inner.snapshots.get(p).is_some_and(|s| s.locked))
                .collect()
        };
        let lifted: Vec<ProviderId> = locked
            .into_iter()
            .filter(|&p| {
                discover::find(p, paths.get(&p).map(|x| x.as_path()))
                    .is_some_and(|program| aiusage_core::lock_outdated(p, &program))
            })
            .collect();
        let mut inner = self.lock();
        let now = now_ms();
        for (p, at) in found {
            inner.poller.activity(p, at);
        }
        for p in lifted {
            inner.poller.lock_lifted(p, now);
        }
        inner.next_scan = now + SCAN_EVERY;
    }

    fn spawn(self: &Arc<Self>, start: Start, paths: BTreeMap<ProviderId, std::path::PathBuf>) {
        let hub = Arc::clone(self);
        let spawned = thread::Builder::new()
            .name(format!("query-{}", start.provider.as_str()))
            .spawn(move || {
                let opts = QueryOptions {
                    manual: start.manual,
                    unlock: start.unlock,
                    custom_paths: paths,
                    cancel: Some(Arc::clone(&hub.cancel)),
                    timeout: None,
                };
                let fresh = query(start.provider, &opts);
                hub.finish(start.provider, fresh);
            });
        if spawned.is_err() {
            self.finish(
                start.provider,
                SnapshotDTO::failed(
                    start.provider,
                    true,
                    aiusage_core::Trouble::transient("could not start the query"),
                ),
            );
        }
    }

    fn finish(&self, provider: ProviderId, fresh: SnapshotDTO) {
        let now = now_ms();
        let outcome = Outcome::of(&fresh);
        let reset = fresh.next_reset(now);
        self.store(fresh, true);
        let mut inner = self.lock();
        inner
            .poller
            .finished(provider, outcome, reset, jitter(), now_ms());
        self.running.fetch_sub(1, Ordering::SeqCst);
        self.poke(inner);
    }

    pub fn refresh(&self) {
        if let Some(list) = &self.fixture {
            for snap in rebase_fixture(list, now_ms()) {
                self.store(snap, false);
            }
            return;
        }
        let mut inner = self.lock();
        let now = now_ms();
        for p in inner.providers() {
            inner.poller.request(p, false, now);
        }
        self.poke(inner);
    }

    pub fn retry(&self, provider: ProviderId) {
        let mut inner = self.lock();
        inner.poller.request(provider, true, now_ms());
        self.poke(inner);
    }

    pub fn set_suspended(&self, suspended: bool) {
        let mut inner = self.lock();
        inner.poller.set_suspended(suspended, now_ms());
        self.poke(inner);
    }

    pub fn update_config(&self, config: HudConfig) -> Result<(), String> {
        let mut inner = self.lock();
        let now = now_ms();
        let mut next = config.validated();
        next.adopt_edit(&inner.config);
        for p in ProviderId::ALL {
            let on = next.is_enabled(p);
            if on != inner.config.is_enabled(p) {
                inner
                    .poller
                    .set_enabled(p, on && self.fixture.is_none(), now);
            }
        }
        let th = next.thresholds();
        inner.config = next;
        for snap in inner.snapshots.values_mut() {
            decorate(snap, th);
        }
        let saved = self.save(&inner);
        let (providers, all) = (inner.providers(), inner.ordered());
        self.poke(inner);
        (self.publish)(None, &providers, &all);
        saved
    }

    pub fn shutdown(&self) {
        let mut inner = self.lock();
        inner.stopped = true;
        self.cancel.store(true, Ordering::SeqCst);
        self.poke(inner);
        let until = Instant::now() + SHUTDOWN_WAIT;
        while self.running.load(Ordering::SeqCst) > 0 && Instant::now() < until {
            thread::sleep(Duration::from_millis(20));
        }
    }

    fn store(&self, fresh: SnapshotDTO, merge: bool) {
        let (merged, providers, all) = {
            let mut inner = self.lock();
            let mut merged = if merge {
                merge_snapshot(inner.snapshots.get(&fresh.provider), fresh, now_ms())
            } else {
                fresh
            };
            decorate(&mut merged, inner.config.thresholds());
            if let Some(store) = &self.store
                && inner.cache.record(&merged)
                && let Err(e) = inner.cache.save(store)
            {
                eprintln!("the {CACHE_FILE} file could not be written: {e}");
            }
            inner.snapshots.insert(merged.provider, merged.clone());
            (merged, inner.providers(), inner.ordered())
        };
        (self.publish)(Some(&merged), &providers, &all);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use aiusage_core::config::CONFIG_FILE;
    use aiusage_core::{Headline, Slot, Status, Thresholds};

    fn fixture() -> Vec<SnapshotDTO> {
        let path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../../tests/fixtures/hud_snapshots.json");
        load_fixture(&path)
    }

    fn scratch(name: &str) -> Store {
        Store::new(std::env::temp_dir().join(format!(
            "aiusage-hub-{}-{name}-{}",
            std::process::id(),
            now_ms()
        )))
    }

    fn quiet(_: Option<&SnapshotDTO>, _: &[ProviderId], _: &[SnapshotDTO]) {}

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
    fn fixture_display_fields_match_the_core() {
        for snap in fixture() {
            let mut fresh = snap.clone();
            decorate(&mut fresh, Thresholds::default());
            assert_eq!(fresh, snap, "{:?}", snap.provider);
        }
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
        let hub = Hub::new(None, None, move |s, _, _| {
            if let Some(s) = s {
                sink.lock().unwrap().push(s.clone());
            }
        });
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
        assert_eq!(last.headline.map(|h| h.label), Some("Mo".to_string()));
        assert!(hub.snapshots().is_empty());
        assert_eq!(hub.lock().snapshots.len(), 1);
    }

    #[test]
    fn cache_shows_at_start_and_settings_persist() {
        let store = scratch("persist");
        let mut cache = Cache::default();
        let mut good = SnapshotDTO::ok(ProviderId::Codex, 1_000);
        good.five_hour = Some(UsageWindow::new(80.0, Some(now_ms() + 3_600_000)));
        assert!(cache.record(&good));
        cache.save(&store).unwrap();

        let mut config = HudConfig::default();
        config.reconcile(&[ProviderId::Codex]);
        save_config(&store, &config).unwrap();

        let hub = Hub::new(None, Some(store.clone()), quiet);
        let shown = hub.snapshots();
        assert_eq!(shown.len(), 1);
        assert!(shown[0].stale);
        let head: &Headline = shown[0].headline.as_ref().unwrap();
        assert_eq!(
            (head.percent, head.level),
            (80.0, aiusage_core::Level::Warn)
        );

        let mut edit = hub.config();
        edit.warn_at = 85.0;
        edit.providers
            .iter_mut()
            .find(|p| p.id == ProviderId::Kiro)
            .unwrap()
            .enabled = true;
        hub.update_config(edit).unwrap();
        assert_eq!(hub.providers(), [ProviderId::Codex, ProviderId::Kiro]);
        assert_eq!(
            hub.snapshots()[0].headline.as_ref().unwrap().level,
            aiusage_core::Level::Normal
        );
        hub.retry(ProviderId::Kiro);
        hub.set_suspended(true);
        hub.set_suspended(false);
        hub.refresh();

        let again = Hub::new(None, Some(store.clone()), quiet);
        assert_eq!(again.config().warn_at, 85.0);
        assert!(again.saves_config());
        let _ = std::fs::remove_dir_all(store.dir());
    }

    #[test]
    fn newer_settings_are_never_overwritten() {
        let store = scratch("newer");
        let text = r#"{"version": 9, "warnAt": 60}"#;
        store.write(CONFIG_FILE, text.as_bytes()).unwrap();
        let hub = Hub::new(None, Some(store.clone()), quiet);
        assert!(!hub.saves_config());
        assert_eq!(hub.config().warn_at, 60.0);
        assert!(hub.update_config(HudConfig::default()).is_err());
        assert_eq!(store.read(CONFIG_FILE).unwrap().as_deref(), Some(text));
        let _ = std::fs::remove_dir_all(store.dir());
    }

    #[test]
    fn fixture_mode_writes_nothing() {
        let store = scratch("fixture");
        let hub = Hub::new(Some(fixture()), Some(store.clone()), quiet);
        hub.refresh();
        assert_eq!(hub.snapshots().len(), 5);
        let mut edit = hub.config();
        edit.warn_at = 50.0;
        assert!(hub.update_config(edit).is_err());
        hub.shutdown();
        assert!(!store.dir().exists());
    }
}
