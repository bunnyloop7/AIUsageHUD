use crate::model::{ProviderId, SnapshotDTO, Status, UsageWindow, WindowKind};
use crate::store::Store;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::io;

pub const PACE_FILE: &str = "pace.json";
const PACE_VERSION: u32 = 1;
const MINUTE: i64 = 60_000;
const HOUR: i64 = 60 * MINUTE;
const SEVEN_DAYS: i64 = 7 * 24 * HOUR;
const SAME_RESET: i64 = 10 * MINUTE;
const MIN_PERCENT: f64 = 10.0;
const MIN_ELAPSED: f64 = 0.05;
const MARGIN: f64 = 0.02;
const URGENT_SHARE: i64 = 10;
const BUCKETS: usize = 48;
const MAX_SAMPLES: usize = 336;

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

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Point {
    pub elapsed: f64,
    pub used: f64,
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
        WindowKind::SevenDay | WindowKind::ModelWeekly => Some(Recent {
            from: 12 * HOUR,
            to: 36 * HOUR,
            target: 24 * HOUR,
        }),
        WindowKind::FiveHour | WindowKind::Monthly | WindowKind::ExtraUsage => None,
    }
}

fn spacing(kind: WindowKind) -> Option<(i64, i64)> {
    match kind {
        WindowKind::FiveHour => Some((5 * MINUTE, 5 * HOUR)),
        WindowKind::SevenDay | WindowKind::ModelWeekly => Some((30 * MINUTE, SEVEN_DAYS)),
        WindowKind::Monthly => Some((6 * HOUR, 31 * 24 * HOUR)),
        WindowKind::ExtraUsage => None,
    }
}

fn in_period(kind: WindowKind, resets_at: i64, at: i64) -> bool {
    period(kind, resets_at)
        .is_some_and(|span| at >= resets_at - span - SAME_RESET && at < resets_at)
}

fn tenth(value: f64) -> f64 {
    (value * 10.0).round() / 10.0
}

pub fn delta_percent(percent: f64, expected: f64) -> f64 {
    tenth(percent - expected)
}

pub fn series(
    kind: WindowKind,
    observed_at: i64,
    percent: f64,
    resets_at: Option<i64>,
    samples: &[Sample],
) -> Vec<Point> {
    let Some((reset, span)) = resets_at.and_then(|r| Some((r, period(kind, r)?))) else {
        return Vec::new();
    };
    let start = reset - span;
    let current = Sample {
        at: observed_at,
        percent,
    };
    let mut buckets: BTreeMap<usize, Point> = BTreeMap::new();
    for s in samples.iter().chain([&current]) {
        if span <= 0
            || !s.percent.is_finite()
            || !(start..reset).contains(&s.at)
            || s.at > observed_at
        {
            continue;
        }
        let share = (s.at - start) as f64 / span as f64;
        buckets.insert(
            ((share * BUCKETS as f64) as usize).min(BUCKETS - 1),
            Point {
                elapsed: tenth(share * 100.0),
                used: tenth(s.percent.clamp(0.0, 100.0)),
            },
        );
    }
    if buckets.len() < 2 {
        return Vec::new();
    }
    buckets.into_values().collect()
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
        WindowKind::SevenDay | WindowKind::ModelWeekly => Some(SEVEN_DAYS),
        WindowKind::Monthly => month_before(resets_at).map(|start| resets_at - start),
        WindowKind::FiveHour | WindowKind::ExtraUsage => None,
    }
}

pub fn period(kind: WindowKind, resets_at: i64) -> Option<i64> {
    match kind {
        WindowKind::FiveHour => Some(5 * HOUR),
        _ => length(kind, resets_at),
    }
}

pub fn expected_percent(kind: WindowKind, observed_at: i64, resets_at: Option<i64>) -> Option<f64> {
    let reset = resets_at?;
    let span = period(kind, reset).filter(|&s| s > 0)?;
    let elapsed = observed_at - (reset - span);
    (elapsed > 0 && elapsed < span)
        .then(|| ((elapsed as f64 / span as f64) * 1000.0).round() / 10.0)
        .map(|p| p.clamp(0.0, 100.0))
}

pub fn urgent_at(kind: WindowKind, resets_at: i64, runs_out_at: i64) -> Option<i64> {
    length(kind, resets_at)
        .filter(|&l| l > 0)
        .map(|span| runs_out_at - span / URGENT_SHARE)
}

