use crate::config::{NotifyMode, QuietHours};
use crate::model::{ProviderId, SnapshotDTO, Status, UsageWindow, WindowKind};
use crate::store::Store;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;
use std::io;

pub const ALERTS_FILE: &str = "alerts.json";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AlertKind {
    Limit,
    Recovered,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Alert {
    pub provider: ProviderId,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub group: String,
    pub window: WindowKind,
    pub kind: AlertKind,
    pub percent: f64,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Observed {
    pub events: Vec<Alert>,
    pub changed: bool,
}

const VERSION: u64 = 1;
const RESET_FLOOR: f64 = 10.0;
const SAME_WINDOW: i64 = 10 * 60_000;
const MAX_AGE: i64 = 10 * 60_000;

fn same_window(a: i64, b: i64) -> bool {
    a.abs_diff(b) <= SAME_WINDOW as u64
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Episode {
    provider: ProviderId,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    group: String,
    window: WindowKind,
    high: bool,
    percent: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    resets_at: Option<i64>,
    at: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    unread: Option<AlertKind>,
}

impl Episode {
    fn rolled(&self, window: &UsageWindow, at: i64) -> bool {
        match (self.resets_at, window.resets_at) {
            (Some(old), Some(new)) if same_window(old, new) => false,
            (Some(old), _) if old <= at => true,
            (Some(old), Some(new)) => {
                new.saturating_sub(old) > SAME_WINDOW && window.used_percent < self.percent / 2.0
            }
            (Some(_), None) => false,
            (None, _) => window.used_percent < RESET_FLOOR,
        }
    }
}

#[derive(Serialize, Deserialize)]
struct AlertsFile {
    version: u64,
    episodes: Vec<Episode>,
}

#[derive(Debug, Default)]
pub struct Alerts {
    episodes: Vec<Episode>,
    seen: BTreeMap<ProviderId, i64>,
    frozen: bool,
}

type Reading = (String, WindowKind, UsageWindow);

fn readings(snap: &SnapshotDTO, now: i64) -> Vec<Reading> {
    let slotted = snap.provider == ProviderId::Antigravity && !snap.slots.is_empty();
    let windows: Vec<(&str, WindowKind, &Option<UsageWindow>)> = if slotted {
        snap.slots
            .iter()
            .flat_map(|s| {
                [
                    (s.group.as_str(), WindowKind::FiveHour, &s.five_hour),
                    (s.group.as_str(), WindowKind::SevenDay, &s.seven_day),
                ]
            })
            .collect()
    } else {
        vec![
            ("", WindowKind::FiveHour, &snap.five_hour),
            ("", WindowKind::SevenDay, &snap.seven_day),
            ("", WindowKind::ModelWeekly, &snap.model_weekly),
            ("", WindowKind::ExtraUsage, &snap.extra_usage),
            ("", WindowKind::Monthly, &snap.monthly),
        ]
    };
    windows
        .into_iter()
        .filter_map(|(group, kind, w)| {
            let w = w.as_ref().filter(|w| w.used_percent.is_finite())?;
            if w.source_expired || w.resets_at.is_some_and(|r| r > 0 && r <= now) {
                return None;
            }
            Some((group.to_string(), kind, w.clone().normalized(now)))
        })
        .collect()
}

fn still_blocked(readings: &[Reading], group: &str, kind: WindowKind) -> bool {
    readings.iter().any(|(g, k, w)| {
        g == group
            && *k != kind
            && matches!(
                k,
                WindowKind::FiveHour | WindowKind::SevenDay | WindowKind::Monthly
            )
            && w.used_percent >= 100.0
    })
}

impl Alerts {
    pub fn load(store: &Store) -> Alerts {
        let value = store
            .read(ALERTS_FILE)
            .ok()
            .map(|text| text.and_then(|t| serde_json::from_str::<Value>(&t).ok()));
        let Some(value) = value else {
            return Alerts {
                frozen: true,
                ..Alerts::default()
            };
        };
        let frozen = value
            .as_ref()
            .and_then(|v| v.get("version"))
            .and_then(Value::as_u64)
            .is_some_and(|v| v > VERSION);
        let episodes = value
            .and_then(|v| AlertsFile::deserialize(v).ok())
            .filter(|f| f.version == VERSION)
            .map(|f| f.episodes)
            .unwrap_or_default();
        Alerts {
            episodes,
            seen: BTreeMap::new(),
            frozen,
        }
    }

    pub fn observe(&mut self, fresh: &SnapshotDTO, crit_at: f64, now: i64) -> Observed {
        let mut out = Observed::default();
        if fresh.status != Status::Ok || fresh.stale {
            return out;
        }
        let at = fresh.observed_at.unwrap_or(now);
        if now.saturating_sub(at) > MAX_AGE {
            return out;
        }
        let provider = fresh.provider;
        let ahead = |t: i64| provider == ProviderId::Codex && t > now;
        if ahead(at)
            || self
                .seen
                .get(&provider)
                .is_some_and(|&seen| at <= seen && !ahead(seen))
        {
            return out;
        }
        self.seen.insert(provider, at);
        let kept = self.episodes.len();
        self.episodes
            .retain(|e| e.provider != provider || !ahead(e.at));
        out.changed = self.episodes.len() != kept;
        let readings = readings(fresh, at.max(now));
        for (group, window, w) in &readings {
            let used = w.used_percent;
            let high = used >= crit_at;
            let opened = Episode {
                provider,
                group: group.clone(),
                window: *window,
                high: true,
                percent: used,
                resets_at: w.resets_at,
                at,
                unread: Some(AlertKind::Limit),
            };
            let found = self
                .episodes
                .iter_mut()
                .find(|e| e.provider == provider && e.group == *group && e.window == *window);
            let kind = match found {
                Some(e) if at <= e.at => None,
                Some(e) if e.high && e.rolled(w, at) => {
                    out.changed = true;
                    if high {
                        *e = opened;
                        Some(AlertKind::Limit)
                    } else {
                        let blocked = still_blocked(&readings, group, *window);
                        *e = Episode {
                            high: false,
                            unread: (!blocked).then_some(AlertKind::Recovered),
                            ..opened
                        };
                        e.unread
                    }
                }
                Some(e) if e.high => {
                    if let Some(new) = w.resets_at
                        && e.resets_at.is_none_or(|old| !same_window(old, new))
                    {
                        e.resets_at = Some(new);
                        out.changed = true;
                    }
                    None
                }
                Some(e) if high => {
                    *e = opened;
                    out.changed = true;
                    Some(AlertKind::Limit)
                }
                None if high => {
                    self.episodes.push(opened);
                    out.changed = true;
                    Some(AlertKind::Limit)
                }
                _ => None,
            };
            if let Some(kind) = kind {
                out.events.push(Alert {
                    provider,
                    group: group.clone(),
                    window: *window,
                    kind,
                    percent: used,
                });
            }
        }
        out
    }

    pub fn kind_of(&self, provider: ProviderId) -> Option<AlertKind> {
        let mut unread = self
            .episodes
            .iter()
            .filter(|e| e.provider == provider)
            .filter_map(|e| e.unread);
        let first = unread.next()?;
        Some(
            if first == AlertKind::Limit || unread.any(|k| k == AlertKind::Limit) {
                AlertKind::Limit
            } else {
                first
            },
        )
    }

    pub fn acknowledge(&mut self, provider: Option<ProviderId>) -> bool {
        let mut changed = false;
        for e in &mut self.episodes {
            if provider.is_none_or(|p| p == e.provider) {
                changed |= e.unread.take().is_some();
            }
        }
        changed
    }

    pub fn save(&self, store: &Store) -> io::Result<()> {
        if self.frozen {
            return Ok(());
        }
        let file = AlertsFile {
            version: VERSION,
            episodes: self.episodes.clone(),
        };
        store.write(ALERTS_FILE, &serde_json::to_vec(&file)?)
    }
}

pub fn delivery(mode: NotifyMode, quiet: Option<QuietHours>, minute: u16) -> Option<bool> {
    if mode == NotifyMode::Off || quiet.is_some_and(|q| q.contains(minute)) {
        return None;
    }
    Some(mode == NotifyMode::WhenHidden)
}

pub fn local_minute(now: i64) -> u16 {
    let time = jiff::Timestamp::from_millisecond(now)
        .unwrap_or(jiff::Timestamp::UNIX_EPOCH)
        .to_zoned_datetime(jiff::tz::TimeZone::system());
    time.hour() as u16 * 60 + time.minute() as u16
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Slot, Trouble};
    use crate::store::tests::{remove, scratch};

    const MIN: i64 = 60_000;
    const HOUR: i64 = 60 * MIN;
    const T: i64 = 1_800_000_000_000;

    fn codex(at: i64, five: f64, reset: i64) -> SnapshotDTO {
        let mut s = SnapshotDTO::ok(ProviderId::Codex, at);
        s.five_hour = Some(UsageWindow::new(five, Some(reset)));
        s
    }

    fn feed(alerts: &mut Alerts, snap: SnapshotDTO) -> Vec<(AlertKind, WindowKind)> {
        let now = snap.observed_at.unwrap_or(T);
        alerts
            .observe(&snap, 90.0, now)
            .events
            .iter()
            .map(|a| (a.kind, a.window))
            .collect()
    }

    const LIMIT: (AlertKind, WindowKind) = (AlertKind::Limit, WindowKind::FiveHour);
    const BACK: (AlertKind, WindowKind) = (AlertKind::Recovered, WindowKind::FiveHour);

    #[test]
    fn reaching_the_critical_level_alerts_once_per_episode() {
        let mut a = Alerts::default();
        assert_eq!(feed(&mut a, codex(T, 89.9, T + HOUR)), []);
        assert_eq!(a.kind_of(ProviderId::Codex), None);
        assert_eq!(feed(&mut a, codex(T + MIN, 90.0, T + HOUR)), [LIMIT]);
        assert_eq!(a.kind_of(ProviderId::Codex), Some(AlertKind::Limit));
        for (i, p) in [95.0, 100.0, 85.0, 93.0].into_iter().enumerate() {
            let at = T + (2 + i as i64) * MIN;
            assert_eq!(feed(&mut a, codex(at, p, T + HOUR)), [], "{p}");
        }
    }

    #[test]
    fn a_confirmed_rollover_reports_recovery_once() {
        let mut a = Alerts::default();
        assert_eq!(feed(&mut a, codex(T, 95.0, T + HOUR)), [LIMIT]);
        assert_eq!(
            feed(&mut a, codex(T + HOUR + MIN, 3.0, T + 6 * HOUR)),
            [BACK]
        );
        assert_eq!(a.kind_of(ProviderId::Codex), Some(AlertKind::Recovered));
        assert_eq!(
            feed(&mut a, codex(T + HOUR + 2 * MIN, 4.0, T + 6 * HOUR)),
            []
        );
        assert_eq!(
            feed(&mut a, codex(T + HOUR + 3 * MIN, 92.0, T + 6 * HOUR)),
            [LIMIT]
        );
        assert_eq!(a.kind_of(ProviderId::Codex), Some(AlertKind::Limit));

        let mut early = Alerts::default();
        feed(&mut early, codex(T, 95.0, T + HOUR));
        assert_eq!(
            feed(&mut early, codex(T + 10 * MIN, 2.0, T + 5 * HOUR)),
            [BACK]
        );

        let mut cleared = Alerts::default();
        feed(&mut cleared, codex(T, 95.0, T + HOUR));
        let mut zeroed = codex(T + 2 * HOUR, 0.0, 0);
        zeroed.five_hour = Some(UsageWindow::new(0.0, None));
        assert_eq!(feed(&mut cleared, zeroed), [BACK]);
    }

    #[test]
    fn drops_that_are_not_rollovers_stay_in_the_episode() {
        let mut a = Alerts::default();
        feed(&mut a, codex(T, 95.0, T + 3 * HOUR));
        assert_eq!(feed(&mut a, codex(T + MIN, 40.0, T + 3 * HOUR)), []);
        assert_eq!(feed(&mut a, codex(T + 2 * MIN, 94.0, T + 3 * HOUR)), []);
        assert_eq!(
            feed(&mut a, codex(T + 20 * MIN, 89.0, T + 3 * HOUR + 20 * MIN)),
            []
        );
        assert_eq!(
            feed(&mut a, codex(T + 40 * MIN, 95.0, T + 3 * HOUR + 40 * MIN)),
            []
        );
    }

    #[test]
    fn a_new_window_that_is_already_high_is_a_new_episode() {
        let mut a = Alerts::default();
        feed(&mut a, codex(T, 95.0, T + HOUR));
        assert_eq!(
            feed(&mut a, codex(T + 2 * HOUR, 97.0, T + 7 * HOUR)),
            [LIMIT]
        );
        assert_eq!(
            feed(&mut a, codex(T + 2 * HOUR + MIN, 98.0, T + 7 * HOUR)),
            []
        );
    }

    #[test]
    fn stale_past_failed_and_duplicate_observations_are_ignored() {
        let mut a = Alerts::default();
        let mut stale = codex(T, 99.0, T + HOUR);
        stale.stale = true;
        assert_eq!(feed(&mut a, stale), []);
        let failed = SnapshotDTO::failed(ProviderId::Codex, true, Trouble::transient("x"));
        assert_eq!(feed(&mut a, failed), []);
        let mut nodata = codex(T, 99.0, T + HOUR);
        nodata.status = Status::NoData;
        assert_eq!(feed(&mut a, nodata), []);
        assert_eq!(a.observe(&codex(T, 99.0, T - MIN), 90.0, T).events, []);

        feed(&mut a, codex(T + 10 * MIN, 95.0, T + HOUR));
        let mut old = codex(T + 5 * MIN, 1.0, T + 6 * HOUR);
        assert_eq!(a.observe(&old, 90.0, T + 11 * MIN).events, []);
        old.observed_at = Some(T + 10 * MIN);
        assert_eq!(a.observe(&old, 90.0, T + 11 * MIN).events, []);
        assert_eq!(a.kind_of(ProviderId::Codex), Some(AlertKind::Limit));
    }

    #[test]
    fn a_passed_reset_time_is_not_a_recovery() {
        let mut a = Alerts::default();
        feed(&mut a, codex(T, 95.0, T + HOUR));
        assert_eq!(feed(&mut a, codex(T + 2 * HOUR, 3.0, T + HOUR)), []);
        assert_eq!(a.kind_of(ProviderId::Codex), Some(AlertKind::Limit));
        assert_eq!(
            feed(&mut a, codex(T + 2 * HOUR + MIN, 3.0, T + 7 * HOUR)),
            [BACK]
        );

        let mut unknown = Alerts::default();
        let mut open = codex(T, 95.0, 0);
        open.five_hour = Some(UsageWindow::new(95.0, None));
        assert_eq!(feed(&mut unknown, open), [LIMIT]);
        assert_eq!(feed(&mut unknown, codex(T + 2 * HOUR, 3.0, T + HOUR)), []);
        assert_eq!(unknown.kind_of(ProviderId::Codex), Some(AlertKind::Limit));

        let mut expired = Alerts::default();
        let past = codex(T, 95.0, T + MIN);
        assert_eq!(expired.observe(&past, 90.0, T + 5 * MIN).events, []);
        assert_eq!(expired.kind_of(ProviderId::Codex), None);
    }

    #[test]
    fn old_observations_neither_alert_nor_recover() {
        let mut a = Alerts::default();
        let old = codex(T, 95.0, T + 100 * HOUR);
        assert_eq!(a.observe(&old, 90.0, T + HOUR), Observed::default());
        assert_eq!(a.kind_of(ProviderId::Codex), None);
        let recent = codex(T + HOUR, 95.0, T + 2 * HOUR);
        assert_eq!(a.observe(&recent, 90.0, T + HOUR + 5 * MIN).events.len(), 1);

        let mut log = codex(T + 3 * HOUR, 0.0, 0);
        log.five_hour = Some(UsageWindow::new(0.0, None));
        assert_eq!(a.observe(&log, 90.0, T + 10 * HOUR), Observed::default());
        assert_eq!(a.kind_of(ProviderId::Codex), Some(AlertKind::Limit));
        log.observed_at = Some(T + 10 * HOUR);
        assert_eq!(feed(&mut a, log), [BACK]);
    }

    #[test]
    fn extreme_timestamps_do_not_overflow() {
        for bad in [i64::MIN, i64::MAX] {
            let store = scratch("alerts-extreme");
            let text = format!(
                r#"{{"version":1,"episodes":[{{"provider":"codex","window":"fiveHour","high":true,"percent":95.0,"resetsAt":{bad},"at":{bad}}}]}}"#
            );
            store.write(ALERTS_FILE, text.as_bytes()).unwrap();
            let mut a = Alerts::load(&store);
            feed(&mut a, codex(T, 95.0, T + HOUR));
            feed(&mut a, codex(T + MIN, 3.0, T + HOUR));
            remove(&store);
        }
        let mut a = Alerts::default();
        let snap = codex(i64::MIN, 95.0, T + HOUR);
        assert_eq!(a.observe(&snap, 90.0, T), Observed::default());
    }

    #[test]
    fn restarts_and_threshold_changes_never_resend() {
        let store = scratch("alerts");
        let mut a = Alerts::load(&store);
        feed(&mut a, codex(T, 95.0, T + HOUR));
        a.save(&store).unwrap();
        let mut b = Alerts::load(&store);
        assert_eq!(b.kind_of(ProviderId::Codex), Some(AlertKind::Limit));
        assert_eq!(feed(&mut b, codex(T + 5 * MIN, 96.0, T + HOUR)), []);
        assert_eq!(
            b.observe(&codex(T + 6 * MIN, 96.0, T + HOUR), 99.0, T + 6 * MIN)
                .events,
            []
        );
        assert_eq!(
            b.observe(&codex(T + 7 * MIN, 96.0, T + HOUR), 50.0, T + 7 * MIN)
                .events,
            []
        );
        assert_eq!(feed(&mut b, codex(T + 2 * HOUR, 1.0, T + 6 * HOUR)), [BACK]);
        b.save(&store).unwrap();
        let mut c = Alerts::load(&store);
        assert_eq!(c.kind_of(ProviderId::Codex), Some(AlertKind::Recovered));
        assert_eq!(
            feed(&mut c, codex(T + 2 * HOUR + MIN, 1.0, T + 6 * HOUR)),
            []
        );
        assert!(c.acknowledge(Some(ProviderId::Codex)));
        assert!(!c.acknowledge(Some(ProviderId::Codex)));
        c.save(&store).unwrap();
        assert_eq!(Alerts::load(&store).kind_of(ProviderId::Codex), None);
        remove(&store);
    }

    #[test]
    fn dismissing_keeps_the_episode_closed_to_resends() {
        let mut a = Alerts::default();
        feed(&mut a, codex(T, 95.0, T + HOUR));
        assert!(a.acknowledge(None));
        assert_eq!(a.kind_of(ProviderId::Codex), None);
        assert_eq!(feed(&mut a, codex(T + MIN, 96.0, T + HOUR)), []);
        assert_eq!(a.kind_of(ProviderId::Codex), None);
    }

    #[test]
    fn unchanged_observations_do_not_ask_for_a_write() {
        let mut a = Alerts::default();
        assert!(!a.observe(&codex(T, 10.0, T + HOUR), 90.0, T).changed);
        assert!(
            a.observe(&codex(T + MIN, 91.0, T + HOUR), 90.0, T + MIN)
                .changed
        );
        assert!(
            !a.observe(&codex(T + 2 * MIN, 93.0, T + HOUR + MIN), 90.0, T + 2 * MIN)
                .changed
        );
    }

    #[test]
    fn a_recovered_short_limit_waits_while_a_longer_one_still_blocks() {
        let both = |at, five, five_reset, seven| {
            let mut s = codex(at, five, five_reset);
            let week = if at < T + 100 * HOUR { 100 } else { 268 };
            s.seven_day = Some(UsageWindow::new(seven, Some(T + week * HOUR)));
            s
        };
        let mut a = Alerts::default();
        assert_eq!(
            feed(&mut a, both(T, 95.0, T + HOUR, 100.0)),
            [LIMIT, (AlertKind::Limit, WindowKind::SevenDay)]
        );
        assert_eq!(
            feed(&mut a, both(T + 2 * HOUR, 0.0, T + 7 * HOUR, 100.0)),
            []
        );
        assert_eq!(
            feed(&mut a, both(T + 101 * HOUR, 0.0, T + 107 * HOUR, 0.0)),
            [(AlertKind::Recovered, WindowKind::SevenDay)]
        );
    }

    #[test]
    fn groups_are_tracked_apart_and_slots_replace_the_top_windows() {
        let ag = |at, gem: f64, other: f64, reset| {
            let slot = |group: &str, p| Slot {
                group: group.into(),
                five_hour: Some(UsageWindow::new(p, Some(reset))),
                seven_day: None,
            };
            let mut s = SnapshotDTO::ok(ProviderId::Antigravity, at);
            s.five_hour = Some(UsageWindow::new(99.0, Some(reset)));
            s.slots = vec![
                slot("Gemini Models", gem),
                slot("Claude and GPT models", other),
            ];
            s
        };
        let mut a = Alerts::default();
        let first = a.observe(&ag(T, 92.0, 10.0, T + HOUR), 90.0, T);
        assert_eq!(first.events.len(), 1);
        assert_eq!(first.events[0].group, "Gemini Models");
        let second = a.observe(&ag(T + MIN, 92.0, 91.0, T + HOUR), 90.0, T + MIN);
        assert_eq!(second.events.len(), 1);
        assert_eq!(second.events[0].group, "Claude and GPT models");
    }

    #[test]
    fn a_file_from_a_newer_version_is_left_alone() {
        let store = scratch("alerts-newer");
        let newer = br#"{"version":9,"episodes":"?"}"#;
        store.write(ALERTS_FILE, newer).unwrap();
        let mut a = Alerts::load(&store);
        assert_eq!(feed(&mut a, codex(T, 95.0, T + HOUR)), [LIMIT]);
        a.save(&store).unwrap();
        assert_eq!(store.read(ALERTS_FILE).unwrap().unwrap().as_bytes(), newer);
        store.write(ALERTS_FILE, b"{broken").unwrap();
        let mut b = Alerts::load(&store);
        feed(&mut b, codex(T, 95.0, T + HOUR));
        b.save(&store).unwrap();
        assert_eq!(
            Alerts::load(&store).kind_of(ProviderId::Codex),
            Some(AlertKind::Limit)
        );
        remove(&store);
    }

    #[test]
    fn a_codex_observation_from_the_future_is_not_recorded() {
        let mut a = Alerts::default();
        let ahead = codex(T + 1, 95.0, T + HOUR);
        assert_eq!(a.observe(&ahead, 90.0, T), Observed::default());
        assert_eq!(a.kind_of(ProviderId::Codex), None);
        assert_eq!(feed(&mut a, codex(T, 95.0, T + HOUR)), [LIMIT]);

        let mut claude = ahead.clone();
        claude.provider = ProviderId::Claude;
        assert_eq!(a.observe(&claude, 90.0, T).events.len(), 1);
    }

    #[test]
    fn a_saved_codex_episode_from_the_future_is_dropped_without_recovery() {
        let store = scratch("alerts-ahead");
        let saved = |provider: &str| {
            format!(
                r#"{{"provider":"{provider}","window":"fiveHour","high":true,"percent":95.0,"resetsAt":{},"at":{},"unread":"limit"}}"#,
                T + 5 * HOUR,
                T + 2 * HOUR
            )
        };
        let text = format!(
            r#"{{"version":1,"episodes":[{},{}]}}"#,
            saved("codex"),
            saved("claude")
        );
        store.write(ALERTS_FILE, text.as_bytes()).unwrap();

        let mut low = Alerts::load(&store);
        let seen = low.observe(&codex(T, 3.0, T + HOUR), 90.0, T);
        assert_eq!((seen.events.len(), seen.changed), (0, true));
        assert_eq!(low.kind_of(ProviderId::Codex), None);
        assert_eq!(low.kind_of(ProviderId::Claude), Some(AlertKind::Limit));
        low.save(&store).unwrap();
        let mut reloaded = Alerts::load(&store);
        assert_eq!(reloaded.kind_of(ProviderId::Codex), None);
        assert_eq!(
            feed(&mut reloaded, codex(T + 3 * HOUR, 3.0, T + 8 * HOUR)),
            []
        );

        store.write(ALERTS_FILE, text.as_bytes()).unwrap();
        let mut high = Alerts::load(&store);
        assert_eq!(feed(&mut high, codex(T, 95.0, T + HOUR)), [LIMIT]);
        assert_eq!(feed(&mut high, codex(T + MIN, 96.0, T + HOUR)), []);

        let mut claude = codex(T, 95.0, T + HOUR);
        claude.provider = ProviderId::Claude;
        assert_eq!(feed(&mut high, claude), []);
        remove(&store);
    }

    #[test]
    fn a_codex_time_seen_before_the_clock_moved_back_does_not_block() {
        let mut a = Alerts::default();
        assert_eq!(feed(&mut a, codex(T + HOUR, 10.0, T + 2 * HOUR)), []);
        assert_eq!(feed(&mut a, codex(T, 95.0, T + HOUR)), [LIMIT]);
        assert_eq!(feed(&mut a, codex(T, 95.0, T + HOUR)), []);
    }

    #[test]
    fn delivery_follows_the_mode_and_quiet_hours() {
        use NotifyMode::{Always, Off, WhenHidden};
        let night = Some(QuietHours {
            start: 22 * 60,
            end: 7 * 60,
        });
        let lunch = Some(QuietHours {
            start: 12 * 60,
            end: 13 * 60,
        });
        assert_eq!(delivery(Off, None, 600), None);
        assert_eq!(delivery(WhenHidden, None, 600), Some(true));
        assert_eq!(delivery(Always, None, 600), Some(false));
        for quiet in [22 * 60, 23 * 60 + 59, 0, 7 * 60 - 1] {
            assert_eq!(delivery(Always, night, quiet), None, "{quiet}");
        }
        for loud in [7 * 60, 12 * 60, 22 * 60 - 1] {
            assert_eq!(delivery(Always, night, loud), Some(false), "{loud}");
        }
        assert_eq!(delivery(Always, lunch, 12 * 60), None);
        assert_eq!(delivery(Always, lunch, 13 * 60), Some(false));
        assert_eq!(
            delivery(Always, Some(QuietHours { start: 60, end: 60 }), 60),
            Some(false)
        );
    }
}
