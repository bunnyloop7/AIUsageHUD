use crate::model::{ProviderId, SnapshotDTO, Status, UsageWindow, WindowKind};
use crate::store::Store;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::io;

pub const PACE_FILE: &str = "pace.json";
const PACE_VERSION: u32 = 1;
const MINUTE: i64 = 60_000;
const HOUR: i64 = 60 * MINUTE;
const FIVE_HOURS: i64 = 5 * HOUR;
const SEVEN_DAYS: i64 = 7 * 24 * HOUR;
const SAME_RESET: i64 = 10 * MINUTE;
const MIN_PERCENT: f64 = 10.0;
const MIN_ELAPSED: f64 = 0.05;
const MARGIN: f64 = 0.02;
const URGENT_SHARE: i64 = 10;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Outlook {
    #[default]
    Unknown,
    Safe,
    RunsOut,
    Exhausted,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Sample {
    pub at: i64,
    pub percent: f64,
}

#[derive(Clone, Copy, Debug)]
pub struct Reading<'a> {
    pub kind: WindowKind,
    pub percent: f64,
    pub observed_at: i64,
    pub resets_at: Option<i64>,
    pub samples: &'a [Sample],
    pub warn_at: f64,
}

struct Recent {
    from: i64,
    to: i64,
    target: i64,
}

fn recent(kind: WindowKind) -> Option<Recent> {
    match kind {
        WindowKind::FiveHour => Some(Recent {
            from: 15 * MINUTE,
            to: 2 * HOUR,
            target: HOUR,
        }),
        WindowKind::SevenDay | WindowKind::ModelWeekly => Some(Recent {
            from: 12 * HOUR,
            to: 36 * HOUR,
            target: 24 * HOUR,
        }),
        WindowKind::Monthly | WindowKind::ExtraUsage => None,
    }
}

fn spacing(kind: WindowKind) -> Option<(i64, i64)> {
    match kind {
        WindowKind::FiveHour => Some((3 * MINUTE, 2 * HOUR)),
        WindowKind::SevenDay | WindowKind::ModelWeekly => Some((30 * MINUTE, 36 * HOUR)),
        WindowKind::Monthly | WindowKind::ExtraUsage => None,
    }
}

pub fn month_before(ms: i64) -> Option<i64> {
    jiff::Timestamp::from_millisecond(ms)
        .ok()?
        .to_zoned_datetime(jiff::tz::TimeZone::UTC)
        .checked_sub(jiff::Span::new().months(1))
        .ok()
        .map(|z| z.timestamp().as_millisecond())
}

fn length(kind: WindowKind, resets_at: i64) -> Option<i64> {
    match kind {
        WindowKind::FiveHour => Some(FIVE_HOURS),
        WindowKind::SevenDay | WindowKind::ModelWeekly => Some(SEVEN_DAYS),
        WindowKind::Monthly => month_before(resets_at).map(|start| resets_at - start),
        WindowKind::ExtraUsage => None,
    }
}

pub fn urgent_at(kind: WindowKind, resets_at: i64, runs_out_at: i64) -> Option<i64> {
    length(kind, resets_at)
        .filter(|&l| l > 0)
        .map(|span| runs_out_at - span / URGENT_SHARE)
}

