use crate::alerts::AlertKind;
use crate::headline::Headline;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ProviderId {
    Claude,
    Codex,
    Antigravity,
    Kiro,
    Opencode,
}

impl ProviderId {
    pub const ALL: [ProviderId; 5] = [
        ProviderId::Claude,
        ProviderId::Codex,
        ProviderId::Antigravity,
        ProviderId::Kiro,
        ProviderId::Opencode,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            ProviderId::Claude => "claude",
            ProviderId::Codex => "codex",
            ProviderId::Antigravity => "antigravity",
            ProviderId::Kiro => "kiro",
            ProviderId::Opencode => "opencode",
        }
    }

    pub fn index(self) -> usize {
        self as usize
    }

    pub fn parse(name: &str) -> Option<ProviderId> {
        ProviderId::ALL
            .into_iter()
            .find(|p| p.as_str().eq_ignore_ascii_case(name.trim()))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Status {
    Ok,
    Loading,
    Setup,
    NoData,
    Unsupported,
    Error,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TroubleSeverity {
    Transient,
    Auth,
    Setup,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Amount {
    pub used: f64,
    pub total: f64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UsageWindow {
    pub used_percent: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub resets_at: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub amount: Option<Amount>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reset_seen_at: Option<i64>,
    #[serde(skip)]
    pub source_expired: bool,
}

impl PartialEq for UsageWindow {
    fn eq(&self, other: &UsageWindow) -> bool {
        let UsageWindow {
            used_percent,
            resets_at,
            label,
            amount,
            reset_seen_at,
            source_expired: _,
        } = self;
        *used_percent == other.used_percent
            && *resets_at == other.resets_at
            && *label == other.label
            && *amount == other.amount
            && *reset_seen_at == other.reset_seen_at
    }
}

impl UsageWindow {
    pub fn new(used_percent: f64, resets_at: Option<i64>) -> UsageWindow {
        UsageWindow {
            used_percent,
            resets_at,
            label: None,
            amount: None,
            reset_seen_at: None,
            source_expired: false,
        }
    }

    pub fn normalized(mut self, now: i64) -> UsageWindow {
        self.used_percent = if self.used_percent.is_finite() {
            self.used_percent.clamp(0.0, 100.0)
        } else {
            0.0
        };
        self.resets_at = self.resets_at.filter(|&r| r > 0);
        if self.resets_at.is_some_and(|r| r <= now) {
            self.used_percent = 0.0;
            self.resets_at = None;
            self.amount = None;
            self.source_expired = true;
        }
        self
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Slot {
    pub group: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub five_hour: Option<UsageWindow>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub seven_day: Option<UsageWindow>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum WindowKind {
    FiveHour,
    SevenDay,
    ModelWeekly,
    ExtraUsage,
    Monthly,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BlockedBy {
    pub kind: WindowKind,
    pub label: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub resets_at: Option<i64>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SnapshotDTO {
    pub provider: ProviderId,
    pub status: Status,
    pub installed: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub five_hour: Option<UsageWindow>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub seven_day: Option<UsageWindow>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model_weekly: Option<UsageWindow>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub extra_usage: Option<UsageWindow>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub monthly: Option<UsageWindow>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub slots: Vec<Slot>,
    pub stale: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub observed_at: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub trouble: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub trouble_severity: Option<TroubleSeverity>,
    #[serde(default, skip_serializing_if = "is_false")]
    pub locked: bool,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub name: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub short: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub headline: Option<Headline>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub rows: Vec<Headline>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub compact: Option<Headline>,
    #[serde(default, skip_serializing_if = "is_false")]
    pub recommended_next: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub blocked_by: Option<BlockedBy>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub active_group: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub details: Vec<Headline>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub alert: Option<AlertKind>,
}

pub(crate) fn is_false(value: &bool) -> bool {
    !*value
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Trouble {
    pub status: Status,
    pub severity: TroubleSeverity,
    pub message: String,
}

impl Trouble {
    pub fn transient(message: impl Into<String>) -> Trouble {
        Trouble {
            status: Status::Error,
            severity: TroubleSeverity::Transient,
            message: message.into(),
        }
    }

    pub fn auth(message: impl Into<String>) -> Trouble {
        Trouble {
            status: Status::Setup,
            severity: TroubleSeverity::Auth,
            message: message.into(),
        }
    }

    pub fn setup(message: impl Into<String>) -> Trouble {
        Trouble {
            status: Status::Setup,
            severity: TroubleSeverity::Setup,
            message: message.into(),
        }
    }

    pub fn unsupported(message: impl Into<String>) -> Trouble {
        Trouble {
            status: Status::Unsupported,
            severity: TroubleSeverity::Setup,
            message: message.into(),
        }
    }
}

impl SnapshotDTO {
    pub fn empty(provider: ProviderId, status: Status, installed: bool) -> SnapshotDTO {
        SnapshotDTO {
            provider,
            status,
            installed,
            five_hour: None,
            seven_day: None,
            model_weekly: None,
            extra_usage: None,
            monthly: None,
            slots: Vec::new(),
            stale: false,
            observed_at: None,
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
        }
    }

    pub fn ok(provider: ProviderId, observed_at: i64) -> SnapshotDTO {
        SnapshotDTO {
            observed_at: Some(observed_at),
            ..SnapshotDTO::empty(provider, Status::Ok, true)
        }
    }

    pub fn failed(provider: ProviderId, installed: bool, trouble: Trouble) -> SnapshotDTO {
        let mut snap = SnapshotDTO::empty(provider, trouble.status, installed);
        snap.note(trouble);
        snap
    }

    pub fn note(&mut self, trouble: Trouble) {
        self.trouble = Some(trouble.message);
        self.trouble_severity = Some(trouble.severity);
    }

    pub(crate) fn is_ahead_of(&self, now: i64) -> bool {
        self.provider == ProviderId::Codex && self.observed_at.is_some_and(|at| at > now)
    }

    pub fn has_usage(&self) -> bool {
        self.five_hour.is_some()
            || self.seven_day.is_some()
            || self.model_weekly.is_some()
            || self.extra_usage.is_some()
            || self.monthly.is_some()
            || self
                .slots
                .iter()
                .any(|s| s.five_hour.is_some() || s.seven_day.is_some())
    }

    fn windows(&self) -> impl Iterator<Item = &UsageWindow> {
        [
            &self.five_hour,
            &self.seven_day,
            &self.model_weekly,
            &self.extra_usage,
            &self.monthly,
        ]
        .into_iter()
        .chain(self.slots.iter().flat_map(|s| [&s.five_hour, &s.seven_day]))
        .flatten()
    }

    pub fn windows_mut(&mut self) -> impl Iterator<Item = &mut Option<UsageWindow>> {
        [
            &mut self.five_hour,
            &mut self.seven_day,
            &mut self.model_weekly,
            &mut self.extra_usage,
            &mut self.monthly,
        ]
        .into_iter()
        .chain(
            self.slots
                .iter_mut()
                .flat_map(|s| [&mut s.five_hour, &mut s.seven_day]),
        )
    }

    fn window(&self, group: &str, kind: WindowKind) -> Option<&UsageWindow> {
        if !group.is_empty() {
            let slot = self.slots.iter().find(|s| s.group == group)?;
            return match kind {
                WindowKind::FiveHour => slot.five_hour.as_ref(),
                WindowKind::SevenDay => slot.seven_day.as_ref(),
                _ => None,
            };
        }
        match kind {
            WindowKind::FiveHour => self.five_hour.as_ref(),
            WindowKind::SevenDay => self.seven_day.as_ref(),
            WindowKind::ModelWeekly => self.model_weekly.as_ref(),
            WindowKind::ExtraUsage => self.extra_usage.as_ref(),
            WindowKind::Monthly => self.monthly.as_ref(),
        }
    }

    fn keyed_mut(&mut self) -> Vec<(&str, WindowKind, &mut Option<UsageWindow>)> {
        let mut all: Vec<(&str, WindowKind, &mut Option<UsageWindow>)> = vec![
            ("", WindowKind::FiveHour, &mut self.five_hour),
            ("", WindowKind::SevenDay, &mut self.seven_day),
            ("", WindowKind::ModelWeekly, &mut self.model_weekly),
            ("", WindowKind::ExtraUsage, &mut self.extra_usage),
            ("", WindowKind::Monthly, &mut self.monthly),
        ];
        for Slot {
            group,
            five_hour,
            seven_day,
        } in &mut self.slots
        {
            let group: &str = group;
            all.push((group, WindowKind::FiveHour, five_hour));
            all.push((group, WindowKind::SevenDay, seven_day));
        }
        all
    }

    pub fn normalized(mut self, now: i64) -> SnapshotDTO {
        for w in self.windows_mut() {
            *w = w.take().map(|w| w.normalized(now));
        }
        self
    }

    pub fn next_reset(&self, now: i64) -> Option<i64> {
        self.windows()
            .filter_map(|w| w.resets_at)
            .filter(|&r| r > now)
            .min()
    }

    pub fn tightest(&self) -> Option<(WindowKind, &UsageWindow)> {
        let top = [
            (WindowKind::FiveHour, &self.five_hour),
            (WindowKind::SevenDay, &self.seven_day),
            (WindowKind::ModelWeekly, &self.model_weekly),
            (WindowKind::ExtraUsage, &self.extra_usage),
            (WindowKind::Monthly, &self.monthly),
        ];
        let slots = self.slots.iter().flat_map(|s| {
            [
                (WindowKind::FiveHour, &s.five_hour),
                (WindowKind::SevenDay, &s.seven_day),
            ]
        });
        let mut best: Option<(WindowKind, &UsageWindow)> = None;
        for (kind, w) in top.into_iter().chain(slots) {
            if let Some(w) = w
                && best.is_none_or(|(_, b)| w.used_percent > b.used_percent)
            {
                best = Some((kind, w));
            }
        }
        best
    }
}

const MINUTE: i64 = 60_000;
const RESET_FLOOR: f64 = 10.0;
const PUSHED_BACK: i64 = 10 * MINUTE;
pub const JUST_RESET: i64 = 15 * MINUTE;

pub fn just_reset(seen_at: Option<i64>, now: i64) -> bool {
    seen_at.is_some_and(|at| (0..JUST_RESET).contains(&(now - at)))
}

pub fn mark_resets(previous: Option<&SnapshotDTO>, fresh: &mut SnapshotDTO, now: i64) {
    if fresh.status != Status::Ok || fresh.stale {
        return;
    }
    let at = fresh.observed_at.unwrap_or(now);
    let previous = previous.filter(|p| p.status == Status::Ok && !p.stale && !p.is_ahead_of(now));
    for (group, kind, w) in fresh.keyed_mut() {
        let Some(w) = w.as_mut() else {
            continue;
        };
        let Some(old) = previous.and_then(|p| p.window(group, kind)) else {
            w.reset_seen_at = None;
            continue;
        };
        let passed = old.resets_at.filter(|&r| r <= at);
        let pushed =
            matches!((old.resets_at, w.resets_at), (Some(a), Some(b)) if b - a > PUSHED_BACK);
        let dropped = old.used_percent >= RESET_FLOOR && w.used_percent < old.used_percent;
        w.reset_seen_at = if dropped && (passed.is_some() || pushed) {
            Some(passed.unwrap_or(at))
        } else {
            old.reset_seen_at.filter(|&s| just_reset(Some(s), now))
        };
    }
}

pub fn merge_snapshot(previous: Option<&SnapshotDTO>, fresh: SnapshotDTO, now: i64) -> SnapshotDTO {
    let Some(previous) =
        previous.filter(|p| p.status == Status::Ok && p.has_usage() && !p.is_ahead_of(now))
    else {
        return fresh;
    };
    let log_only = fresh.provider == ProviderId::Codex && !fresh.installed;
    let outdated = fresh.stale && fresh.observed_at <= previous.observed_at
        || log_only && fresh.observed_at < previous.observed_at;
    if fresh.status == Status::Ok && !outdated {
        return fresh;
    }
    let renew = |w: &Option<UsageWindow>| w.clone().map(|w| w.normalized(now));
    SnapshotDTO {
        provider: fresh.provider,
        status: Status::Ok,
        installed: fresh.installed || previous.installed,
        five_hour: renew(&previous.five_hour),
        seven_day: renew(&previous.seven_day),
        model_weekly: renew(&previous.model_weekly),
        extra_usage: renew(&previous.extra_usage),
        monthly: renew(&previous.monthly),
        slots: previous
            .slots
            .iter()
            .map(|s| Slot {
                group: s.group.clone(),
                five_hour: renew(&s.five_hour),
                seven_day: renew(&s.seven_day),
            })
            .collect(),
        stale: true,
        observed_at: previous.observed_at,
        trouble: fresh.trouble,
        trouble_severity: fresh.trouble_severity,
        locked: fresh.locked,
        name: fresh.name,
        short: fresh.short,
        headline: None,
        rows: Vec::new(),
        compact: None,
        recommended_next: false,
        blocked_by: None,
        active_group: None,
        details: Vec::new(),
        alert: None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const T: i64 = 1_800_000_000_000;
    const HOUR: i64 = 60 * MINUTE;

    fn codex(at: i64, five: f64, reset: i64) -> SnapshotDTO {
        let mut s = SnapshotDTO::ok(ProviderId::Codex, at);
        s.five_hour = Some(UsageWindow::new(five, Some(reset)));
        s.seven_day = Some(UsageWindow::new(30.0, Some(T + 100 * HOUR)));
        s
    }

    fn seen(s: &SnapshotDTO) -> (Option<i64>, Option<i64>) {
        (
            s.five_hour.as_ref().and_then(|w| w.reset_seen_at),
            s.seven_day.as_ref().and_then(|w| w.reset_seen_at),
        )
    }

    fn marked(previous: &SnapshotDTO, mut fresh: SnapshotDTO) -> SnapshotDTO {
        let now = fresh.observed_at.unwrap();
        mark_resets(Some(previous), &mut fresh, now);
        fresh
    }

    #[test]
    fn a_reset_is_seen_when_usage_drops_after_the_reset_time() {
        let before = codex(T, 60.0, T + HOUR);
        let after = marked(&before, codex(T + HOUR + 2 * MINUTE, 3.0, T + 6 * HOUR));
        assert_eq!(seen(&after), (Some(T + HOUR), None));
        let later = marked(&after, codex(T + HOUR + 10 * MINUTE, 4.0, T + 6 * HOUR));
        assert_eq!(seen(&later), (Some(T + HOUR), None));
        let expired = marked(&later, codex(T + HOUR + 15 * MINUTE, 5.0, T + 6 * HOUR));
        assert_eq!(seen(&expired), (None, None));

        let pushed = marked(&before, codex(T + 10 * MINUTE, 2.0, T + HOUR + 11 * MINUTE));
        assert_eq!(seen(&pushed).0, Some(T + 10 * MINUTE));
        let late = marked(&before, codex(T + 3 * HOUR, 2.0, T + 6 * HOUR));
        assert_eq!(seen(&late).0, Some(T + HOUR));
        assert!(!just_reset(seen(&late).0, T + 3 * HOUR));
    }

    #[test]
    fn other_changes_are_not_resets() {
        let before = codex(T, 60.0, T + HOUR);
        let lowered = marked(&before, codex(T + 5 * MINUTE, 40.0, T + HOUR + 9 * MINUTE));
        assert_eq!(seen(&lowered), (None, None));
        let low = codex(T, 9.9, T + HOUR);
        assert_eq!(
            seen(&marked(&low, codex(T + 2 * HOUR, 1.0, T + 6 * HOUR))),
            (None, None)
        );
        let same = marked(&before, codex(T + 2 * HOUR, 60.0, T + 6 * HOUR));
        assert_eq!(seen(&same), (None, None));

        let mut stale = codex(T + 2 * HOUR, 1.0, T + 6 * HOUR);
        stale.stale = true;
        assert_eq!(seen(&marked(&before, stale)), (None, None));
        let failed = SnapshotDTO::failed(ProviderId::Codex, true, Trouble::transient("x"));
        let mut kept = failed.clone();
        mark_resets(Some(&before), &mut kept, T + 2 * HOUR);
        assert_eq!(kept, failed);
        let mut old = before.clone();
        old.stale = true;
        assert_eq!(
            seen(&marked(&old, codex(T + 2 * HOUR, 1.0, T + 6 * HOUR))),
            (None, None)
        );
        let mut first = codex(T + 2 * HOUR, 1.0, T + 6 * HOUR);
        mark_resets(None, &mut first, T + 2 * HOUR);
        assert_eq!(seen(&first), (None, None));
    }

    #[test]
    fn groups_are_compared_with_the_same_group() {
        let slot = |group: &str, p: f64, reset: i64| Slot {
            group: group.into(),
            five_hour: Some(UsageWindow::new(p, Some(reset))),
            seven_day: None,
        };
        let mut before = SnapshotDTO::ok(ProviderId::Antigravity, T);
        before.slots = vec![slot("a", 50.0, T + HOUR), slot("b", 5.0, T + HOUR)];
        let mut fresh = SnapshotDTO::ok(ProviderId::Antigravity, T + HOUR + MINUTE);
        fresh.slots = vec![slot("b", 1.0, T + 6 * HOUR), slot("a", 2.0, T + 6 * HOUR)];
        let fresh = marked(&before, fresh);
        let marks: Vec<_> = fresh
            .slots
            .iter()
            .map(|s| s.five_hour.as_ref().unwrap().reset_seen_at)
            .collect();
        assert_eq!(marks, [None, Some(T + HOUR)]);
    }

    #[test]
    fn a_stale_reading_only_replaces_an_older_one() {
        let now = T + HOUR;
        let kept = codex(T, 60.0, T + 2 * HOUR);
        let stale = |at: i64| {
            let mut s = codex(at, 5.0, T + 2 * HOUR);
            s.stale = true;
            s.note(Trouble::auth("signed out"));
            s
        };
        for at in [T - 1, T] {
            let merged = merge_snapshot(Some(&kept), stale(at), now);
            assert_eq!(merged.five_hour, kept.five_hour, "{at}");
            assert_eq!(merged.observed_at, Some(T), "{at}");
            assert_eq!((merged.status, merged.stale), (Status::Ok, true));
            assert_eq!(merged.trouble.as_deref(), Some("signed out"));
            assert_eq!(merged.trouble_severity, Some(TroubleSeverity::Auth));
        }
        assert_eq!(merge_snapshot(Some(&kept), stale(T + 1), now), stale(T + 1));
        let live = codex(T - 1, 5.0, T + 2 * HOUR);
        assert_eq!(merge_snapshot(Some(&kept), live.clone(), now), live);
        assert_eq!(merge_snapshot(None, stale(T - 1), now), stale(T - 1));
    }

    #[test]
    fn a_codex_reading_from_the_future_is_not_the_latest() {
        let now = T + HOUR;
        let ahead = codex(now + 1, 60.0, T + 2 * HOUR);
        let mut past = codex(T, 5.0, T + 2 * HOUR);
        past.stale = true;
        past.note(Trouble::transient("x"));
        let failed = SnapshotDTO::failed(ProviderId::Codex, true, Trouble::auth("signed out"));
        for fresh in [past, failed] {
            assert_eq!(merge_snapshot(Some(&ahead), fresh.clone(), now), fresh);
        }
        let edge = codex(now, 60.0, T + 2 * HOUR);
        let failed = SnapshotDTO::failed(ProviderId::Codex, true, Trouble::auth("signed out"));
        let kept = merge_snapshot(Some(&edge), failed, now);
        assert_eq!((kept.observed_at, kept.stale), (Some(now), true));

        let fresh = codex(now, 5.0, T + 7 * HOUR);
        let mut after = fresh.clone();
        mark_resets(Some(&ahead), &mut after, now);
        assert_eq!(after, fresh);
        let mut after = fresh.clone();
        mark_resets(Some(&codex(T, 60.0, T + 2 * HOUR)), &mut after, now);
        assert_eq!(seen(&after), (Some(now), None));

        let mut other = ahead.clone();
        other.provider = ProviderId::Claude;
        let failed = SnapshotDTO::failed(ProviderId::Claude, true, Trouble::transient("x"));
        let kept = merge_snapshot(Some(&other), failed, now);
        assert_eq!((kept.observed_at, kept.stale), (Some(now + 1), true));
    }

    #[test]
    fn a_log_without_the_cli_never_moves_time_back() {
        let now = T + HOUR;
        let kept = codex(T, 60.0, T + 2 * HOUR);
        let logged = |at: i64| {
            let mut s = codex(at, 5.0, T + 2 * HOUR);
            s.installed = false;
            s.note(Trouble::setup("not found"));
            s
        };
        let merged = merge_snapshot(Some(&kept), logged(T - 1), now);
        assert_eq!(merged.five_hour, kept.five_hour);
        assert_eq!((merged.observed_at, merged.stale), (Some(T), true));
        assert_eq!(merged.trouble_severity, Some(TroubleSeverity::Setup));
        for at in [T, T + 1] {
            assert_eq!(merge_snapshot(Some(&kept), logged(at), now), logged(at));
        }
        let live = codex(T - 1, 5.0, T + 2 * HOUR);
        assert_eq!(merge_snapshot(Some(&kept), live.clone(), now), live);
        let mut shared = logged(T - 1);
        shared.provider = ProviderId::Claude;
        let mut claude = kept.clone();
        claude.provider = ProviderId::Claude;
        assert_eq!(merge_snapshot(Some(&claude), shared.clone(), now), shared);
    }

    #[test]
    fn just_reset_lasts_fifteen_minutes() {
        assert!(just_reset(Some(T), T));
        assert!(just_reset(Some(T), T + JUST_RESET - 1));
        assert!(!just_reset(Some(T), T + JUST_RESET));
        assert!(!just_reset(Some(T), T - 1));
        assert!(!just_reset(None, T));
    }
}
