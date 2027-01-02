use crate::i18n::Lang;
use crate::notice::Notification;
use aiusage_core::alerts::{ALERTS_FILE, delivery, local_minute};
use aiusage_core::cache::CACHE_FILE;
use aiusage_core::config::{ConfigState, Rejected};
use aiusage_core::locks::LOCKS_FILE;
use aiusage_core::pace::PACE_FILE;
use aiusage_core::poll::SCAN_EVERY;
use aiusage_core::providers::claude::STATUS_LINE_FILE;
use aiusage_core::{
    Alerts, Cache, HudConfig, Outcome, Pace, PingOutcome, PingTarget, Poller, ProviderId,
    QueryOptions, RESET_PING_FILE, ResetPinger, SnapshotDTO, Start, Store, UsageWindow, activity,
    apply_recommendations, decorate, discover, format_summary, load_config, mark_resets,
    merge_snapshot, persist_locks, query, save_config, send_ping, shared_cache,
};
use serde::Serialize;
use serde_json::{Map, Value};
use std::collections::BTreeMap;
use std::collections::hash_map::RandomState;
use std::hash::{BuildHasher, Hasher};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

const SHUTDOWN_WAIT: Duration = Duration::from_secs(5);
const STATUS_LINE_ENV: &str = "AIUSAGEHUD_CLAUDE_STATUSLINE";

type Publish = Box<dyn Fn(Option<&SnapshotDTO>, &[ProviderId], &[SnapshotDTO]) + Send + Sync>;
type Notify = Box<dyn Fn(&Notification) + Send + Sync>;
type Report = Box<dyn Fn(&[ProviderId]) + Send + Sync>;