pub fn outlook(r: &Reading) -> (Outlook, Option<i64>) {
    if r.percent >= 100.0 {
        return (Outlook::Exhausted, None);
    }
    let Some(reset) = r.resets_at else {
        return (Outlook::Unknown, None);
    };
    let Some(span) = length(r.kind, reset).filter(|&l| l > 0) else {
        return (Outlook::Unknown, None);
    };
    let elapsed = r.observed_at - (reset - span);
    if r.percent < MIN_PERCENT || (elapsed as f64) < span as f64 * MIN_ELAPSED || elapsed > span {
        return (Outlook::Unknown, None);
    }
    let average = r.percent / elapsed as f64;
    let recent = recent(r.kind).and_then(|w| {
        r.samples
            .iter()
            .filter(|s| (w.from..=w.to).contains(&(r.observed_at - s.at)))
            .min_by_key(|s| (r.observed_at - s.at - w.target).abs())
            .map(|s| (r.percent - s.percent) / (r.observed_at - s.at) as f64)
    });
    let rate = recent.filter(|&v| v > 0.0).unwrap_or(average);
    if rate <= 0.0 || !rate.is_finite() {
        let verdict = if r.percent >= r.warn_at {
            Outlook::Unknown
        } else {
            Outlook::Safe
        };
        return (verdict, None);
    }
    let hit = r.observed_at as f64 + (100.0 - r.percent) / rate;
    if reset as f64 - hit >= span as f64 * MARGIN {
        (Outlook::RunsOut, Some(hit.round() as i64))
    } else {
        (Outlook::Safe, None)
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Track {
    resets_at: i64,
    samples: Vec<Sample>,
}

#[derive(Serialize, Deserialize)]
struct PaceFile {
    version: u32,
    tracks: BTreeMap<String, Track>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Pace {
    tracks: BTreeMap<String, Track>,
}

fn kind_key(kind: WindowKind) -> &'static str {
    match kind {
        WindowKind::FiveHour => "fiveHour",
        WindowKind::SevenDay => "sevenDay",
        WindowKind::ModelWeekly => "modelWeekly",
        WindowKind::ExtraUsage => "extraUsage",
        WindowKind::Monthly => "monthly",
    }
}

fn key(provider: ProviderId, group: &str, kind: WindowKind) -> String {
    format!("{}/{group}/{}", provider.as_str(), kind_key(kind))
}

fn kind_of(key: &str) -> Option<WindowKind> {
    [
        WindowKind::FiveHour,
        WindowKind::SevenDay,
        WindowKind::ModelWeekly,
    ]
    .into_iter()
    .find(|&k| key.ends_with(&format!("/{}", kind_key(k))))
}

fn same_reset(a: i64, b: i64) -> bool {
    (a - b).abs() <= SAME_RESET
}

impl Pace {
    pub fn load(store: &Store, now: i64) -> Pace {
        let mut pace = Pace {
            tracks: store
                .read(PACE_FILE)
                .ok()
                .flatten()
                .and_then(|text| serde_json::from_str::<PaceFile>(&text).ok())
                .filter(|f| f.version == PACE_VERSION)
                .map(|f| f.tracks)
                .unwrap_or_default(),
        };
        pace.prune(now);
        pace
    }

    pub fn save(&self, store: &Store) -> io::Result<()> {
        store.write(PACE_FILE, self.to_json().as_bytes())
    }

    pub fn to_json(&self) -> String {
        serde_json::to_string(&PaceFile {
            version: PACE_VERSION,
            tracks: self.tracks.clone(),
        })
        .unwrap_or_default()
    }

    pub fn samples(
        &self,
        provider: ProviderId,
        group: &str,
        kind: WindowKind,
        resets_at: Option<i64>,
    ) -> &[Sample] {
        match (self.tracks.get(&key(provider, group, kind)), resets_at) {
            (Some(t), Some(r)) if same_reset(t.resets_at, r) => &t.samples,
            _ => &[],
        }
    }

    fn prune(&mut self, now: i64) -> bool {
        let mut changed = false;
        self.tracks.retain(|k, t| {
            let before = t.samples.len();
            match kind_of(k).and_then(spacing) {
                Some((_, keep)) => t.samples.retain(|s| s.at <= now && now - s.at <= keep),
                None => t.samples.clear(),
            }
            changed |= t.samples.len() != before;
            !t.samples.is_empty()
        });
        changed
    }

    fn add(&mut self, key: String, kind: WindowKind, w: &UsageWindow, at: i64) -> bool {
        let Some((gap, _)) = spacing(kind) else {
            return false;
        };
        let Some(reset) = w.resets_at else {
            return self.tracks.remove(&key).is_some();
        };
        let sample = Sample {
            at,
            percent: w.used_percent,
        };
        match self.tracks.get_mut(&key) {
            Some(t)
                if same_reset(t.resets_at, reset)
                    && t.samples
                        .last()
                        .is_some_and(|l| sample.percent >= l.percent) =>
            {
                if t.samples.last().is_some_and(|l| at - l.at < gap) {
                    return false;
                }
                t.resets_at = reset;
                t.samples.push(sample);
            }
            _ => {
                self.tracks.insert(
                    key,
                    Track {
                        resets_at: reset,
                        samples: vec![sample],
                    },
                );
            }
        }
        true
    }

    pub fn record(&mut self, snap: &SnapshotDTO, now: i64) -> bool {
        let mut changed = self.prune(now);
        let Some(at) = snap
            .observed_at
            .filter(|&at| snap.status == Status::Ok && !snap.stale && at <= now)
        else {
            return changed;
        };
        let top = [
            ("", WindowKind::FiveHour, &snap.five_hour),
            ("", WindowKind::SevenDay, &snap.seven_day),
            ("", WindowKind::ModelWeekly, &snap.model_weekly),
        ];
        let slots = snap.slots.iter().flat_map(|s| {
            [
                (s.group.as_str(), WindowKind::FiveHour, &s.five_hour),
                (s.group.as_str(), WindowKind::SevenDay, &s.seven_day),
            ]
        });
        for (group, kind, w) in top.into_iter().chain(slots) {
            if let Some(w) = w {
                changed |= self.add(key(snap.provider, group, kind), kind, w, at);
            }
        }
        changed
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Slot, Trouble};
    use crate::store::tests::{remove, scratch};

    const T0: i64 = 1_800_000_000_000;

    fn reading(kind: WindowKind, percent: f64, left: i64) -> Reading<'static> {
        Reading {
            kind,
            percent,
            observed_at: T0,
            resets_at: Some(T0 + left),
            samples: &[],
            warn_at: 75.0,
        }
    }

    fn five(percent: f64, elapsed: i64) -> (Outlook, Option<i64>) {
        outlook(&reading(
            WindowKind::FiveHour,
            percent,
            FIVE_HOURS - elapsed,
        ))
    }

    fn utc(y: i16, m: i8, d: i8) -> i64 {
        jiff::civil::date(y, m, d)
            .at(12, 0, 0, 0)
            .to_zoned_datetime(jiff::tz::TimeZone::UTC)
            .unwrap()
            .timestamp()
            .as_millisecond()
    }

    #[test]
    fn thresholds_for_making_a_guess() {
        assert_eq!(five(9.99, 4 * HOUR).0, Outlook::Unknown);
        assert_eq!(five(10.0, 4 * HOUR).0, Outlook::Safe);
        assert_eq!(five(50.0, 15 * MINUTE - 1).0, Outlook::Unknown);
        assert_eq!(five(50.0, 15 * MINUTE).0, Outlook::RunsOut);
        assert_eq!(five(100.0, HOUR), (Outlook::Exhausted, None));
        let mut no_reset = reading(WindowKind::FiveHour, 60.0, HOUR);
        no_reset.resets_at = None;
        assert_eq!(outlook(&no_reset), (Outlook::Unknown, None));
        no_reset.percent = 100.0;
        assert_eq!(outlook(&no_reset).0, Outlook::Exhausted);
        let extra = reading(WindowKind::ExtraUsage, 99.0, HOUR);
        assert_eq!(outlook(&extra).0, Outlook::Unknown);
        let full = Reading {
            percent: 100.0,
            ..extra
        };
        assert_eq!(outlook(&full).0, Outlook::Exhausted);
    }

    #[test]
    fn the_last_tenth_of_the_period_is_urgent() {
        let hit = T0 + 2 * HOUR;
        assert_eq!(
            urgent_at(WindowKind::FiveHour, T0 + 3 * HOUR, hit),
            Some(hit - 30 * MINUTE)
        );
        assert_eq!(
            urgent_at(WindowKind::SevenDay, T0 + 3 * HOUR, hit),
            Some(hit - 16 * HOUR - 48 * MINUTE)
        );
        assert_eq!(
            urgent_at(WindowKind::ModelWeekly, T0, hit),
            urgent_at(WindowKind::SevenDay, T0, hit)
        );
        let reset = utc(2026, 3, 31);
        assert_eq!(
            urgent_at(WindowKind::Monthly, reset, reset),
            Some(reset - (reset - utc(2026, 2, 28)) / 10)
        );
        assert_eq!(urgent_at(WindowKind::ExtraUsage, reset, hit), None);
    }

    #[test]
    fn runs_out_only_when_clearly_before_the_reset() {
        assert_eq!(
            five(50.0, 2 * HOUR),
            (Outlook::RunsOut, Some(T0 + 2 * HOUR))
        );
        let margin = FIVE_HOURS / 50;
        let left = (FIVE_HOURS + margin + 2) / 2;
        let edge = outlook(&reading(WindowKind::FiveHour, 50.0, left));
        assert_eq!(edge, (Outlook::RunsOut, Some(T0 + FIVE_HOURS - left)));
        let left = (FIVE_HOURS + margin - 2) / 2;
        let close = outlook(&reading(WindowKind::FiveHour, 50.0, left));
        assert_eq!(close, (Outlook::Safe, None));
    }

    #[test]
    fn recent_pace_wins_and_flat_pace_falls_back_to_the_average() {
        let base = reading(WindowKind::FiveHour, 40.0, 3 * HOUR);
        assert_eq!(outlook(&base), (Outlook::Safe, None));
        let quick = [
            Sample {
                at: T0 - 3 * HOUR,
                percent: 0.0,
            },
            Sample {
                at: T0 - 75 * MINUTE,
                percent: 10.0,
            },
            Sample {
                at: T0 - 50 * MINUTE,
                percent: 20.0,
            },
            Sample {
                at: T0 - 10 * MINUTE,
                percent: 39.0,
            },
        ];
        let rate = 20.0 / (50 * MINUTE) as f64;
        let hit = (T0 as f64 + 60.0 / rate).round() as i64;
        let fast = Reading {
            samples: &quick,
            ..base
        };
        assert_eq!(outlook(&fast), (Outlook::RunsOut, Some(hit)));
        let flat = [Sample {
            at: T0 - HOUR,
            percent: 60.0,
        }];
        let steady = Reading {
            samples: &flat,
            ..reading(WindowKind::FiveHour, 60.0, 150 * MINUTE)
        };
        assert_eq!(
            outlook(&steady),
            (Outlook::RunsOut, Some(T0 + 100 * MINUTE))
        );

        let week = reading(WindowKind::SevenDay, 30.0, 4 * 24 * HOUR);
        assert_eq!(outlook(&week).0, Outlook::Safe);
        let overnight = [
            Sample {
                at: T0 - 40 * HOUR,
                percent: 0.0,
            },
            Sample {
                at: T0 - 30 * HOUR,
                percent: 5.0,
            },
            Sample {
                at: T0 - 6 * HOUR,
                percent: 29.0,
            },
        ];
        let busy = Reading {
            samples: &overnight,
            ..week
        };
        let rate = 25.0 / (30 * HOUR) as f64;
        let hit = (T0 as f64 + 70.0 / rate).round() as i64;
        assert_eq!(outlook(&busy), (Outlook::RunsOut, Some(hit)));
        let model = Reading {
            kind: WindowKind::ModelWeekly,
            ..busy
        };
        assert_eq!(outlook(&model), (Outlook::RunsOut, Some(hit)));
    }

    #[test]
    fn monthly_periods_follow_the_utc_calendar() {
        assert_eq!(month_before(utc(2026, 3, 31)), Some(utc(2026, 2, 28)));
        assert_eq!(month_before(utc(2028, 3, 31)), Some(utc(2028, 2, 29)));
        assert_eq!(month_before(utc(2026, 1, 15)), Some(utc(2025, 12, 15)));
        let reset = utc(2026, 3, 31);
        let start = utc(2026, 2, 28);
        let span = reset - start;
        let at = |frac: f64| start + (span as f64 * frac) as i64;
        let r = |percent, observed_at| Reading {
            kind: WindowKind::Monthly,
            percent,
            observed_at,
            resets_at: Some(reset),
            samples: &[],
            warn_at: 75.0,
        };
        assert_eq!(outlook(&r(60.0, at(0.04))).0, Outlook::Unknown);
        let (o, hit) = outlook(&r(60.0, at(0.5)));
        assert_eq!(o, Outlook::RunsOut);
        assert!((hit.unwrap() - at(5.0 / 6.0)).abs() < 1_000);
        assert_eq!(outlook(&r(30.0, at(0.5))).0, Outlook::Safe);
    }

    fn snap(at: i64, five: f64, reset: i64) -> SnapshotDTO {
        let mut s = SnapshotDTO::ok(ProviderId::Codex, at);
        s.five_hour = Some(UsageWindow::new(five, Some(reset)));
        s.seven_day = Some(UsageWindow::new(five / 2.0, Some(reset + SEVEN_DAYS)));
        s.monthly = Some(UsageWindow::new(5.0, Some(reset)));
        s
    }

    fn fives(p: &Pace, reset: i64) -> Vec<(i64, f64)> {
        p.samples(ProviderId::Codex, "", WindowKind::FiveHour, Some(reset))
            .iter()
            .map(|s| (s.at - T0, s.percent))
            .collect()
    }

    fn weeks(p: &Pace, reset: i64) -> usize {
        p.samples(ProviderId::Codex, "", WindowKind::SevenDay, Some(reset))
            .len()
    }

    #[test]
    fn history_keeps_only_useful_fresh_samples() {
        let reset = T0 + 4 * HOUR;
        let mut p = Pace::default();
        assert!(p.record(&snap(T0, 10.0, reset), T0));
        assert!(!p.record(&snap(T0 + 2 * MINUTE, 11.0, reset), T0 + 2 * MINUTE));
        assert!(p.record(&snap(T0 + 3 * MINUTE, 12.0, reset), T0 + 3 * MINUTE));
        let mut stale = snap(T0 + 10 * MINUTE, 50.0, reset);
        stale.stale = true;
        assert!(!p.record(&stale, T0 + 10 * MINUTE));
        let failed = SnapshotDTO::failed(ProviderId::Codex, true, Trouble::transient("x"));
        assert!(!p.record(&failed, T0 + 10 * MINUTE));
        let ahead = snap(T0 + 20 * MINUTE, 50.0, reset);
        assert!(!p.record(&ahead, T0 + 10 * MINUTE));
        assert_eq!(
            fives(&p, reset + 5 * MINUTE),
            [(0, 10.0), (3 * MINUTE, 12.0)]
        );
        assert_eq!(fives(&p, reset + 11 * MINUTE), []);
        let monthly = p.samples(ProviderId::Codex, "", WindowKind::Monthly, Some(reset));
        assert!(monthly.is_empty());
        assert_eq!(weeks(&p, reset + SEVEN_DAYS), 1);

        assert!(p.record(&snap(T0 + 40 * MINUTE, 11.0, reset), T0 + 40 * MINUTE));
        assert_eq!(fives(&p, reset), [(40 * MINUTE, 11.0)]);
        assert_eq!(weeks(&p, reset + SEVEN_DAYS), 2);
        assert!(p.record(
            &snap(T0 + 50 * MINUTE, 20.0, reset + HOUR),
            T0 + 50 * MINUTE
        ));
        assert_eq!(fives(&p, reset + HOUR), [(50 * MINUTE, 20.0)]);

        let late = T0 + 50 * MINUTE + 2 * HOUR + 1;
        assert!(p.record(&SnapshotDTO::ok(ProviderId::Claude, late), late));
        assert_eq!(fives(&p, reset + HOUR), []);
        assert_eq!(weeks(&p, reset + HOUR + SEVEN_DAYS), 1);
        assert!(!p.record(&SnapshotDTO::ok(ProviderId::Claude, late), late));
    }

    #[test]
    fn groups_are_kept_apart_and_windows_without_a_reset_are_dropped() {
        let mut ag = SnapshotDTO::ok(ProviderId::Antigravity, T0);
        ag.slots = vec![
            Slot {
                group: "Gemini Models".into(),
                five_hour: Some(UsageWindow::new(30.0, Some(T0 + HOUR))),
                seven_day: None,
            },
            Slot {
                group: "Claude and GPT models".into(),
                five_hour: Some(UsageWindow::new(70.0, Some(T0 + HOUR))),
                seven_day: Some(UsageWindow::new(70.0, None)),
            },
        ];
        let mut p = Pace::default();
        assert!(p.record(&ag, T0));
        let get = |g: &str| {
            p.samples(
                ProviderId::Antigravity,
                g,
                WindowKind::FiveHour,
                Some(T0 + HOUR),
            )
            .iter()
            .map(|s| s.percent)
            .collect::<Vec<_>>()
        };
        assert_eq!(get("Gemini Models"), [30.0]);
        assert_eq!(get("Claude and GPT models"), [70.0]);
        assert!(get("other").is_empty());
        assert_eq!(p.tracks.len(), 2);
    }

    #[test]
    fn history_survives_a_restart_and_starts_over_when_broken() {
        let store = scratch("pace");
        let reset = T0 + 4 * HOUR;
        let mut p = Pace::default();
        p.record(&snap(T0, 10.0, reset), T0);
        p.record(&snap(T0 + 5 * MINUTE, 15.0, reset), T0 + 5 * MINUTE);
        p.save(&store).unwrap();
        assert_eq!(Pace::load(&store, T0 + 6 * MINUTE), p);
        assert_eq!(fives(&Pace::load(&store, T0 + MINUTE), reset), [(0, 10.0)]);
        assert_eq!(Pace::load(&store, T0 + 37 * HOUR), Pace::default());

        store.write(PACE_FILE, b"{ broken").unwrap();
        assert_eq!(Pace::load(&store, T0), Pace::default());
        store
            .write(PACE_FILE, br#"{"version": 9, "tracks": {}}"#)
            .unwrap();
        assert_eq!(Pace::load(&store, T0), Pace::default());
        let unknown = format!(
            r#"{{"version": 1, "tracks": {{"codex//monthly": {{"resetsAt": {reset}, "samples": [{{"at": {T0}, "percent": 1}}]}}}}}}"#
        );
        store.write(PACE_FILE, unknown.as_bytes()).unwrap();
        assert_eq!(Pace::load(&store, T0), Pace::default());
        remove(&store);
    }
}