pub fn outlook(r: &Reading) -> (Outlook, Option<i64>) {
    if r.kind == WindowKind::FiveHour {
        return (Outlook::Unknown, None);
    }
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
        WindowKind::Monthly,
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
            let reset = t.resets_at;
            match kind_of(k).and_then(|kind| Some((kind, spacing(kind)?.1))) {
                Some((kind, keep)) => t
                    .samples
                    .retain(|s| s.at <= now && now - s.at <= keep && in_period(kind, reset, s.at)),
                None => t.samples.clear(),
            }
            t.samples
                .drain(..t.samples.len().saturating_sub(MAX_SAMPLES));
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
        if !w.used_percent.is_finite() || !in_period(kind, reset, at) {
            return false;
        }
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
                t.samples
                    .drain(..t.samples.len().saturating_sub(MAX_SAMPLES));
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
            ("", WindowKind::Monthly, &snap.monthly),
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

    fn week(percent: f64, elapsed: i64) -> (Outlook, Option<i64>) {
        outlook(&reading(
            WindowKind::SevenDay,
            percent,
            SEVEN_DAYS - elapsed,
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
        assert_eq!(week(9.99, 96 * HOUR).0, Outlook::Unknown);
        assert_eq!(week(10.0, 96 * HOUR).0, Outlook::Safe);
        let early = SEVEN_DAYS / 20;
        assert_eq!(week(50.0, early - 1).0, Outlook::Unknown);
        assert_eq!(week(50.0, early).0, Outlook::RunsOut);
        assert_eq!(week(100.0, HOUR), (Outlook::Exhausted, None));
        let mut no_reset = reading(WindowKind::SevenDay, 60.0, HOUR);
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
    fn the_five_hour_limit_never_guesses() {
        for percent in [5.0, 10.0, 50.0, 99.0, 100.0] {
            let five = reading(WindowKind::FiveHour, percent, HOUR);
            assert_eq!(outlook(&five), (Outlook::Unknown, None), "{percent}");
        }
        let mut no_reset = reading(WindowKind::FiveHour, 100.0, HOUR);
        no_reset.resets_at = None;
        assert_eq!(outlook(&no_reset), (Outlook::Unknown, None));
    }

    #[test]
    fn the_last_tenth_of_the_period_is_urgent() {
        let hit = T0 + 2 * HOUR;
        assert_eq!(urgent_at(WindowKind::FiveHour, T0 + 3 * HOUR, hit), None);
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
    fn the_even_pace_mark_follows_the_time_spent_in_the_period() {
        let five = WindowKind::FiveHour;
        assert_eq!(expected_percent(five, T0, Some(T0 + 4 * HOUR)), Some(20.0));
        assert_eq!(
            expected_percent(five, T0, Some(T0 + 5 * HOUR - MINUTE)),
            Some(0.3)
        );
        assert_eq!(
            expected_percent(WindowKind::SevenDay, T0, Some(T0 + SEVEN_DAYS / 4)),
            Some(75.0)
        );
        assert_eq!(
            expected_percent(WindowKind::ModelWeekly, T0, Some(T0 + 3 * 24 * HOUR)),
            Some(57.1)
        );
        let reset = utc(2026, 3, 31);
        let start = utc(2026, 2, 28);
        let half = start + (reset - start) / 2;
        assert_eq!(
            expected_percent(WindowKind::Monthly, half, Some(reset)),
            Some(50.0)
        );
        assert_eq!(expected_percent(five, T0, Some(T0 + 5 * HOUR)), None);
        assert_eq!(expected_percent(five, T0, Some(T0 + 6 * HOUR)), None);
        assert_eq!(expected_percent(five, T0, Some(T0)), None);
        assert_eq!(expected_percent(five, T0, Some(T0 - HOUR)), None);
        assert_eq!(expected_percent(five, T0, None), None);
        assert_eq!(
            expected_percent(WindowKind::ExtraUsage, T0, Some(T0 + HOUR)),
            None
        );
        assert_eq!(period(five, T0), Some(5 * HOUR));
        assert_eq!(period(WindowKind::ExtraUsage, T0), None);
    }

    #[test]
    fn runs_out_only_when_clearly_before_the_reset() {
        assert_eq!(
            week(50.0, 48 * HOUR),
            (Outlook::RunsOut, Some(T0 + 48 * HOUR))
        );
        let margin = SEVEN_DAYS / 50;
        let left = (SEVEN_DAYS + margin + 2) / 2;
        let edge = outlook(&reading(WindowKind::SevenDay, 50.0, left));
        assert_eq!(edge, (Outlook::RunsOut, Some(T0 + SEVEN_DAYS - left)));
        let left = (SEVEN_DAYS + margin - 2) / 2;
        let close = outlook(&reading(WindowKind::SevenDay, 50.0, left));
        assert_eq!(close, (Outlook::Safe, None));
    }

    #[test]
    fn recent_pace_wins_and_flat_pace_falls_back_to_the_average() {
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
        let five = Reading {
            kind: WindowKind::FiveHour,
            ..busy
        };
        assert_eq!(outlook(&five), (Outlook::Unknown, None));

        let flat = [Sample {
            at: T0 - 24 * HOUR,
            percent: 60.0,
        }];
        let steady = Reading {
            samples: &flat,
            ..reading(WindowKind::SevenDay, 60.0, 100 * HOUR)
        };
        assert_eq!(
            outlook(&steady),
            (Outlook::RunsOut, Some(T0 + 2 * 68 * HOUR / 3))
        );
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

    fn snap(at: i64, percent: f64, reset: i64) -> SnapshotDTO {
        let mut s = SnapshotDTO::ok(ProviderId::Codex, at);
        s.five_hour = Some(UsageWindow::new(percent, Some(at + HOUR)));
        s.seven_day = Some(UsageWindow::new(percent, Some(reset)));
        s.monthly = Some(UsageWindow::new(5.0, Some(reset)));
        s
    }

    fn weeks(p: &Pace, reset: i64) -> Vec<(i64, f64)> {
        p.samples(ProviderId::Codex, "", WindowKind::SevenDay, Some(reset))
            .iter()
            .map(|s| (s.at - T0, s.percent))
            .collect()
    }

    #[test]
    fn history_keeps_only_useful_fresh_samples() {
        let reset = T0 + 100 * HOUR;
        let mut p = Pace::default();
        assert!(p.record(&snap(T0, 10.0, reset), T0));
        assert!(p.record(&snap(T0 + 29 * MINUTE, 11.0, reset), T0 + 29 * MINUTE));
        assert_eq!(weeks(&p, reset), [(0, 10.0)]);
        assert!(p.record(&snap(T0 + 30 * MINUTE, 12.0, reset), T0 + 30 * MINUTE));
        let mut stale = snap(T0 + 40 * MINUTE, 50.0, reset);
        stale.stale = true;
        assert!(!p.record(&stale, T0 + 40 * MINUTE));
        let failed = SnapshotDTO::failed(ProviderId::Codex, true, Trouble::transient("x"));
        assert!(!p.record(&failed, T0 + 40 * MINUTE));
        let ahead = snap(T0 + 80 * MINUTE, 50.0, reset);
        assert!(!p.record(&ahead, T0 + 40 * MINUTE));
        assert_eq!(
            weeks(&p, reset + 5 * MINUTE),
            [(0, 10.0), (30 * MINUTE, 12.0)]
        );
        assert_eq!(weeks(&p, reset + 11 * MINUTE), []);
        assert_eq!(
            p.tracks.keys().collect::<Vec<_>>(),
            ["codex//fiveHour", "codex//monthly", "codex//sevenDay"]
        );

        assert!(p.record(&snap(T0 + 60 * MINUTE, 11.0, reset), T0 + 60 * MINUTE));
        assert_eq!(weeks(&p, reset), [(60 * MINUTE, 11.0)]);
        assert!(p.record(
            &snap(T0 + 90 * MINUTE, 20.0, reset + HOUR),
            T0 + 90 * MINUTE
        ));
        assert_eq!(weeks(&p, reset + HOUR), [(90 * MINUTE, 20.0)]);

        let late = T0 + 90 * MINUTE + 31 * DAY + 1;
        assert!(p.record(&SnapshotDTO::ok(ProviderId::Claude, late), late));
        assert_eq!(p, Pace::default());
        assert!(!p.record(&SnapshotDTO::ok(ProviderId::Claude, late), late));
    }

    const DAY: i64 = 24 * HOUR;

    fn only(kind: WindowKind, at: i64, percent: f64, reset: i64) -> SnapshotDTO {
        let mut s = SnapshotDTO::ok(ProviderId::Codex, at);
        let w = Some(UsageWindow::new(percent, Some(reset)));
        match kind {
            WindowKind::FiveHour => s.five_hour = w,
            WindowKind::SevenDay => s.seven_day = w,
            WindowKind::ModelWeekly => s.model_weekly = w,
            WindowKind::ExtraUsage => s.extra_usage = w,
            WindowKind::Monthly => s.monthly = w,
        }
        s
    }

    fn filled(kind: WindowKind, from: i64, step: i64, count: i64, reset: i64) -> (Pace, usize) {
        let mut p = Pace::default();
        for i in 0..count {
            let at = from + i * step;
            p.record(&only(kind, at, 0.05 * i as f64, reset), at);
        }
        let kept = p.samples(ProviderId::Codex, "", kind, Some(reset)).len();
        (p, kept)
    }

    #[test]
    fn every_limit_with_a_period_keeps_a_bounded_history_of_its_cycle() {
        use WindowKind::{ExtraUsage, FiveHour, ModelWeekly, Monthly, SevenDay};
        assert_eq!(filled(FiveHour, T0, MINUTE, 300, T0 + 5 * HOUR).1, 60);
        for kind in [SevenDay, ModelWeekly] {
            assert_eq!(filled(kind, T0, 10 * MINUTE, 6 * 144, T0 + 7 * DAY).1, 288);
        }
        let (from, reset) = (utc(2027, 1, 2), utc(2027, 2, 1));
        assert_eq!(filled(Monthly, from, HOUR, 240, reset).1, 40);
        assert_eq!(filled(ExtraUsage, T0, HOUR, 10, T0 + 7 * DAY).1, 0);
        for (kind, reset) in [
            (FiveHour, T0 + 6 * HOUR),
            (SevenDay, T0 + 8 * DAY),
            (FiveHour, T0 - HOUR),
        ] {
            assert_eq!(filled(kind, T0, HOUR, 1, reset).1, 0, "{kind:?} {reset}");
        }

        let reset = T0 + 7 * DAY;
        let crowd: Vec<String> = (0..1_000)
            .map(|i| {
                format!(
                    r#"{{"at": {}, "percent": {}}}"#,
                    T0 + i * MINUTE,
                    i as f64 / 100.0
                )
            })
            .collect();
        let store = scratch("pace-cap");
        let text = format!(
            r#"{{"version": 1, "tracks": {{"codex//sevenDay": {{"resetsAt": {reset}, "samples": [{}]}}}}}}"#,
            crowd.join(",")
        );
        store.write(PACE_FILE, text.as_bytes()).unwrap();
        let loaded = Pace::load(&store, T0 + 1_000 * MINUTE);
        let kept = loaded.samples(ProviderId::Codex, "", SevenDay, Some(reset));
        assert_eq!((kept.len(), kept[0].at), (336, T0 + 664 * MINUTE));
        remove(&store);
    }

    #[test]
    fn the_trend_is_made_of_real_readings_in_bounded_time_buckets() {
        let kind = WindowKind::SevenDay;
        let reset = Some(T0 + 100 * HOUR);
        let start = T0 + 100 * HOUR - SEVEN_DAYS;
        let at = |at, percent| Sample { at, percent };
        let samples = [
            at(start - HOUR, 1.0),
            at(start + HOUR, 5.0),
            at(start + 2 * HOUR, 8.0),
            at(T0 - 10 * HOUR, 20.0),
            at(T0 + HOUR, 99.0),
        ];
        let got: Vec<_> = series(kind, T0, 30.0, reset, &samples)
            .iter()
            .map(|p| (p.elapsed, p.used))
            .collect();
        assert_eq!(got, [(1.2, 8.0), (34.5, 20.0), (40.5, 30.0)]);

        assert!(series(kind, T0, 30.0, reset, &[]).is_empty());
        assert!(series(kind, T0, 30.0, reset, &[at(T0 - MINUTE, 29.0)]).is_empty());
        assert!(series(kind, T0, 30.0, None, &samples).is_empty());
        assert!(series(WindowKind::ExtraUsage, T0, 30.0, reset, &samples).is_empty());
        assert!(series(kind, T0 + 101 * HOUR, 30.0, reset, &[]).is_empty());

        let many: Vec<Sample> = (0..2_000)
            .map(|i| at(start + i * 5 * MINUTE, i as f64 / 100.0))
            .collect();
        let dense = series(kind, T0, 30.0, reset, &many);
        assert!((2..=BUCKETS).contains(&dense.len()), "{}", dense.len());
        assert!(dense.windows(2).all(|p| p[0].elapsed < p[1].elapsed));
        assert_eq!(dense.last().map(|p| p.used), Some(30.0));
    }

    #[test]
    fn a_longer_history_does_not_change_the_weekly_guess() {
        let reset = T0 + 100 * HOUR;
        let history = [(60, 1.0), (50, 2.0), (30, 20.0), (23, 40.0), (13, 45.0)];
        let guess = |p: &Pace| {
            outlook(&Reading {
                kind: WindowKind::SevenDay,
                percent: 60.0,
                observed_at: T0,
                resets_at: Some(reset),
                samples: p.samples(ProviderId::Codex, "", WindowKind::SevenDay, Some(reset)),
                warn_at: 75.0,
            })
        };
        let build = |longest: i64| {
            let mut p = Pace::default();
            for (ago, percent) in history.into_iter().filter(|h| h.0 <= longest) {
                let at = T0 - ago * HOUR;
                p.record(&only(WindowKind::SevenDay, at, percent, reset), at);
            }
            p
        };
        assert_eq!(guess(&build(60)), guess(&build(36)));
        assert_eq!(guess(&build(60)).0, Outlook::RunsOut);
    }

    #[test]
    fn groups_are_kept_apart_and_windows_without_a_reset_are_dropped() {
        let reset = T0 + 100 * HOUR;
        let mut ag = SnapshotDTO::ok(ProviderId::Antigravity, T0);
        ag.slots = vec![
            Slot {
                group: "Gemini Models".into(),
                five_hour: Some(UsageWindow::new(30.0, Some(T0 + HOUR))),
                seven_day: Some(UsageWindow::new(30.0, Some(reset))),
            },
            Slot {
                group: "Claude and GPT models".into(),
                five_hour: Some(UsageWindow::new(70.0, Some(T0 + HOUR))),
                seven_day: Some(UsageWindow::new(70.0, Some(reset))),
            },
            Slot {
                group: "other".into(),
                five_hour: None,
                seven_day: Some(UsageWindow::new(50.0, None)),
            },
        ];
        let mut p = Pace::default();
        assert!(p.record(&ag, T0));
        let get = |g: &str| {
            p.samples(
                ProviderId::Antigravity,
                g,
                WindowKind::SevenDay,
                Some(reset),
            )
            .iter()
            .map(|s| s.percent)
            .collect::<Vec<_>>()
        };
        assert_eq!(get("Gemini Models"), [30.0]);
        assert_eq!(get("Claude and GPT models"), [70.0]);
        assert!(get("other").is_empty());
        let five = |g: &str| {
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
        assert_eq!(five("Gemini Models"), [30.0]);
        assert_eq!(five("Claude and GPT models"), [70.0]);
        assert_eq!(p.tracks.len(), 4);
    }

    #[test]
    fn history_survives_a_restart_and_starts_over_when_broken() {
        let store = scratch("pace");
        let reset = T0 + 100 * HOUR;
        let mut p = Pace::default();
        p.record(&snap(T0, 10.0, reset), T0);
        p.record(&snap(T0 + 30 * MINUTE, 15.0, reset), T0 + 30 * MINUTE);
        p.save(&store).unwrap();
        assert_eq!(Pace::load(&store, T0 + 31 * MINUTE), p);
        assert_eq!(weeks(&Pace::load(&store, T0 + MINUTE), reset), [(0, 10.0)]);
        assert_eq!(
            weeks(&Pace::load(&store, T0 + 37 * HOUR), reset),
            [(0, 10.0), (30 * MINUTE, 15.0)]
        );
        assert_eq!(Pace::load(&store, T0 + 32 * DAY), Pace::default());

        store.write(PACE_FILE, b"{ broken").unwrap();
        assert_eq!(Pace::load(&store, T0), Pace::default());
        store
            .write(PACE_FILE, br#"{"version": 9, "tracks": {}}"#)
            .unwrap();
        assert_eq!(Pace::load(&store, T0), Pace::default());
        let track =
            format!(r#"{{"resetsAt": {reset}, "samples": [{{"at": {T0}, "percent": 1}}]}}"#);
        let unknown = format!(
            r#"{{"version": 1, "tracks": {{"codex//fiveHour": {track}, "codex//extraUsage": {track}}}}}"#
        );
        store.write(PACE_FILE, unknown.as_bytes()).unwrap();
        assert_eq!(Pace::load(&store, T0), Pace::default());
        remove(&store);
    }
}