pub struct Hub {
    inner: Mutex<Inner>,
    wake: Condvar,
    fixture: Option<Vec<SnapshotDTO>>,
    store: Option<Store>,
    cancel: Arc<AtomicBool>,
    running: AtomicUsize,
    timer: Mutex<Option<JoinHandle<()>>>,
    closed: AtomicBool,
    publishing: AtomicUsize,
    publish: Publish,
    notify: Option<Notify>,
    report: Option<Report>,
    reported: Mutex<bool>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum SaveIssue {
    Newer { version: u64 },
    Unreadable,
    Session,
    Failed { message: String },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cause {
    Sleep,
    Lock,
    Display,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Causes(u8);

impl Causes {
    pub fn set(&mut self, cause: Cause, on: bool) -> Option<bool> {
        let was = self.0 != 0;
        let bit = 1 << cause as u8;
        if on {
            self.0 |= bit;
        } else {
            self.0 &= !bit;
        }
        let now = self.0 != 0;
        (was != now).then_some(now)
    }
}

#[derive(Debug)]
pub struct Change {
    pub before: HudConfig,
    pub after: HudConfig,
}

struct Inner {
    config: HudConfig,
    issue: Option<SaveIssue>,
    causes: Causes,
    poller: Poller,
    snapshots: BTreeMap<ProviderId, SnapshotDTO>,
    cache: Cache,
    pace: Pace,
    alerts: Alerts,
    reset_pinger: ResetPinger,
    next_scan: i64,
    rescan: bool,
    dirty: bool,
    stopped: bool,
}

impl Inner {
    fn providers(&self) -> Vec<ProviderId> {
        self.config.enabled()
    }

    fn suspended(&self) -> bool {
        self.causes != Causes::default()
    }

    fn ordered(&self) -> Vec<SnapshotDTO> {
        let mut list: Vec<SnapshotDTO> = self
            .providers()
            .iter()
            .filter_map(|p| self.snapshots.get(p).cloned())
            .collect();
        for snap in &mut list {
            snap.alert = self.alerts.kind_of(snap.provider);
        }
        apply_recommendations(&mut list, self.config.warn_at, now_ms());
        list
    }
}

pub fn status_line_file(config: &HudConfig, store: Option<&Store>) -> Option<PathBuf> {
    if !config.claude_status_line {
        return None;
    }
    std::env::var_os(STATUS_LINE_ENV)
        .filter(|p| !p.is_empty())
        .map(PathBuf::from)
        .or_else(|| store.map(|s| s.path(STATUS_LINE_FILE)))
}

fn shared_cache_dir(config: &HudConfig) -> Option<PathBuf> {
    config
        .shared_usage_cache
        .then(shared_cache::default_dir)
        .flatten()
}

struct Busy<'a>(&'a AtomicUsize);

impl Drop for Busy<'_> {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::SeqCst);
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

fn latest_activity(provider: ProviderId, status: Option<&Path>) -> Option<i64> {
    let seen = activity::latest(provider);
    match status.filter(|_| provider == ProviderId::Claude) {
        Some(file) => seen.max(activity::file_time(file)),
        None => seen,
    }
}

fn scan_due(next: i64, now: i64) -> bool {
    now >= next || next - now > SCAN_EVERY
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
        if let Some(w) = w.as_mut() {
            for t in [&mut w.resets_at, &mut w.reset_seen_at]
                .into_iter()
                .flatten()
            {
                *t += shift;
            }
        }
    };
    list.iter()
        .cloned()
        .map(|mut s| {
            s.observed_at = s.observed_at.map(|t| t + shift);
            s.windows_mut().for_each(move_window);
            if let Some(at) = s.blocked_by.as_mut().and_then(|b| b.resets_at.as_mut()) {
                *at += shift;
            }
            for h in s
                .headline
                .iter_mut()
                .chain(&mut s.rows)
                .chain(&mut s.compact)
                .chain(&mut s.details)
            {
                for t in [
                    &mut h.resets_at,
                    &mut h.runs_out_at,
                    &mut h.urgent_at,
                    &mut h.reset_seen_at,
                ]
                .into_iter()
                .flatten()
                {
                    *t += shift;
                }
            }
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
        let mut issue = Some(SaveIssue::Session);
        let mut cache = Cache::default();
        let mut pace = Pace::default();
        let mut alerts = Alerts::default();
        let mut reset_pinger = ResetPinger::default();
        if let Some(list) = &fixture {
            for p in &mut config.providers {
                p.enabled = list.iter().any(|s| s.provider == p.id);
                p.auto_off = false;
            }
        } else if let Some(store) = &store {
            store.clean_temp();
            let loaded = load_config(store, now);
            issue = match &loaded.state {
                ConfigState::Recovered(aside) => {
                    eprintln!(
                        "settings were unreadable and were moved to {}",
                        aside.display()
                    );
                    None
                }
                ConfigState::Newer(v) => {
                    eprintln!(
                        "settings were written by a newer version ({v}); changes will not be saved"
                    );
                    Some(SaveIssue::Newer { version: *v })
                }
                ConfigState::Unreadable => {
                    eprintln!("settings could not be read; changes will not be saved");
                    Some(SaveIssue::Unreadable)
                }
                ConfigState::Fresh | ConfigState::Loaded => None,
            };
            config = loaded.config;
            cache = Cache::load(store);
            pace = Pace::load(store, now);
            alerts = Alerts::load(store);
            reset_pinger = ResetPinger::load(store);
            persist_locks(store.path(LOCKS_FILE));
        }
        let snapshots = cache
            .restored(now)
            .into_iter()
            .map(|mut s| {
                let look = config.look(s.provider);
                decorate(&mut s, look, &pace, now);
                s.alert = alerts.kind_of(s.provider);
                (s.provider, s)
            })
            .collect();
        Hub {
            inner: Mutex::new(Inner {
                config,
                issue,
                causes: Causes::default(),
                poller: Poller::new(),
                snapshots,
                cache,
                pace,
                alerts,
                reset_pinger,
                next_scan: now,
                rescan: false,
                dirty: false,
                stopped: false,
            }),
            wake: Condvar::new(),
            fixture,
            store,
            cancel: Arc::new(AtomicBool::new(false)),
            running: AtomicUsize::new(0),
            timer: Mutex::new(None),
            closed: AtomicBool::new(false),
            publishing: AtomicUsize::new(0),
            publish: Box::new(publish),
            notify: None,
            report: None,
            reported: Mutex::new(false),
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

    pub fn notifying(mut self, notify: impl Fn(&Notification) + Send + Sync + 'static) -> Hub {
        self.notify = Some(Box::new(notify));
        self
    }

    pub fn reporting_refresh(
        mut self,
        report: impl Fn(&[ProviderId]) + Send + Sync + 'static,
    ) -> Hub {
        self.report = Some(Box::new(report));
        self
    }

    pub fn republish_refresh(&self) {
        self.report_refresh(true);
    }

    fn report_refresh(&self, again: bool) {
        let Some(report) = &self.report else {
            return;
        };
        let mut reported = self.reported.lock().unwrap_or_else(PoisonError::into_inner);
        let pending = self.lock().poller.pending();
        let busy = !pending.is_empty();
        if busy == *reported && !(again && busy) {
            return;
        }
        *reported = busy;
        self.publishing.fetch_add(1, Ordering::SeqCst);
        let _busy = Busy(&self.publishing);
        if !self.closed.load(Ordering::SeqCst) {
            report(&pending);
        }
    }

    pub fn acknowledge(&self, provider: Option<ProviderId>) {
        let mut inner = self.lock();
        if !inner.alerts.acknowledge(provider) {
            return;
        }
        self.save_alerts(&inner.alerts);
        let Inner {
            snapshots, alerts, ..
        } = &mut *inner;
        for snap in snapshots.values_mut() {
            snap.alert = alerts.kind_of(snap.provider);
        }
        let (providers, all) = (inner.providers(), inner.ordered());
        drop(inner);
        self.emit(None, &providers, &all);
    }

    fn save_alerts(&self, alerts: &Alerts) {
        if let Some(store) = &self.store
            && let Err(e) = alerts.save(store)
        {
            eprintln!("the {ALERTS_FILE} file could not be written: {e}");
        }
    }

    fn save_reset_ping(&self, pinger: &ResetPinger) {
        if let Some(store) = &self.store
            && let Err(e) = pinger.save(store)
        {
            eprintln!("the {RESET_PING_FILE} file could not be written: {e}");
        }
    }

    pub fn snapshots(&self) -> Vec<SnapshotDTO> {
        self.lock().ordered()
    }

    pub fn config(&self) -> HudConfig {
        self.lock().config.clone()
    }

    pub fn snapshot(&self, provider: ProviderId) -> Option<SnapshotDTO> {
        let inner = self.lock();
        let mut snap = inner.snapshots.get(&provider).cloned()?;
        snap.alert = inner.alerts.kind_of(provider);
        Some(snap)
    }

    pub fn summary(&self, provider: ProviderId, lang: Lang) -> Option<String> {
        let inner = self.lock();
        let snap = inner
            .ordered()
            .into_iter()
            .find(|s| s.provider == provider)?;
        let (display, reset) = (inner.config.display, inner.config.reset_format);
        drop(inner);
        Some(format_summary(&snap, display, reset, lang.code(), now_ms()))
    }

    pub fn launch_login(&self, provider: ProviderId) -> Result<(), String> {
        if self.fixture.is_some() {
            return Err("sign-in is off while running with test data".into());
        }
        let paths = self.lock().config.cli_paths.clone();
        aiusage_core::providers::launch_login(provider, &paths)
    }

    pub fn issue(&self) -> Option<SaveIssue> {
        self.lock().issue.clone()
    }

    pub fn data_dir(&self) -> Option<std::path::PathBuf> {
        self.store.as_ref().map(|s| s.dir().to_path_buf())
    }

    fn emit(&self, snap: Option<&SnapshotDTO>, providers: &[ProviderId], all: &[SnapshotDTO]) {
        self.publishing.fetch_add(1, Ordering::SeqCst);
        let _busy = Busy(&self.publishing);
        if !self.closed.load(Ordering::SeqCst) {
            (self.publish)(snap, providers, all);
        }
    }

    pub fn start(self: &Arc<Self>) {
        let hub = Arc::clone(self);
        let spawned = thread::Builder::new()
            .name("poll-timer".into())
            .spawn(move || {
                if hub.fixture.is_some() {
                    hub.refresh();
                    return;
                }
                hub.detect();
                hub.run();
            });
        if let Ok(handle) = spawned {
            *self.timer.lock().unwrap_or_else(PoisonError::into_inner) = Some(handle);
        }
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
        if inner.config.reconcile(&installed) {
            self.save(&mut inner);
        }
        for p in inner.providers() {
            inner.poller.set_enabled(p, true, now);
        }
        let (providers, all) = (inner.providers(), inner.ordered());
        drop(inner);
        self.emit(None, &providers, &all);
    }

    fn save(&self, inner: &mut Inner) {
        if !matches!(inner.issue, None | Some(SaveIssue::Failed { .. })) {
            return;
        }
        let Some(store) = &self.store else {
            return;
        };
        inner.issue = match save_config(store, &inner.config) {
            Ok(()) => None,
            Err(e) => {
                eprintln!("settings could not be saved: {e}");
                Some(SaveIssue::Failed {
                    message: e.to_string(),
                })
            }
        };
    }

    fn run(self: &Arc<Self>) {
        loop {
            let scan = {
                let mut inner = self
                    .wake
                    .wait_while(self.lock(), |i| i.suspended() && !i.stopped)
                    .unwrap_or_else(PoisonError::into_inner);
                if inner.stopped {
                    return;
                }
                let resumed = std::mem::take(&mut inner.rescan);
                (resumed || scan_due(inner.next_scan, now_ms())).then(|| {
                    (
                        inner.providers(),
                        inner.config.cli_paths.clone(),
                        self.status_line(&inner.config),
                    )
                })
            };
            if let Some((providers, paths, status)) = scan {
                self.scan(&providers, &paths, status.as_deref());
            }
            let (plan, paths, status, until) = {
                let mut inner = self.lock();
                inner.dirty = false;
                let now = now_ms();
                if inner.config.reset_ping {
                    for p in inner.reset_pinger.take_due_providers(now) {
                        if inner.config.is_enabled(p) {
                            inner.poller.nudge(p, now);
                        }
                    }
                }
                let plan = inner.poller.poll(now);
                self.running.fetch_add(plan.start.len(), Ordering::SeqCst);
                let next_ping = inner
                    .config
                    .reset_ping
                    .then(|| inner.reset_pinger.next_due_at(now))
                    .flatten();
                let until = [plan.wake_at, Some(inner.next_scan), next_ping]
                    .into_iter()
                    .flatten()
                    .min()
                    .unwrap_or(inner.next_scan);
                (
                    plan.start,
                    inner.config.cli_paths.clone(),
                    self.status_line(&inner.config),
                    until,
                )
            };
            for start in plan {
                self.spawn(start, paths.clone(), status.clone());
            }
            let inner = self.lock();
            let wait = Duration::from_millis(until.saturating_sub(now_ms()).max(0) as u64);
            if !inner.dirty && !inner.rescan && !inner.suspended() && !inner.stopped {
                drop(
                    self.wake
                        .wait_timeout_while(inner, wait, |i| !i.dirty && !i.stopped),
                );
            }
        }
    }

    fn status_line(&self, config: &HudConfig) -> Option<PathBuf> {
        status_line_file(config, self.store.as_ref())
    }

    fn scan(
        &self,
        providers: &[ProviderId],
        paths: &BTreeMap<ProviderId, std::path::PathBuf>,
        status: Option<&Path>,
    ) {
        let found: Vec<(ProviderId, i64)> = providers
            .iter()
            .filter_map(|&p| latest_activity(p, status).map(|at| (p, at)))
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
        for (p, at) in found.into_iter().filter(|&(_, at)| at <= now) {
            inner.poller.activity(p, at);
        }
        for p in lifted {
            inner.poller.lock_lifted(p, now);
        }
        inner.next_scan = now + SCAN_EVERY;
    }

    fn spawn(
        self: &Arc<Self>,
        start: Start,
        paths: BTreeMap<ProviderId, std::path::PathBuf>,
        status: Option<PathBuf>,
    ) {
        let hub = Arc::clone(self);
        let status = status.filter(|_| start.provider == ProviderId::Claude);
        let (shared, previous) = {
            let inner = self.lock();
            let shared = shared_cache_dir(&inner.config);
            let previous = (shared.is_some() || status.is_some())
                .then(|| inner.snapshots.get(&start.provider).cloned())
                .flatten();
            (shared, previous)
        };
        let spawned = thread::Builder::new()
            .name(format!("query-{}", start.provider.as_str()))
            .spawn(move || {
                let opts = QueryOptions {
                    manual: start.manual,
                    unlock: start.unlock,
                    custom_paths: paths,
                    cancel: Some(Arc::clone(&hub.cancel)),
                    timeout: None,
                    claude_status_line_file: status,
                    shared_cache_dir: shared,
                    previous,
                };
                let fresh = query(start.provider, &opts);
                let (pings, paths) = hub.finish(start.provider, fresh);
                for target in pings {
                    hub.spawn_reset_ping(target, paths.clone());
                }
            });
        if spawned.is_err() {
            let _ = self.finish(
                start.provider,
                SnapshotDTO::failed(
                    start.provider,
                    true,
                    aiusage_core::Trouble::transient("could not start the query"),
                ),
            );
        }
    }

    fn finish(
        &self,
        provider: ProviderId,
        fresh: SnapshotDTO,
    ) -> (Vec<PingTarget>, BTreeMap<ProviderId, std::path::PathBuf>) {
        let now = now_ms();
        let outcome = Outcome::of(&fresh);
        let reset = fresh.next_reset(now);
        let pings = self.store(fresh, true);
        let mut inner = self.lock();
        let paths = inner.config.cli_paths.clone();
        inner
            .poller
            .finished(provider, outcome, reset, jitter(), now_ms());
        self.running.fetch_sub(1, Ordering::SeqCst);
        self.poke(inner);
        self.report_refresh(false);
        (pings, paths)
    }

    fn spawn_reset_ping(
        self: &Arc<Self>,
        target: PingTarget,
        paths: BTreeMap<ProviderId, std::path::PathBuf>,
    ) {
        if self.closed.load(Ordering::SeqCst) {
            return;
        }
        let hub = Arc::clone(self);
        let run_target = target.clone();
        self.running.fetch_add(1, Ordering::SeqCst);
        let spawned = thread::Builder::new()
            .name(format!("reset-ping-{}", run_target.provider.as_str()))
            .spawn(move || {
                let _busy = Busy(&hub.running);
                let outcome = send_ping(&run_target, &paths, Some(Arc::clone(&hub.cancel)));
                if outcome.ok {
                    eprintln!(
                        "reset-ping {} ({}): sent",
                        run_target.key,
                        outcome.model.as_deref().unwrap_or("default")
                    );
                } else {
                    eprintln!(
                        "reset-ping {}: {} ({})",
                        run_target.key,
                        if outcome.skipped { "skipped" } else { "failed" },
                        outcome.detail.as_deref().unwrap_or("unknown")
                    );
                }
                let mut inner = hub.lock();
                let now = now_ms();
                if inner.reset_pinger.finish(&run_target, &outcome, now) {
                    hub.save_reset_ping(&inner.reset_pinger);
                }
                drop(inner);
                if outcome.ok && !hub.closed.load(Ordering::SeqCst) {
                    for _ in 0..15 {
                        if hub.closed.load(Ordering::SeqCst) {
                            return;
                        }
                        thread::sleep(Duration::from_millis(200));
                    }
                    let mut inner = hub.lock();
                    inner.poller.nudge(run_target.provider, now_ms());
                    hub.poke(inner);
                }
            });
        if spawned.is_err() {
            self.running.fetch_sub(1, Ordering::SeqCst);
            let mut inner = self.lock();
            inner.reset_pinger.finish(
                &target,
                &PingOutcome::failed("could not spawn reset-ping thread"),
                now_ms(),
            );
        }
    }

    pub fn refresh(&self) {
        if let Some(list) = &self.fixture {
            for snap in rebase_fixture(list, now_ms()) {
                self.store(snap, false);
            }
            return;
        }
        let mut inner = self.lock();
        if !inner.poller.pending().is_empty() {
            return;
        }
        let now = now_ms();
        let mut ping_changed = false;
        for p in inner.providers() {
            ping_changed |= inner.reset_pinger.clear_auth_block(p);
            inner.poller.refresh(p, now);
        }
        if ping_changed {
            self.save_reset_ping(&inner.reset_pinger);
        }
        drop(inner);
        self.report_refresh(false);
        self.poke(self.lock());
    }

    pub fn retry(&self, provider: ProviderId) {
        let mut inner = self.lock();
        if inner.reset_pinger.clear_auth_block(provider) {
            self.save_reset_ping(&inner.reset_pinger);
        }
        inner.poller.request(provider, true, now_ms());
        self.poke(inner);
    }

    pub fn set_cause(&self, cause: Cause, on: bool) {
        let mut inner = self.lock();
        if let Some(suspended) = inner.causes.set(cause, on) {
            inner.poller.set_suspended(suspended, now_ms());
            inner.rescan |= !suspended;
            self.poke(inner);
        }
    }

    pub fn patch(&self, patch: &Map<String, Value>) -> Result<Change, Rejected> {
        let mut inner = self.lock();
        let next = inner.config.patched(patch)?;
        let now = now_ms();
        let live = self.fixture.is_none();
        for p in ProviderId::ALL {
            let on = next.is_enabled(p);
            if on != inner.config.is_enabled(p) {
                inner.poller.set_enabled(p, on && live, now);
            } else if on
                && live
                && (next.cli_paths.get(&p) != inner.config.cli_paths.get(&p)
                    || (p == ProviderId::Claude
                        && next.claude_status_line
                        && !inner.config.claude_status_line))
            {
                inner.poller.nudge(p, now);
            }
        }
        let before = std::mem::replace(&mut inner.config, next);
        let Inner {
            snapshots,
            pace,
            config,
            ..
        } = &mut *inner;
        for snap in snapshots.values_mut() {
            decorate(snap, config.look(snap.provider), pace, now);
        }
        self.save(&mut inner);
        let after = inner.config.clone();
        let (providers, all) = (inner.providers(), inner.ordered());
        self.poke(inner);
        self.emit(None, &providers, &all);
        self.report_refresh(false);
        Ok(Change { before, after })
    }

    pub fn remember(&self, edit: impl FnOnce(&mut HudConfig)) {
        let mut inner = self.lock();
        let before = inner.config.clone();
        edit(&mut inner.config);
        if inner.config != before {
            self.save(&mut inner);
        }
    }

    pub fn shutdown(&self) {
        let mut inner = self.lock();
        inner.stopped = true;
        self.closed.store(true, Ordering::SeqCst);
        self.cancel.store(true, Ordering::SeqCst);
        self.poke(inner);
        let timer = self
            .timer
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take();
        if let Some(timer) = timer {
            let _ = timer.join();
        }
        let until = Instant::now() + SHUTDOWN_WAIT;
        while self.running.load(Ordering::SeqCst) > 0 && Instant::now() < until {
            thread::sleep(Duration::from_millis(20));
        }
        while self.publishing.load(Ordering::SeqCst) > 0 {
            thread::sleep(Duration::from_millis(1));
        }
    }

    fn store(&self, mut fresh: SnapshotDTO, merge: bool) -> Vec<PingTarget> {
        let (merged, providers, all, notice, ping_targets) = {
            let mut inner = self.lock();
            let now = now_ms();
            if merge {
                mark_resets(inner.cache.get(fresh.provider), &mut fresh, now);
            }
            let mut merged = if merge {
                merge_snapshot(inner.snapshots.get(&fresh.provider), fresh, now)
            } else {
                fresh
            };
            if (merge || self.fixture.is_some())
                && inner.pace.record(&merged, now)
                && let Some(store) = &self.store
                && let Err(e) = inner.pace.save(store)
            {
                eprintln!("the {PACE_FILE} file could not be written: {e}");
            }
            let look = inner.config.look(merged.provider);
            decorate(&mut merged, look, &inner.pace, now);
            let crit_at = inner.config.crit_at;
            let observed = if inner.config.is_enabled(merged.provider) {
                inner.alerts.observe(&merged, crit_at, now)
            } else {
                Default::default()
            };
            if observed.changed {
                self.save_alerts(&inner.alerts);
            }
            let reset_ping_enabled = inner.config.reset_ping;
            let ping_targets = if self.fixture.is_none() && inner.config.is_enabled(merged.provider)
            {
                let res = inner
                    .reset_pinger
                    .observe(&merged, now, reset_ping_enabled);
                if res.changed {
                    self.save_reset_ping(&inner.reset_pinger);
                }
                res.trigger
            } else {
                Vec::new()
            };
            merged.alert = inner.alerts.kind_of(merged.provider);
            let notice = (self.fixture.is_none() && !observed.events.is_empty())
                .then(|| {
                    delivery(
                        inner.config.notifications,
                        inner.config.quiet_hours,
                        local_minute(now),
                    )
                })
                .flatten()
                .map(|only_hidden| Notification {
                    only_hidden,
                    alerts: observed.events,
                });
            if inner.cache.record(&merged)
                && let Some(store) = &self.store
                && let Err(e) = inner.cache.save(store)
            {
                eprintln!("the {CACHE_FILE} file could not be written: {e}");
            }
            inner.snapshots.insert(merged.provider, merged.clone());
            let all = inner.ordered();
            merged.recommended_next = all
                .iter()
                .any(|s| s.provider == merged.provider && s.recommended_next);
            (merged, inner.providers(), all, notice, ping_targets)
        };
        self.emit(Some(&merged), &providers, &all);
        if let (Some(notice), Some(notify)) = (notice, &self.notify) {
            self.publishing.fetch_add(1, Ordering::SeqCst);
            let _busy = Busy(&self.publishing);
            if !self.closed.load(Ordering::SeqCst) {
                notify(&notice);
            }
        }
        ping_targets
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use aiusage_core::alerts::ALERTS_FILE;
    use aiusage_core::config::CONFIG_FILE;
    use aiusage_core::poll::SECOND;
    use aiusage_core::{AlertKind, Headline, Level, Look, Outlook, Slot, Status, WindowKind};
    use serde_json::json;

    fn fixture() -> Vec<SnapshotDTO> {
        let path =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/hud_snapshots.json");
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

    fn patch(v: Value) -> Map<String, Value> {
        v.as_object().cloned().unwrap()
    }

    #[test]
    fn hud_fixture_covers_every_state() {
        let list = fixture();
        assert_eq!(list.len(), 5);
        let mut providers: Vec<_> = list.iter().map(|s| s.provider).collect();
        providers.dedup();
        assert_eq!(providers, ProviderId::ALL);
        let lines: Vec<&Headline> = list
            .iter()
            .flat_map(|s| s.rows.iter().chain(&s.compact).chain(&s.headline))
            .collect();
        for level in [Level::Normal, Level::Warn, Level::Danger, Level::Blocked] {
            assert!(lines.iter().any(|h| h.level == level), "{level:?}");
        }
        let (five, longer): (Vec<&Headline>, Vec<&Headline>) =
            lines.iter().partition(|h| h.kind == WindowKind::FiveHour);
        assert!(
            list.iter()
                .flat_map(|s| &s.rows)
                .any(|h| h.kind == WindowKind::FiveHour)
        );
        assert!(five.iter().all(|h| h.outlook == Outlook::Unknown
            && h.runs_out_at.is_none()
            && h.urgent_at.is_none()));
        for outlook in [
            Outlook::Unknown,
            Outlook::Safe,
            Outlook::RunsOut,
            Outlook::Exhausted,
        ] {
            assert!(longer.iter().any(|h| h.outlook == outlook), "{outlook:?}");
        }
        assert!(
            list.iter()
                .filter_map(|s| s.compact.as_ref())
                .any(|c| c.instead.is_some())
        );
        let now = list.iter().filter_map(|s| s.observed_at).max().unwrap();
        assert!(lines.iter().any(|h| h.reset_seen_at.is_some()));
        assert!(longer.iter().any(|h| h.urgent_at.is_some_and(|u| u <= now)));
        assert!(longer.iter().any(|h| h.urgent_at.is_some_and(|u| u > now)));
        assert!(list.iter().any(|s| s.stale && s.has_usage()));
        assert!(
            list.iter()
                .any(|s| s.status == Status::Error && !s.has_usage())
        );
        assert!(list.iter().any(|s| s.status == Status::Setup));
    }

    #[test]
    fn fixture_display_fields_match_the_core() {
        let list = fixture();
        let now = list.iter().filter_map(|s| s.observed_at).max().unwrap();
        for snap in list {
            let mut fresh = snap.clone();
            decorate(&mut fresh, Look::default(), &Pace::default(), now);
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
                .and_then(|s| Some(s.seven_day.as_ref()?.resets_at? - s.observed_at?))
        };
        assert_eq!(gap(&list), gap(&moved));
        let ahead = |l: &[SnapshotDTO]| {
            l.iter()
                .find(|s| s.provider == ProviderId::Claude)
                .and_then(|s| Some(s.compact.as_ref()?.runs_out_at? - s.observed_at?))
        };
        assert!(ahead(&list).is_some());
        assert_eq!(ahead(&list), ahead(&moved));
        let blocked = |l: &[SnapshotDTO]| {
            l.iter()
                .find(|s| s.provider == ProviderId::Antigravity)
                .and_then(|s| {
                    let b = s.blocked_by.as_ref()?;
                    Some((
                        b.resets_at? - s.observed_at?,
                        s.details[1].resets_at? - s.observed_at?,
                    ))
                })
        };
        assert_eq!(blocked(&list), Some((432_000_000, 432_000_000)));
        assert_eq!(blocked(&list), blocked(&moved));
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
    fn a_summary_is_written_for_a_known_tool_and_sign_in_is_off_with_test_data() {
        let hub = Hub::new(Some(fixture()), None, quiet);
        hub.refresh();
        let en = hub.summary(ProviderId::Antigravity, Lang::En).unwrap();
        let mut lines = en.lines();
        assert!(
            lines
                .next()
                .unwrap()
                .starts_with("Antigravity · Gemini Models")
        );
        assert!(
            lines
                .next()
                .unwrap()
                .starts_with("Blocked by the used-up 7d limit"),
            "{en}"
        );
        let ko = hub.summary(ProviderId::Opencode, Lang::Ko).unwrap();
        assert!(ko.ends_with("로그인: opencode auth login"), "{ko}");
        let fresh = Hub::new(Some(Vec::new()), None, quiet);
        assert_eq!(fresh.summary(ProviderId::Claude, Lang::En), None);
        assert!(hub.launch_login(ProviderId::Codex).is_err());
    }

    #[test]
    fn the_one_line_limit_changes_without_a_query_and_history_is_saved() {
        let store = scratch("pace");
        let hub = Hub::new(None, Some(store.clone()), quiet);
        let now = now_ms();
        let mut good = SnapshotDTO::ok(ProviderId::Codex, now);
        good.five_hour = Some(UsageWindow::new(50.0, Some(now + 3 * 3_600_000)));
        good.seven_day = Some(UsageWindow::new(20.0, Some(now + 100 * 3_600_000)));
        hub.store(good, true);
        let shown = |hub: &Hub| {
            let s = hub.snapshot(ProviderId::Codex).unwrap();
            let c = s.compact.unwrap();
            (c.label, c.outlook)
        };
        assert_eq!(shown(&hub), ("5h".to_string(), Outlook::Unknown));
        assert!(store.read(PACE_FILE).unwrap().is_some());
        hub.patch(&patch(json!({"compactWindows": {"codex": "sevenDay"}})))
            .unwrap();
        assert_eq!(shown(&hub), ("7d".to_string(), Outlook::Safe));
        assert!(!hub.lock().poller.is_running(ProviderId::Codex));
        assert_eq!(
            hub.config().compact_windows[&ProviderId::Claude],
            aiusage_core::config::CompactWindow::FiveHour
        );

        let again = Hub::new(None, Some(store.clone()), quiet);
        assert_eq!(again.lock().pace, hub.lock().pace);
        assert_ne!(again.lock().pace, Pace::default());
        let _ = std::fs::remove_dir_all(store.dir());
    }
    #[test]
    fn test_data_with_several_readings_draws_a_trend_without_saving() {
        let (now, hour) = (now_ms(), 3_600_000);
        let reading = |at: i64, percent: f64| {
            let mut s = SnapshotDTO::ok(ProviderId::Codex, at);
            s.five_hour = Some(UsageWindow::new(percent, Some(now + 3 * hour)));
            s
        };
        let store = scratch("trend");
        let list = vec![reading(now - hour, 10.0), reading(now, 40.0)];
        let hub = Hub::new(Some(list), Some(store.clone()), quiet);
        hub.refresh();
        let shown = hub.snapshot(ProviderId::Codex).unwrap();
        let used: Vec<f64> = shown.details[0]
            .pace_series
            .iter()
            .map(|p| p.used)
            .collect();
        assert_eq!(used, [10.0, 40.0]);
        assert_eq!(store.read(PACE_FILE).unwrap(), None);
        let _ = std::fs::remove_dir_all(store.dir());
    }

    #[test]
    fn each_tool_shows_its_own_window_and_two_line_rows_stay() {
        let hub = Hub::new(None, None, quiet);
        let (now, hour) = (now_ms(), 3_600_000);
        for (p, five, seven) in [
            (ProviderId::Codex, 50.0, 20.0),
            (ProviderId::Claude, 10.0, 60.0),
        ] {
            let mut s = SnapshotDTO::ok(p, now);
            s.five_hour = Some(UsageWindow::new(five, Some(now + 3 * hour)));
            s.seven_day = Some(UsageWindow::new(seven, Some(now + 100 * hour)));
            hub.store(s, true);
        }
        let shown = |p: ProviderId| {
            let s = hub.snapshot(p).unwrap();
            let c = s.compact.unwrap();
            (c.label, c.percent, s.rows)
        };
        let rows = |p: ProviderId| shown(p).2;
        let (codex_rows, claude_rows) = (rows(ProviderId::Codex), rows(ProviderId::Claude));
        assert_eq!(codex_rows.len(), 2);
        hub.patch(&patch(json!({
            "layout": "dual2Line",
            "compactWindows": {"codex": "sevenDay", "claude": "fiveHour"}
        })))
        .unwrap();
        let (label, percent, after) = shown(ProviderId::Codex);
        assert_eq!((label.as_str(), percent, &after), ("7d", 20.0, &codex_rows));
        let (label, percent, after) = shown(ProviderId::Claude);
        assert_eq!(
            (label.as_str(), percent, &after),
            ("5h", 10.0, &claude_rows)
        );
        hub.patch(&patch(json!({"compactWindows": {"claude": "auto"}})))
            .unwrap();
        let (label, percent, after) = shown(ProviderId::Claude);
        assert_eq!(
            (label.as_str(), percent, &after),
            ("7d", 60.0, &claude_rows)
        );
        assert_eq!(shown(ProviderId::Codex).0, "7d");
    }

    #[test]
    fn a_reset_stays_green_for_fifteen_minutes_across_a_restart() {
        let store = scratch("reset");
        let mut config = HudConfig::default();
        config.reconcile(&[ProviderId::Codex, ProviderId::Kiro]);
        save_config(&store, &config).unwrap();
        let hub = Hub::new(None, Some(store.clone()), quiet);
        let (now, hour) = (now_ms(), 3_600_000);
        let snap = |at: i64, p: f64, reset: i64| {
            let mut s = SnapshotDTO::ok(ProviderId::Codex, at);
            s.five_hour = Some(UsageWindow::new(p, Some(reset)));
            s
        };
        let green = |hub: &Hub| hub.snapshot(ProviderId::Codex).unwrap().rows[0].reset_seen_at;
        hub.store(snap(now - 2 * hour, 60.0, now - 60_000), true);
        for v in [
            json!({"warnAt": 50}),
            json!({"providers": [{"id": "codex", "enabled": false}, {"id": "kiro", "enabled": true}]}),
            json!({"providers": [{"id": "codex", "enabled": true}, {"id": "kiro", "enabled": true}]}),
        ] {
            hub.patch(&patch(v)).unwrap();
            assert_eq!(green(&hub), None);
        }
        hub.store(snap(now, 2.0, now + 5 * hour), true);
        assert_eq!(green(&hub), Some(now - 60_000));
        hub.store(
            SnapshotDTO::failed(
                ProviderId::Codex,
                true,
                aiusage_core::Trouble::transient("slow"),
            ),
            true,
        );
        assert!(hub.snapshot(ProviderId::Codex).unwrap().stale);
        assert_eq!(green(&hub), Some(now - 60_000));

        let again = Hub::new(None, Some(store.clone()), quiet);
        assert_eq!(green(&again), Some(now - 60_000));
        again.store(snap(now_ms(), 3.0, now + 5 * hour), true);
        assert_eq!(green(&again), Some(now - 60_000));
        let _ = std::fs::remove_dir_all(store.dir());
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

        hub.patch(&patch(json!({
            "warnAt": 85,
            "providers": [{"id": "codex", "enabled": true}, {"id": "kiro", "enabled": true}]
        })))
        .unwrap();
        assert_eq!(hub.providers(), [ProviderId::Codex, ProviderId::Kiro]);
        assert_eq!(
            hub.snapshots()[0].headline.as_ref().unwrap().level,
            aiusage_core::Level::Normal
        );
        hub.remember(|c| c.pill = true);
        hub.retry(ProviderId::Kiro);
        hub.refresh();

        let again = Hub::new(None, Some(store.clone()), quiet);
        assert_eq!(again.config().warn_at, 85.0);
        assert!(again.config().pill);

        assert_eq!(again.issue(), None);
        let _ = std::fs::remove_dir_all(store.dir());
    }

    #[test]
    fn settings_apply_at_once_and_bad_values_change_nothing() {
        let store = scratch("apply");
        let seen = Arc::new(AtomicUsize::new(0));
        let count = Arc::clone(&seen);
        let hub = Hub::new(None, Some(store.clone()), move |s, _, _| {
            if s.is_none() {
                count.fetch_add(1, Ordering::SeqCst);
            }
        });
        let change = hub
            .patch(&patch(json!({"layout": "dual2Line", "pinned": false})))
            .unwrap();
        assert!(change.before.pinned && !change.after.pinned);
        assert_eq!(seen.load(Ordering::SeqCst), 1);
        let saved = load_config(&store, 0).config;
        assert_eq!(saved.layout, aiusage_core::config::Layout::Dual2Line);
        assert!(!saved.pinned);

        let errors = hub
            .patch(&patch(
                json!({"warnAt": 99, "display": "remaining", "positions": {}}),
            ))
            .unwrap_err();
        assert_eq!(errors.len(), 2);
        assert_eq!(hub.config(), saved);
        assert_eq!(load_config(&store, 0).config, saved);
        assert_eq!(seen.load(Ordering::SeqCst), 1);

        std::fs::remove_dir_all(store.dir()).unwrap();
        std::fs::write(store.dir(), b"not a folder").unwrap();
        hub.patch(&patch(json!({"highContrast": true}))).unwrap();
        assert!(hub.config().high_contrast);
        assert!(matches!(hub.issue(), Some(SaveIssue::Failed { .. })));
        std::fs::remove_file(store.dir()).unwrap();
        hub.patch(&patch(json!({"highContrast": false}))).unwrap();
        assert_eq!(hub.issue(), None);
        let _ = std::fs::remove_dir_all(store.dir());
    }

    #[test]
    fn background_opacity_survives_a_restart_and_resets() {
        let store = scratch("opacity");
        let hub = Hub::new(None, Some(store.clone()), quiet);
        hub.patch(&patch(json!({"backgroundOpacity": 80}))).unwrap();
        assert_eq!(hub.config().background_opacity, Some(80.0));
        let again = Hub::new(None, Some(store.clone()), quiet);
        assert_eq!(again.config().background_opacity, Some(80.0));
        assert!(
            again
                .patch(&patch(json!({"backgroundOpacity": 50})))
                .is_err()
        );
        assert_eq!(load_config(&store, 0).config.background_opacity, Some(80.0));
        again
            .patch(&patch(json!({"backgroundOpacity": null})))
            .unwrap();
        assert_eq!(load_config(&store, 0).config.background_opacity, None);
        let _ = std::fs::remove_dir_all(store.dir());
    }

    #[test]
    fn fullscreen_auto_hide_survives_a_restart() {
        let store = scratch("fullscreen");
        let hub = Hub::new(None, Some(store.clone()), quiet);
        hub.patch(&patch(json!({"hideInFullscreen": true})))
            .unwrap();
        let again = Hub::new(None, Some(store.clone()), quiet);
        let saved = serde_json::to_value(again.config()).unwrap();
        assert_eq!(saved["hideInFullscreen"], true);
        let _ = std::fs::remove_dir_all(store.dir());
    }

    #[test]
    fn only_one_tool_carries_the_star_and_it_moves_with_updates() {
        type Seen = Vec<(Option<SnapshotDTO>, Vec<SnapshotDTO>)>;
        let seen: Arc<Mutex<Seen>> = Arc::new(Mutex::new(Vec::new()));
        let sink = Arc::clone(&seen);
        let hub = Hub::new(None, None, move |s, _, all| {
            sink.lock().unwrap().push((s.cloned(), all.to_vec()));
        });
        hub.patch(&patch(json!({"providers": [
            {"id": "claude", "enabled": true},
            {"id": "codex", "enabled": true}
        ]})))
        .unwrap();
        let (now, hour) = (now_ms(), 3_600_000);
        let snap = |p: ProviderId, seven: f64| {
            let mut s = SnapshotDTO::ok(p, now);
            s.five_hour = Some(UsageWindow::new(10.0, Some(now + 5 * hour)));
            s.seven_day = Some(UsageWindow::new(seven, Some(now + 168 * hour)));
            s
        };
        let stars = |list: &[SnapshotDTO]| {
            list.iter()
                .map(|s| (s.provider, s.recommended_next))
                .collect::<Vec<_>>()
        };
        let last = || seen.lock().unwrap().last().cloned().unwrap();
        hub.store(snap(ProviderId::Codex, 20.0), true);
        assert_eq!(stars(&hub.snapshots()), [(ProviderId::Codex, false)]);
        hub.store(snap(ProviderId::Claude, 60.0), true);
        let (one, all) = last();
        assert!(!one.unwrap().recommended_next);
        assert_eq!(
            stars(&all),
            [(ProviderId::Claude, false), (ProviderId::Codex, true)]
        );
        assert_eq!(stars(&hub.snapshots()), stars(&all));

        hub.store(snap(ProviderId::Claude, 2.0), true);
        let (one, all) = last();
        assert!(one.unwrap().recommended_next);
        assert_eq!(
            stars(&all),
            [(ProviderId::Claude, true), (ProviderId::Codex, false)]
        );

        hub.store(
            SnapshotDTO::failed(
                ProviderId::Claude,
                true,
                aiusage_core::Trouble::transient("slow"),
            ),
            true,
        );
        let (one, all) = last();
        let one = one.unwrap();
        assert!(one.stale && !one.recommended_next);
        assert!(all.iter().all(|s| !s.recommended_next));
        hub.patch(&patch(json!({"warnAt": 15}))).unwrap();
        assert!(hub.snapshots().iter().all(|s| !s.recommended_next));
    }

    #[test]
    fn the_shared_cache_folder_is_named_only_when_turned_on() {
        let mut config = HudConfig::default();
        assert_eq!(shared_cache_dir(&config), None);
        config.shared_usage_cache = true;
        assert_eq!(
            shared_cache_dir(&config),
            aiusage_core::shared_cache::default_dir()
        );
        assert!(shared_cache_dir(&config).is_some());
    }

    #[test]
    fn the_status_line_file_is_used_only_when_turned_on() {
        let store = scratch("statusline");
        let mut config = HudConfig::default();
        assert_eq!(status_line_file(&config, Some(&store)), None);
        config.claude_status_line = true;
        assert_eq!(status_line_file(&config, None), None);
        assert_eq!(
            status_line_file(&config, Some(&store)),
            Some(store.path(STATUS_LINE_FILE))
        );
        let custom = store.path("custom.json");
        unsafe { std::env::set_var(STATUS_LINE_ENV, &custom) };
        assert_eq!(status_line_file(&config, None), Some(custom.clone()));
        unsafe { std::env::remove_var(STATUS_LINE_ENV) };

        std::fs::create_dir_all(store.dir()).unwrap();
        let file = store.path(STATUS_LINE_FILE);
        let later = now_ms() + 86_400_000;
        std::fs::File::create(&file)
            .unwrap()
            .set_modified(UNIX_EPOCH + Duration::from_millis(later as u64))
            .unwrap();
        assert_eq!(
            latest_activity(ProviderId::Claude, Some(&file)),
            Some(later)
        );
        assert_eq!(
            latest_activity(ProviderId::Codex, Some(&file)),
            activity::latest(ProviderId::Codex)
        );
        assert_eq!(
            latest_activity(ProviderId::Claude, None),
            activity::latest(ProviderId::Claude)
        );
        let _ = std::fs::remove_dir_all(store.dir());
    }

    fn noticing(store: Option<Store>, fixture: Option<Vec<SnapshotDTO>>) -> (Hub, Notices) {
        let notices: Notices = Arc::default();
        let sink = Arc::clone(&notices);
        let hub = Hub::new(fixture, store, quiet)
            .notifying(move |n| sink.lock().unwrap().push(n.clone()));
        (hub, notices)
    }

    type Notices = Arc<Mutex<Vec<Notification>>>;

    fn codex(at: i64, p: f64, reset: i64) -> SnapshotDTO {
        let mut s = SnapshotDTO::ok(ProviderId::Codex, at);
        s.five_hour = Some(UsageWindow::new(p, Some(reset)));
        s
    }

    #[test]
    fn alerts_badge_the_tool_until_dismissed_and_survive_a_restart() {
        let store = scratch("alerts");
        let mut config = HudConfig::default();
        config.reconcile(&[ProviderId::Codex]);
        save_config(&store, &config).unwrap();
        let (hub, notices) = noticing(Some(store.clone()), None);
        let (now, hour) = (now_ms() - 2, 3_600_000);
        let alert = |hub: &Hub| hub.snapshots()[0].alert;
        hub.store(codex(now, 50.0, now + hour), true);
        assert_eq!(alert(&hub), None);
        hub.store(codex(now + 1, 95.0, now + hour), true);
        assert_eq!(alert(&hub), Some(AlertKind::Limit));
        assert!(notices.lock().unwrap().is_empty(), "off by default");
        assert!(store.read(ALERTS_FILE).unwrap().is_some());

        let (again, resent) = noticing(Some(store.clone()), None);
        assert_eq!(again.snapshots()[0].alert, Some(AlertKind::Limit));
        again
            .patch(&patch(json!({"notifications": "always", "critAt": 80})))
            .unwrap();
        again.store(codex(now + 2, 96.0, now + hour), true);
        assert!(resent.lock().unwrap().is_empty());
        again.acknowledge(Some(ProviderId::Codex));
        assert_eq!(alert(&again), None);

        let (third, _) = noticing(Some(store.clone()), None);
        assert_eq!(third.snapshots()[0].alert, None);
        let _ = std::fs::remove_dir_all(store.dir());
    }

    #[test]
    fn a_window_that_expired_at_the_source_keeps_the_limit_badge() {
        let (hub, notices) = noticing(None, None);
        let (now, hour) = (now_ms() - 2, 3_600_000);
        hub.patch(&patch(json!({
            "notifications": "always",
            "providers": [{"id": "codex", "enabled": true}]
        })))
        .unwrap();
        let badge = |hub: &Hub| hub.snapshot(ProviderId::Codex).unwrap().alert;
        let mut full = codex(now, 95.0, 0);
        full.five_hour = Some(UsageWindow::new(95.0, None));
        hub.store(full, true);
        let mut expired = codex(now + 1, 71.0, now - hour);
        expired.five_hour = expired.five_hour.map(|w| w.normalized(now));
        hub.store(expired, true);
        assert_eq!(badge(&hub), Some(AlertKind::Limit));
        assert_eq!(notices.lock().unwrap().len(), 1);
        let mut blank = codex(now + 2, 0.0, 0);
        blank.five_hour = Some(UsageWindow::new(0.0, None));
        hub.store(blank, true);
        assert_eq!(badge(&hub), Some(AlertKind::Recovered));
        assert_eq!(notices.lock().unwrap().len(), 2);
    }

    #[test]
    fn a_late_answer_from_a_switched_off_tool_raises_nothing() {
        let store = scratch("late");
        let (hub, notices) = noticing(Some(store.clone()), None);
        let (now, hour) = (now_ms() - 2, 3_600_000);
        let tools = |codex: bool| {
            patch(json!({"notifications": "always", "providers": [
                {"id": "codex", "enabled": codex},
                {"id": "kiro", "enabled": true}
            ]}))
        };
        let badge = |hub: &Hub| hub.snapshot(ProviderId::Codex).unwrap().alert;
        hub.patch(&tools(false)).unwrap();
        hub.store(codex(now, 95.0, now + hour), true);
        assert!(notices.lock().unwrap().is_empty());
        assert_eq!(badge(&hub), None);
        assert_eq!(store.read(ALERTS_FILE).unwrap(), None);

        hub.patch(&tools(true)).unwrap();
        hub.store(codex(now + 1, 95.0, now + hour), true);
        assert_eq!(notices.lock().unwrap().len(), 1);
        let saved = store.read(ALERTS_FILE).unwrap();

        hub.patch(&tools(false)).unwrap();
        hub.store(codex(now + 2, 1.0, now + 6 * hour), true);
        assert_eq!(notices.lock().unwrap().len(), 1);
        assert_eq!(badge(&hub), Some(AlertKind::Limit));
        assert_eq!(store.read(ALERTS_FILE).unwrap(), saved);
        let _ = std::fs::remove_dir_all(store.dir());
    }

    #[test]
    fn dismissing_publishes_the_new_badges() {
        let seen = Arc::new(AtomicUsize::new(0));
        let count = Arc::clone(&seen);
        let hub = Hub::new(None, None, move |s, _, all| {
            if s.is_none() && all.iter().all(|s| s.alert.is_none()) {
                count.fetch_add(1, Ordering::SeqCst);
            }
        });
        hub.patch(&patch(
            json!({"providers": [{"id": "codex", "enabled": true}]}),
        ))
        .unwrap();
        let before = seen.load(Ordering::SeqCst);
        hub.store(codex(now_ms(), 95.0, now_ms() + 3_600_000), true);
        hub.acknowledge(None);
        assert_eq!(seen.load(Ordering::SeqCst), before + 1);
        hub.acknowledge(None);
        assert_eq!(seen.load(Ordering::SeqCst), before + 1);
    }

    #[test]
    fn notifications_follow_the_mode_and_quiet_hours() {
        let (hub, notices) = noticing(None, None);
        let (now, hour) = (now_ms() - 2, 3_600_000);
        hub.patch(&patch(json!({
            "notifications": "whenHidden",
            "providers": [{"id": "codex", "enabled": true}]
        })))
        .unwrap();
        assert_eq!(hub.providers(), [ProviderId::Codex]);
        hub.store(codex(now, 95.0, now + hour), true);
        let sent = notices.lock().unwrap().clone();
        assert_eq!(sent.len(), 1);
        assert!(sent[0].only_hidden);
        assert_eq!(sent[0].alerts[0].kind, AlertKind::Limit);
        hub.store(codex(now + 1, 97.0, now + hour), true);
        assert_eq!(notices.lock().unwrap().len(), 1);

        let minute = aiusage_core::alerts::local_minute(now_ms());
        let clock = |m: u16| format!("{:02}:{:02}", m / 60 % 24, m % 60);
        hub.patch(&patch(json!({
            "notifications": "always",
            "quietHours": {"start": clock(minute + 1440 - 60), "end": clock(minute + 60)}
        })))
        .unwrap();
        hub.store(codex(now + 2, 1.0, now + 6 * hour), true);
        assert_eq!(notices.lock().unwrap().len(), 1);
        assert_eq!(
            hub.lock().snapshots[&ProviderId::Codex].alert,
            Some(AlertKind::Recovered)
        );
    }

    #[test]
    fn test_data_shows_badges_but_never_notifies() {
        let (hub, notices) = noticing(None, Some(fixture()));
        hub.patch(&patch(json!({"notifications": "always"})))
            .unwrap();
        hub.refresh();
        hub.refresh();
        let ag = hub.snapshot(ProviderId::Antigravity).unwrap();
        assert_eq!(ag.alert, Some(AlertKind::Limit));
        assert_eq!(hub.snapshot(ProviderId::Codex).unwrap().alert, None);
        assert!(notices.lock().unwrap().is_empty());
    }

    #[test]
    fn polling_resumes_only_when_every_cause_clears() {
        let mut causes = Causes::default();
        assert_eq!(causes.set(Cause::Lock, true), Some(true));
        assert_eq!(causes.set(Cause::Sleep, true), None);
        assert_eq!(causes.set(Cause::Lock, false), None);
        assert_eq!(causes.set(Cause::Lock, false), None);
        assert_eq!(causes.set(Cause::Display, true), None);
        assert_eq!(causes.set(Cause::Sleep, false), None);
        assert_eq!(causes.set(Cause::Display, false), Some(false));
        assert_eq!(causes.set(Cause::Sleep, false), None);
        assert_eq!(causes, Causes::default());

        let hub = Hub::new(None, None, quiet);
        hub.set_cause(Cause::Sleep, true);
        hub.set_cause(Cause::Lock, true);
        hub.set_cause(Cause::Sleep, false);
        assert_eq!(hub.lock().causes.set(Cause::Lock, true), None);
        hub.set_cause(Cause::Lock, false);
        assert_eq!(hub.lock().causes, Causes::default());
    }

    fn within(what: &str, done: impl Fn() -> bool) {
        let until = Instant::now() + Duration::from_secs(20);
        while !done() {
            assert!(Instant::now() < until, "timed out: {what}");
            thread::sleep(Duration::from_millis(5));
        }
    }

    fn poke(hub: &Hub) {
        hub.poke(hub.lock());
        thread::sleep(Duration::from_millis(100));
    }

    #[test]
    fn a_suspended_timer_neither_scans_nor_reserves_until_every_cause_clears() {
        let hub = Arc::new(Hub::new(None, None, quiet));
        switch_on(&hub, &[]);
        hub.set_cause(Cause::Sleep, true);
        hub.set_cause(Cause::Display, true);
        hub.lock().next_scan = 0;
        let runner = Arc::clone(&hub);
        let timer = thread::spawn(move || runner.run());
        thread::sleep(Duration::from_millis(100));
        assert_eq!(hub.lock().next_scan, 0);

        hub.patch(&patch(json!({"warnAt": 50}))).unwrap();
        hub.set_cause(Cause::Lock, true);
        hub.set_cause(Cause::Sleep, false);
        hub.set_cause(Cause::Display, false);
        poke(&hub);
        assert_eq!(hub.lock().next_scan, 0);

        hub.set_cause(Cause::Lock, false);
        within("a scan after resume", || hub.lock().next_scan != 0);

        let later = now_ms() + SCAN_EVERY - SECOND;
        hub.set_cause(Cause::Display, true);
        hub.lock().next_scan = later;
        poke(&hub);
        assert_eq!(hub.lock().next_scan, later);
        hub.set_cause(Cause::Display, false);
        within("a scan that was not yet due", || {
            hub.lock().next_scan != later
        });

        hub.set_cause(Cause::Sleep, true);
        poke(&hub);
        hub.shutdown();
        within("shutdown while suspended", || timer.is_finished());
        timer.join().unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn requests_made_while_suspended_run_once_after_the_wake_delay() {
        use std::os::unix::fs::PermissionsExt;
        let dir = scratch("suspend-cli").dir().to_path_buf();
        std::fs::create_dir_all(&dir).unwrap();
        let program = dir.join("opencode");
        let runs = dir.join("runs");
        let text = format!("#!/bin/sh\necho run >> '{}'\nexit 3\n", runs.display());
        std::fs::write(&program, text).unwrap();
        std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o755)).unwrap();
        let count = || std::fs::read_to_string(&runs).map_or(0, |t| t.lines().count());
        let tool = ProviderId::Opencode;
        let hub = Arc::new(Hub::new(None, None, quiet));
        switch_on(&hub, &[tool]);
        hub.patch(&patch(json!({"cliPaths": {"opencode": program}})))
            .unwrap();
        let runner = Arc::clone(&hub);
        let timer = thread::spawn(move || runner.run());
        let idle = || {
            hub.snapshot(tool).is_some()
                && !hub.lock().poller.is_running(tool)
                && hub.running.load(Ordering::SeqCst) == 0
        };
        within("the first query", idle);
        assert_eq!(count(), 1);

        hub.set_cause(Cause::Lock, true);
        hub.lock().next_scan = 0;
        hub.refresh();
        poke(&hub);
        assert_eq!(hub.lock().next_scan, 0);
        assert_eq!(hub.lock().poller.pending(), [tool]);
        assert_eq!(count(), 1);

        let resumed = Instant::now();
        hub.set_cause(Cause::Lock, false);
        within("the activity check", || hub.lock().next_scan != 0);
        assert_eq!(count(), 1);
        within("the queued query", || count() == 2);
        assert!(resumed.elapsed() >= Duration::from_millis(4_900));
        within("its answer", || {
            hub.lock().poller.pending().is_empty() && idle()
        });
        thread::sleep(Duration::from_millis(200));
        assert_eq!(count(), 2);
        hub.shutdown();
        timer.join().unwrap();
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_clock_set_back_does_not_postpone_the_scan() {
        let next = 1_900_000_000_000;
        assert!(!scan_due(next, next - SCAN_EVERY));
        assert!(!scan_due(next, next - 1));
        assert!(scan_due(next, next));
        assert!(scan_due(next, next + 5));
        assert!(scan_due(next, next - SCAN_EVERY - 1));
        assert!(scan_due(next, next - 3 * 60 * 60 * 1_000));
    }

    #[test]
    fn newer_settings_are_never_overwritten() {
        let store = scratch("newer");
        let text = r#"{"version": 9, "warnAt": 60}"#;
        store.write(CONFIG_FILE, text.as_bytes()).unwrap();
        let hub = Hub::new(None, Some(store.clone()), quiet);

        assert_eq!(hub.issue(), Some(SaveIssue::Newer { version: 9 }));
        assert_eq!(hub.config().warn_at, 60.0);
        hub.patch(&patch(json!({"warnAt": 70}))).unwrap();
        hub.remember(|c| c.last_monitor = Some("m".into()));
        assert_eq!(store.read(CONFIG_FILE).unwrap().as_deref(), Some(text));
        let _ = std::fs::remove_dir_all(store.dir());
    }

    #[test]
    fn fixture_mode_writes_nothing() {
        let store = scratch("fixture");
        let hub = Hub::new(Some(fixture()), Some(store.clone()), quiet);
        hub.refresh();
        assert_eq!(hub.snapshots().len(), 5);
        hub.patch(&patch(json!({"warnAt": 50}))).unwrap();
        assert_eq!(hub.issue(), Some(SaveIssue::Session));
        hub.shutdown();
        assert!(!store.dir().exists());
    }

    #[test]
    fn nothing_is_published_after_shutdown() {
        let seen = Arc::new(AtomicUsize::new(0));
        let count = Arc::clone(&seen);
        let hub = Arc::new(Hub::new(Some(fixture()), None, move |_, _, _| {
            thread::sleep(Duration::from_millis(2));
            count.fetch_add(1, Ordering::SeqCst);
        }));
        hub.start();
        hub.shutdown();
        assert!(hub.timer.lock().unwrap().is_none());
        assert_eq!(hub.publishing.load(Ordering::SeqCst), 0);
        let after = seen.load(Ordering::SeqCst);
        hub.refresh();
        hub.patch(&patch(json!({"warnAt": 50}))).unwrap();
        hub.shutdown();
        assert_eq!(seen.load(Ordering::SeqCst), after);
        assert_eq!(hub.snapshots().len(), 5);
    }

    type Reports = Arc<Mutex<Vec<Vec<ProviderId>>>>;

    fn reporting(hub: Hub) -> (Arc<Hub>, Reports) {
        let reports: Reports = Arc::default();
        let sink = Arc::clone(&reports);
        let hub = hub.reporting_refresh(move |p| sink.lock().unwrap().push(p.to_vec()));
        (Arc::new(hub), reports)
    }

    fn switch_on(hub: &Hub, on: &[ProviderId]) {
        let tools: Vec<Value> = ProviderId::ALL
            .into_iter()
            .map(|p| json!({"id": p.as_str(), "enabled": on.contains(&p)}))
            .collect();
        hub.patch(&patch(json!({"providers": tools}))).unwrap();
        for p in ProviderId::ALL {
            hub.lock().poller.set_enabled(p, on.contains(&p), now_ms());
        }
    }

    fn start_due(hub: &Hub) -> Vec<ProviderId> {
        let plan = hub.lock().poller.poll(now_ms());
        hub.running.fetch_add(plan.start.len(), Ordering::SeqCst);
        plan.start.iter().map(|s| s.provider).collect()
    }

    #[test]
    fn a_refresh_reports_busy_once_and_idle_after_the_last_answer() {
        let order = Arc::new(Mutex::new(Vec::new()));
        let (published, reported) = (Arc::clone(&order), Arc::clone(&order));
        let hub = Hub::new(None, None, move |s, _, _| {
            if s.is_some() {
                published.lock().unwrap().push("snapshot");
            }
        })
        .reporting_refresh(move |p| {
            reported
                .lock()
                .unwrap()
                .push(if p.is_empty() { "idle" } else { "busy" });
        });
        let both = [ProviderId::Codex, ProviderId::Kiro];
        switch_on(&hub, &both);
        hub.refresh();
        hub.refresh();
        assert_eq!(*order.lock().unwrap(), ["busy"]);
        assert_eq!(start_due(&hub), both);
        hub.finish(
            ProviderId::Codex,
            SnapshotDTO::failed(
                ProviderId::Codex,
                true,
                aiusage_core::Trouble::transient("Codex timed out"),
            ),
        );
        assert_eq!(*order.lock().unwrap(), ["busy", "snapshot"]);
        hub.finish(
            ProviderId::Kiro,
            SnapshotDTO::ok(ProviderId::Kiro, now_ms()),
        );
        assert_eq!(
            *order.lock().unwrap(),
            ["busy", "snapshot", "snapshot", "idle"]
        );
        hub.refresh();
        assert_eq!(order.lock().unwrap().len(), 4);
    }

    #[test]
    fn a_refresh_with_nothing_to_wait_for_reports_nothing() {
        let (none, reports) = reporting(Hub::new(None, None, quiet));
        switch_on(&none, &[]);
        none.refresh();
        none.republish_refresh();
        assert!(reports.lock().unwrap().is_empty());

        let (test_data, reports) = reporting(Hub::new(Some(fixture()), None, quiet));
        test_data.refresh();
        test_data.retry(ProviderId::Codex);
        test_data.republish_refresh();
        assert!(reports.lock().unwrap().is_empty());

        let (retried, reports) = reporting(Hub::new(None, None, quiet));
        switch_on(&retried, &[ProviderId::Codex]);
        retried.retry(ProviderId::Codex);
        retried.refresh();
        assert!(reports.lock().unwrap().is_empty());
    }

    #[test]
    fn switching_the_last_target_off_releases_the_refresh() {
        let (hub, reports) = reporting(Hub::new(None, None, quiet));
        switch_on(&hub, &[ProviderId::Codex]);
        hub.refresh();
        hub.republish_refresh();
        let busy = vec![ProviderId::Codex];
        assert_eq!(*reports.lock().unwrap(), [busy.clone(), busy.clone()]);
        hub.patch(&patch(
            json!({"providers": [{"id": "codex", "enabled": false}]}),
        ))
        .unwrap();
        assert_eq!(*reports.lock().unwrap(), [busy.clone(), busy, Vec::new()]);
    }

    #[cfg(unix)]
    #[test]
    fn a_refresh_over_real_processes_stays_busy_through_the_reserved_query() {
        use std::os::unix::fs::PermissionsExt;
        let dir = scratch("refresh-cli").dir().to_path_buf();
        std::fs::create_dir_all(&dir).unwrap();
        let answer = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../tests/fixtures/claude_usage_stream.jsonl");
        let script = |name: &str, body: String| {
            let path = dir.join(name);
            let runs = dir.join(format!("{name}.runs"));
            let text = format!(
                "#!/bin/sh\necho run >> '{}'\n/bin/sleep 0.4\n{body}\n",
                runs.display()
            );
            std::fs::write(&path, text).unwrap();
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
            path
        };
        let claude = script("claude", format!("/bin/cat '{}'", answer.display()));
        let opencode = script("opencode", "exit 3".into());
        let (hub, reports) = reporting(Hub::new(None, None, quiet));
        let on = [ProviderId::Claude, ProviderId::Opencode];
        switch_on(&hub, &on);
        hub.patch(&patch(json!({"cliPaths": {
            "claude": claude, "opencode": opencode
        }})))
        .unwrap();
        let runner = Arc::clone(&hub);
        let timer = thread::spawn(move || runner.run());
        let wait = |done: &dyn Fn() -> bool| {
            let until = Instant::now() + Duration::from_secs(20);
            while !done() {
                assert!(Instant::now() < until, "timed out");
                thread::sleep(Duration::from_millis(10));
            }
        };
        wait(&|| on.iter().all(|&p| hub.lock().poller.is_running(p)));
        hub.refresh();
        hub.refresh();
        assert_eq!(*reports.lock().unwrap(), [on.to_vec()]);
        wait(&|| reports.lock().unwrap().len() == 2);
        assert_eq!(*reports.lock().unwrap(), [on.to_vec(), Vec::new()]);
        for name in ["claude", "opencode"] {
            let runs = std::fs::read_to_string(dir.join(format!("{name}.runs"))).unwrap();
            assert_eq!(runs.lines().count(), 2, "{name}");
        }
        assert_eq!(hub.snapshot(ProviderId::Claude).unwrap().status, Status::Ok);
        assert_ne!(
            hub.snapshot(ProviderId::Opencode).unwrap().status,
            Status::Ok
        );
        hub.shutdown();
        timer.join().unwrap();
        let _ = std::fs::remove_dir_all(dir);
    }

    fn refreshed_earlier(hub: &Hub, tools: &[ProviderId]) {
        let past = now_ms() - 11 * SECOND;
        for &p in tools {
            assert!(hub.lock().poller.refresh(p, past));
        }
    }

    fn answer(hub: &Hub, provider: ProviderId) {
        hub.finish(provider, SnapshotDTO::ok(provider, now_ms()));
    }

    #[test]
    fn a_refresh_still_waiting_after_the_cooldown_ignores_the_next_one() {
        let (hub, reports) = reporting(Hub::new(None, None, quiet));
        let (codex, kiro) = (ProviderId::Codex, ProviderId::Kiro);
        switch_on(&hub, &[codex, kiro]);
        refreshed_earlier(&hub, &[codex, kiro]);
        assert_eq!(start_due(&hub), [codex, kiro]);
        answer(&hub, codex);
        hub.refresh();
        assert_eq!(start_due(&hub), []);
        assert_eq!(hub.lock().poller.pending(), [kiro]);
        answer(&hub, kiro);
        assert_eq!(start_due(&hub), []);
        assert_eq!(*reports.lock().unwrap(), [vec![kiro], Vec::new()]);
        hub.refresh();
        assert_eq!(start_due(&hub), [codex, kiro]);
    }

    #[test]
    fn a_retry_or_automatic_query_does_not_hold_back_a_refresh() {
        let hub = Hub::new(None, None, quiet);
        let (codex, kiro) = (ProviderId::Codex, ProviderId::Kiro);
        switch_on(&hub, &[codex, kiro]);
        assert!(
            hub.lock()
                .poller
                .request(codex, true, now_ms() - 11 * SECOND)
        );
        assert_eq!(start_due(&hub), [codex, kiro]);
        hub.refresh();
        assert_eq!(hub.lock().poller.pending(), [codex, kiro]);
        answer(&hub, codex);
        answer(&hub, kiro);
        assert_eq!(start_due(&hub), [codex, kiro]);
        answer(&hub, codex);
        answer(&hub, kiro);
        hub.refresh();
        assert!(hub.lock().poller.pending().is_empty());
        assert_eq!(start_due(&hub), []);
    }

    #[cfg(unix)]
    #[test]
    fn a_long_refresh_over_real_processes_queries_each_tool_once() {
        use std::os::unix::fs::PermissionsExt;
        let dir = scratch("long-refresh-cli").dir().to_path_buf();
        std::fs::create_dir_all(&dir).unwrap();
        let answer = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../tests/fixtures/claude_usage_stream.jsonl");
        let release = dir.join("release");
        let script = |name: &str, body: String| {
            let path = dir.join(name);
            let runs = dir.join(format!("{name}.runs"));
            let text = format!("#!/bin/sh\necho run >> '{}'\n{body}\n", runs.display());
            std::fs::write(&path, text).unwrap();
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
            path
        };
        let claude = script("claude", format!("/bin/cat '{}'", answer.display()));
        let opencode = script(
            "opencode",
            format!(
                "i=0\nwhile [ ! -f '{}' ] && [ $i -lt 1000 ]; do /bin/sleep 0.01; i=$((i+1)); done\nexit 3",
                release.display()
            ),
        );
        let hub = Arc::new(Hub::new(None, None, quiet));
        let on = [ProviderId::Claude, ProviderId::Opencode];
        switch_on(&hub, &on);
        hub.patch(&patch(json!({"cliPaths": {
            "claude": claude, "opencode": opencode
        }})))
        .unwrap();
        refreshed_earlier(&hub, &on);
        let runner = Arc::clone(&hub);
        let timer = thread::spawn(move || runner.run());
        let wait = |done: &dyn Fn() -> bool| {
            let until = Instant::now() + Duration::from_secs(20);
            while !done() {
                assert!(Instant::now() < until, "timed out");
                thread::sleep(Duration::from_millis(10));
            }
        };
        wait(&|| hub.lock().poller.pending() == [ProviderId::Opencode]);
        hub.refresh();
        std::fs::write(&release, "").unwrap();
        wait(&|| {
            let inner = hub.lock();
            inner.poller.pending().is_empty() && !on.iter().any(|&p| inner.poller.is_running(p))
        });
        for name in ["claude", "opencode"] {
            let runs = std::fs::read_to_string(dir.join(format!("{name}.runs"))).unwrap();
            assert_eq!(runs.lines().count(), 1, "{name}");
        }
        hub.shutdown();
        timer.join().unwrap();
        let _ = std::fs::remove_dir_all(dir);
    }

    #[cfg(unix)]
    #[test]
    fn the_status_line_file_respects_the_last_reading_without_the_shared_cache() {
        use std::os::unix::fs::PermissionsExt;
        let dir = scratch("statusline-previous").dir().to_path_buf();
        std::fs::create_dir_all(&dir).unwrap();
        let now = now_ms();
        let ahead = (now / 1000 + 3600) * 1000;
        let answer = dir.join("answer.jsonl");
        std::fs::write(
            &answer,
            json!({"type": "system", "usage_report": {"rate_limits": {"limits": [
                {"kind": "session", "percent": 40, "resets_at": "2999-01-01T00:00:00Z"},
                {"kind": "weekly_all", "percent": 90, "resets_at": "2999-01-01T00:00:00Z"}
            ]}}})
            .to_string(),
        )
        .unwrap();
        let cli = dir.join("claude");
        let runs = dir.join("claude.runs");
        std::fs::write(
            &cli,
            format!(
                "#!/bin/sh\necho run >> '{}'\n/bin/cat '{}'\n",
                runs.display(),
                answer.display()
            ),
        )
        .unwrap();
        std::fs::set_permissions(&cli, std::fs::Permissions::from_mode(0o755)).unwrap();
        let file = dir.join(STATUS_LINE_FILE);
        let claude = ProviderId::Claude;
        let hub = Arc::new(Hub::new(None, None, quiet));
        switch_on(&hub, &[claude]);
        assert!(!hub.config().shared_usage_cache);
        let auto = |limits: Value, at: i64| {
            std::fs::write(
                &file,
                json!({"observedAt": at, "rate_limits": limits}).to_string(),
            )
            .unwrap();
            hub.running.fetch_add(1, Ordering::SeqCst);
            hub.spawn(
                Start {
                    provider: claude,
                    manual: false,
                    unlock: false,
                },
                BTreeMap::from([(claude, cli.clone())]),
                Some(file.clone()),
            );
            within("the query", || hub.running.load(Ordering::SeqCst) == 0);
            let snap = hub.snapshot(claude).unwrap();
            (
                std::fs::read_to_string(&runs)
                    .unwrap_or_default()
                    .lines()
                    .count(),
                snap.five_hour.map(|w| w.used_percent),
                snap.seven_day.map(|w| w.used_percent),
            )
        };
        let window = |used: u8| json!({"used_percentage": used, "resets_at": ahead});
        let mut manual = SnapshotDTO::ok(claude, now - SECOND);
        manual.five_hour = Some(UsageWindow::new(40.0, Some(ahead)));
        manual.seven_day = Some(UsageWindow::new(90.0, Some(ahead)));
        hub.store(manual, true);

        let both = json!({"five_hour": window(1), "seven_day": window(2)});
        assert_eq!(
            auto(both.clone(), now - 60 * SECOND),
            (1, Some(40.0), Some(90.0)),
            "older file"
        );
        assert_eq!(
            auto(json!({"five_hour": window(1)}), now_ms() + SECOND),
            (2, Some(40.0), Some(90.0)),
            "incomplete file"
        );
        assert_eq!(
            auto(both, now_ms() + SECOND),
            (2, Some(1.0), Some(2.0)),
            "newer complete file"
        );
        let _ = std::fs::remove_dir_all(dir);
    }
}
