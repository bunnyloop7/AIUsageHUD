use crate::config::CompactWindow;
use crate::model::{BlockedBy, ProviderId, SnapshotDTO, UsageWindow, WindowKind, just_reset};
use crate::pace::{self, Outlook, Pace, Reading};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Level {
    Normal,
    Warn,
    Danger,
    Blocked,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Thresholds {
    pub warn_at: f64,
    pub crit_at: f64,
}

impl Default for Thresholds {
    fn default() -> Thresholds {
        Thresholds {
            warn_at: 75.0,
            crit_at: 90.0,
        }
    }
}

impl Thresholds {
    pub fn level(self, percent: f64) -> Level {
        if percent >= 100.0 {
            Level::Blocked
        } else if percent >= self.crit_at {
            Level::Danger
        } else if percent >= self.warn_at {
            Level::Warn
        } else {
            Level::Normal
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Look {
    pub thresholds: Thresholds,
    pub compact: CompactWindow,
    pub group: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Headline {
    pub name: String,
    pub short: String,
    pub kind: WindowKind,
    pub label: String,
    pub percent: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub resets_at: Option<i64>,
    pub level: Level,
    #[serde(default)]
    pub outlook: Outlook,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub runs_out_at: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub urgent_at: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub instead: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reset_seen_at: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pace_expected_percent: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pace_delta_percent: Option<f64>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub pace_series: Vec<pace::Point>,
}

pub fn tool_name(provider: ProviderId) -> &'static str {
    match provider {
        ProviderId::Claude => "Claude",
        ProviderId::Codex => "Codex",
        ProviderId::Antigravity => "Antigravity",
        ProviderId::Kiro => "Kiro",
        ProviderId::Opencode => "OpenCode",
    }
}

pub fn short_name(provider: ProviderId) -> &'static str {
    match provider {
        ProviderId::Claude => "Cl",
        ProviderId::Codex => "Cx",
        ProviderId::Antigravity => "AG",
        ProviderId::Kiro => "Ki",
        ProviderId::Opencode => "OC",
    }
}

pub fn kind_label(kind: WindowKind) -> &'static str {
    match kind {
        WindowKind::FiveHour => "5h",
        WindowKind::SevenDay | WindowKind::ModelWeekly => "7d",
        WindowKind::ExtraUsage | WindowKind::Monthly => "Mo",
    }
}

pub fn group_name(group: &str) -> &'static str {
    if group.to_lowercase().contains("gemini") {
        "AG·Gem"
    } else {
        "AG·3P"
    }
}

type Limit<'a> = (WindowKind, &'a UsageWindow);

struct Group<'a> {
    id: &'a str,
    name: &'static str,
    limits: Vec<Limit<'a>>,
}

fn fullest<'a>(limits: &[Limit<'a>]) -> Option<Limit<'a>> {
    limits.iter().copied().fold(None, |best, next| match best {
        Some(b) if next.1.used_percent <= b.1.used_percent => Some(b),
        _ => Some(next),
    })
}

fn pair<'a>(five: &'a Option<UsageWindow>, seven: &'a Option<UsageWindow>) -> Vec<Limit<'a>> {
    [(WindowKind::FiveHour, five), (WindowKind::SevenDay, seven)]
        .into_iter()
        .filter_map(|(k, w)| w.as_ref().map(|w| (k, w)))
        .collect()
}

fn groups(snap: &SnapshotDTO) -> Vec<Group<'_>> {
    if snap.provider == ProviderId::Antigravity && !snap.slots.is_empty() {
        return snap
            .slots
            .iter()
            .map(|s| Group {
                id: &s.group,
                name: group_name(&s.group),
                limits: pair(&s.five_hour, &s.seven_day),
            })
            .collect();
    }
    let mut limits = pair(&snap.five_hour, &snap.seven_day);
    limits.extend(
        [
            (WindowKind::ModelWeekly, &snap.model_weekly),
            (WindowKind::ExtraUsage, &snap.extra_usage),
            (WindowKind::Monthly, &snap.monthly),
        ]
        .into_iter()
        .filter_map(|(k, w)| w.as_ref().map(|w| (k, w))),
    );
    vec![Group {
        id: "",
        name: tool_name(snap.provider),
        limits,
    }]
}

fn order(choice: CompactWindow) -> Option<[WindowKind; 3]> {
    use WindowKind::{FiveHour, Monthly, SevenDay};
    match choice {
        CompactWindow::FiveHour => Some([FiveHour, SevenDay, Monthly]),
        CompactWindow::SevenDay => Some([SevenDay, Monthly, FiveHour]),
        CompactWindow::Monthly => Some([Monthly, SevenDay, FiveHour]),
        CompactWindow::Auto => None,
    }
}

fn blocks(kind: WindowKind) -> bool {
    matches!(
        kind,
        WindowKind::FiveHour | WindowKind::SevenDay | WindowKind::Monthly
    )
}

type Pick<'g, 'a> = (&'g Group<'a>, Limit<'a>);

fn fuller<'g, 'a>(best: Option<Pick<'g, 'a>>, next: Pick<'g, 'a>) -> Option<Pick<'g, 'a>> {
    match best {
        Some((_, b)) if next.1.1.used_percent <= b.1.used_percent => best,
        _ => Some(next),
    }
}

fn tier(kind: WindowKind) -> Option<u8> {
    match kind {
        WindowKind::FiveHour => Some(0),
        WindowKind::SevenDay => Some(1),
        WindowKind::Monthly => Some(2),
        WindowKind::ModelWeekly | WindowKind::ExtraUsage => None,
    }
}

fn blocked_by(limits: &[Limit]) -> Option<BlockedBy> {
    let open = limits
        .iter()
        .filter(|(_, w)| w.used_percent < 100.0)
        .filter_map(|&(k, _)| tier(k))
        .min()?;
    limits
        .iter()
        .copied()
        .filter(|&(k, w)| w.used_percent >= 100.0 && tier(k).is_some_and(|t| t > open))
        .fold(None, |best: Option<Limit>, next| match best {
            Some(b) if until(next) <= until(b) => Some(b),
            _ => Some(next),
        })
        .map(|(kind, w)| BlockedBy {
            kind,
            label: kind_label(kind).to_string(),
            resets_at: w.resets_at,
        })
}

fn until(limit: Limit) -> i64 {
    limit.1.resets_at.unwrap_or(i64::MAX)
}

fn exhausted<'a>(limits: &[Limit<'a>], limit: Limit<'a>, shown: WindowKind) -> Limit<'a> {
    limits
        .iter()
        .copied()
        .filter(|&(k, w)| k != limit.0 && k != shown && blocks(k) && w.used_percent >= 100.0)
        .fold(
            (limit.1.used_percent >= 100.0).then_some(limit),
            |best, next| match best {
                Some(b) if until(next) <= until(b) => Some(b),
                _ => Some(next),
            },
        )
        .unwrap_or(limit)
}

struct Ctx<'a> {
    snap: &'a SnapshotDTO,
    look: Look,
    pace: &'a Pace,
    now: i64,
}

impl Ctx<'_> {
    fn present(&self, group: &Group, (kind, w): Limit, instead: Option<WindowKind>) -> Headline {
        let percent = if w.used_percent.is_finite() {
            w.used_percent.clamp(0.0, 100.0)
        } else {
            0.0
        };
        let snap = self.snap;
        let observed_at = snap.observed_at.unwrap_or(self.now);
        let (mut outlook, mut runs_out_at) = pace::outlook(&Reading {
            kind,
            percent,
            observed_at,
            resets_at: w.resets_at,
            samples: self
                .pace
                .samples(snap.provider, group.id, kind, w.resets_at),
            warn_at: self.look.thresholds.warn_at,
        });
        if snap.stale && runs_out_at.is_some_and(|at| at <= self.now) {
            (outlook, runs_out_at) = (Outlook::Unknown, None);
        }
        let level = self.look.thresholds.level(percent);
        let expected = pace::expected_percent(kind, observed_at, w.resets_at);
        let current = !snap.stale && self.open(w);
        Headline {
            name: group.name.to_string(),
            short: short_name(snap.provider).to_string(),
            kind,
            label: kind_label(kind).to_string(),
            percent,
            resets_at: w.resets_at,
            level,
            outlook,
            runs_out_at,
            urgent_at: runs_out_at
                .zip(w.resets_at)
                .and_then(|(at, reset)| pace::urgent_at(kind, reset, at)),
            instead: instead.map(|k| kind_label(k).to_string()),
            reset_seen_at: w
                .reset_seen_at
                .filter(|&at| level == Level::Normal && just_reset(Some(at), self.now)),
            pace_expected_percent: expected,
            pace_delta_percent: expected
                .filter(|_| current)
                .map(|e| pace::delta_percent(percent, e)),
            pace_series: Vec::new(),
        }
    }

    fn open(&self, w: &UsageWindow) -> bool {
        w.used_percent.is_finite() && w.resets_at.is_some_and(|r| r > self.now)
    }

    fn detail(&self, group: &Group, limit: Limit) -> Headline {
        let (kind, w) = limit;
        let mut line = self.present(group, limit, None);
        if self.open(w) {
            line.pace_series = pace::series(
                kind,
                self.snap.observed_at.unwrap_or(self.now),
                w.used_percent,
                w.resets_at,
                self.pace
                    .samples(self.snap.provider, group.id, kind, w.resets_at),
            );
        }
        line
    }

    fn compact(&self, groups: &[Group]) -> Option<Headline> {
        let chosen = order(self.look.compact)?.into_iter().find_map(|kind| {
            groups
                .iter()
                .filter_map(|g| g.limits.iter().find(|l| l.0 == kind).map(|&l| (g, l)))
                .fold(None, fuller)
        })?;
        let (group, limit) = chosen;
        let shown = exhausted(&group.limits, limit, limit.0);
        let instead = (shown.0 != limit.0).then_some(limit.0);
        Some(self.present(group, shown, instead))
    }
}

#[derive(Default)]
pub struct Lines {
    pub headline: Option<Headline>,
    pub rows: Vec<Headline>,
    pub compact: Option<Headline>,
    pub blocked_by: Option<BlockedBy>,
    pub active_group: Option<String>,
    pub details: Vec<Headline>,
}

pub fn headline(snap: &SnapshotDTO, look: Look, pace: &Pace, now: i64) -> Lines {
    let all = groups(snap);
    let chosen = look
        .group
        .as_deref()
        .filter(|_| snap.provider == ProviderId::Antigravity)
        .and_then(|id| all.iter().find(|g| g.id == id && !g.limits.is_empty()));
    let pool = chosen.map_or(all.as_slice(), std::slice::from_ref);
    let ctx = Ctx {
        snap,
        look,
        pace,
        now,
    };
    let top = pool
        .iter()
        .filter_map(|g| fullest(&g.limits).map(|l| (g, l)))
        .fold(None, fuller);
    let Some((group, limit)) = top else {
        return Lines::default();
    };
    let headline = ctx.present(group, limit, None);
    let first = group.limits[0];
    let rest = &group.limits[1..];
    let second = rest
        .iter()
        .rev()
        .find(|l| blocks(l.0))
        .or(rest.first())
        .map(|&l| {
            let shown = exhausted(&group.limits, l, first.0);
            ctx.present(group, shown, (shown.0 != l.0).then_some(l.0))
        });
    let rows = std::iter::once(ctx.present(group, first, None))
        .chain(second)
        .collect();
    let compact = ctx.compact(pool).or_else(|| Some(headline.clone()));
    Lines {
        headline: Some(headline),
        rows,
        compact,
        blocked_by: blocked_by(&group.limits),
        active_group: Some(group.id)
            .filter(|id| !id.is_empty())
            .map(str::to_string),
        details: group.limits.iter().map(|&l| ctx.detail(group, l)).collect(),
    }
}

pub fn decorate(snap: &mut SnapshotDTO, look: Look, pace: &Pace, now: i64) {
    snap.name = tool_name(snap.provider).to_string();
    snap.short = short_name(snap.provider).to_string();
    let lines = headline(snap, look, pace, now);
    (snap.headline, snap.rows, snap.compact) = (lines.headline, lines.rows, lines.compact);
    (snap.blocked_by, snap.active_group, snap.details) =
        (lines.blocked_by, lines.active_group, lines.details);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Slot;
    use crate::pace::Sample;

    const NOW: i64 = 1_800_000_000_000;
    const HOUR: i64 = 3_600_000;

    fn window(p: f64) -> Option<UsageWindow> {
        Some(UsageWindow::new(p, Some(1_000)))
    }

    fn at(p: f64, reset: i64) -> Option<UsageWindow> {
        Some(UsageWindow::new(p, Some(NOW + reset)))
    }

    fn summary(h: &Headline) -> (String, &str, f64, Level) {
        (h.name.clone(), h.label.as_str(), h.percent, h.level)
    }

    fn lines(snap: &SnapshotDTO, choice: CompactWindow) -> Lines {
        let look = Look {
            compact: choice,
            ..Look::default()
        };
        headline(snap, look, &Pace::default(), NOW)
    }

    fn pick(snap: &SnapshotDTO, choice: CompactWindow) -> (String, String, Option<String>) {
        let c = lines(snap, choice).compact.unwrap();
        (c.name, c.label, c.instead)
    }

    fn picked(name: &str, label: &str, instead: Option<&str>) -> (String, String, Option<String>) {
        (name.into(), label.into(), instead.map(Into::into))
    }

    #[test]
    fn levels_follow_thresholds() {
        let th = Thresholds::default();
        assert_eq!(th.level(74.9), Level::Normal);
        assert_eq!(th.level(75.0), Level::Warn);
        assert_eq!(th.level(90.0), Level::Danger);
        assert_eq!(th.level(100.0), Level::Blocked);
        let custom = Thresholds {
            warn_at: 50.0,
            crit_at: 99.5,
        };
        assert_eq!(custom.level(60.0), Level::Warn);
        assert_eq!(custom.level(99.0), Level::Warn);
        assert_eq!(custom.level(99.6), Level::Danger);
    }

    #[test]
    fn headline_is_the_fullest_limit_and_rows_prefer_five_hour_and_seven_day() {
        let auto = CompactWindow::Auto;
        let mut claude = SnapshotDTO::ok(ProviderId::Claude, 0);
        claude.five_hour = window(10.0);
        claude.seven_day = window(20.0);
        claude.model_weekly = window(95.0);
        let Lines {
            headline: top,
            rows,
            ..
        } = lines(&claude, auto);
        let top = top.unwrap();
        assert_eq!(summary(&top), ("Claude".into(), "7d", 95.0, Level::Danger));
        assert_eq!(
            (top.short.as_str(), top.kind),
            ("Cl", WindowKind::ModelWeekly)
        );
        assert_eq!(
            rows.iter().map(|r| r.kind).collect::<Vec<_>>(),
            [WindowKind::FiveHour, WindowKind::SevenDay]
        );

        let mut tie = SnapshotDTO::ok(ProviderId::Codex, 0);
        tie.five_hour = window(40.0);
        tie.seven_day = window(40.0);
        let tied = lines(&tie, auto);
        assert_eq!(tied.headline.unwrap().kind, WindowKind::FiveHour);

        let mut kiro = SnapshotDTO::ok(ProviderId::Kiro, 0);
        kiro.monthly = window(130.0);
        let Lines {
            headline: top,
            rows,
            ..
        } = lines(&kiro, auto);
        assert_eq!(
            summary(&top.unwrap()),
            ("Kiro".into(), "Mo", 100.0, Level::Blocked)
        );
        assert_eq!(rows.len(), 1);

        let mut partial = SnapshotDTO::ok(ProviderId::Claude, 0);
        partial.seven_day = window(5.0);
        partial.extra_usage = window(7.0);
        partial.monthly = window(9.0);
        let kinds: Vec<_> = lines(&partial, auto).rows.iter().map(|r| r.kind).collect();
        assert_eq!(kinds, [WindowKind::SevenDay, WindowKind::Monthly]);

        let empty = lines(&SnapshotDTO::ok(ProviderId::Opencode, 0), auto);
        assert!(empty.headline.is_none() && empty.rows.is_empty() && empty.compact.is_none());
    }

    #[test]
    fn antigravity_uses_the_tightest_group() {
        let mut ag = SnapshotDTO::ok(ProviderId::Antigravity, 0);
        ag.slots = vec![
            Slot {
                group: "Gemini Models".into(),
                five_hour: window(10.0),
                seven_day: window(20.0),
            },
            Slot {
                group: "Claude and GPT models".into(),
                five_hour: None,
                seven_day: window(55.0),
            },
        ];
        let Lines {
            headline: top,
            rows,
            ..
        } = lines(&ag, CompactWindow::Auto);
        let top = top.unwrap();
        assert_eq!(summary(&top), ("AG·3P".into(), "7d", 55.0, Level::Normal));
        assert_eq!(top.short, "AG");
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].name, "AG·3P");
        assert_eq!(
            pick(&ag, CompactWindow::FiveHour),
            picked("AG·Gem", "5h", None)
        );
        assert_eq!(
            pick(&ag, CompactWindow::SevenDay),
            picked("AG·3P", "7d", None)
        );
        assert_eq!(
            pick(&ag, CompactWindow::Monthly),
            picked("AG·3P", "7d", None)
        );

        ag.slots[0].five_hour = window(91.0);
        let Lines {
            headline: top,
            rows,
            ..
        } = lines(&ag, CompactWindow::Auto);
        assert_eq!(
            summary(&top.unwrap()),
            ("AG·Gem".into(), "5h", 91.0, Level::Danger)
        );
        assert_eq!(
            rows.iter().map(|r| r.percent).collect::<Vec<_>>(),
            [91.0, 20.0]
        );
        ag.slots[1].five_hour = window(100.0);
        assert_eq!(
            pick(&ag, CompactWindow::SevenDay),
            picked("AG·3P", "5h", Some("7d"))
        );
        assert_eq!(
            pick(&ag, CompactWindow::FiveHour),
            picked("AG·3P", "5h", None)
        );
    }

    #[test]
    fn the_one_line_view_shows_the_chosen_limit_or_the_nearest_one() {
        let mut claude = SnapshotDTO::ok(ProviderId::Claude, NOW);
        claude.five_hour = at(20.0, HOUR);
        claude.seven_day = at(60.0, 24 * HOUR);
        claude.model_weekly = at(95.0, 24 * HOUR);
        claude.extra_usage = at(100.0, 24 * HOUR);
        assert_eq!(
            pick(&claude, CompactWindow::FiveHour),
            picked("Claude", "5h", None)
        );
        assert_eq!(
            pick(&claude, CompactWindow::SevenDay),
            picked("Claude", "7d", None)
        );
        assert_eq!(
            pick(&claude, CompactWindow::Monthly),
            picked("Claude", "7d", None)
        );
        let auto = lines(&claude, CompactWindow::Auto);
        assert_eq!(auto.compact, auto.headline);
        assert_eq!(auto.compact.unwrap().kind, WindowKind::ExtraUsage);

        let mut kiro = SnapshotDTO::ok(ProviderId::Kiro, NOW);
        kiro.monthly = at(30.0, 24 * HOUR);
        for choice in [CompactWindow::FiveHour, CompactWindow::SevenDay] {
            assert_eq!(pick(&kiro, choice), picked("Kiro", "Mo", None));
        }
        let mut codex = SnapshotDTO::ok(ProviderId::Codex, NOW);
        codex.five_hour = at(30.0, HOUR);
        assert_eq!(
            pick(&codex, CompactWindow::Monthly),
            picked("Codex", "5h", None)
        );
        let mut extra = SnapshotDTO::ok(ProviderId::Claude, NOW);
        extra.model_weekly = at(40.0, HOUR);
        extra.extra_usage = at(70.0, HOUR);
        let only = lines(&extra, CompactWindow::FiveHour);
        assert_eq!(only.compact, only.headline);
    }

    #[test]
    fn an_exhausted_limit_replaces_the_chosen_one() {
        let mut codex = SnapshotDTO::ok(ProviderId::Codex, NOW);
        codex.five_hour = at(30.0, HOUR);
        codex.seven_day = at(100.0, 48 * HOUR);
        let c = lines(&codex, CompactWindow::FiveHour).compact.unwrap();
        assert_eq!(
            (c.label.as_str(), c.instead.as_deref(), c.level, c.outlook),
            ("7d", Some("5h"), Level::Blocked, Outlook::Exhausted)
        );
        codex.five_hour = at(100.0, HOUR);
        assert_eq!(
            pick(&codex, CompactWindow::FiveHour),
            picked("Codex", "7d", Some("5h"))
        );
        assert_eq!(
            pick(&codex, CompactWindow::SevenDay),
            picked("Codex", "7d", None)
        );
        codex.seven_day = at(100.0, HOUR);
        assert_eq!(
            pick(&codex, CompactWindow::FiveHour),
            picked("Codex", "5h", None)
        );
        codex.seven_day = Some(UsageWindow::new(100.0, None));
        assert_eq!(
            pick(&codex, CompactWindow::FiveHour),
            picked("Codex", "7d", Some("5h"))
        );

        let mut claude = SnapshotDTO::ok(ProviderId::Claude, NOW);
        claude.five_hour = at(30.0, HOUR);
        claude.model_weekly = at(100.0, 48 * HOUR);
        claude.extra_usage = at(100.0, 48 * HOUR);
        assert_eq!(
            pick(&claude, CompactWindow::FiveHour),
            picked("Claude", "5h", None)
        );
        claude.monthly = at(100.0, 10 * HOUR);
        claude.seven_day = at(100.0, 5 * HOUR);
        assert_eq!(
            pick(&claude, CompactWindow::FiveHour),
            picked("Claude", "Mo", Some("5h"))
        );
    }

    #[test]
    fn the_two_line_view_shows_the_shortest_and_longest_period() {
        use WindowKind::{FiveHour, ModelWeekly, Monthly, SevenDay};
        let rows = |snap: &SnapshotDTO| {
            lines(snap, CompactWindow::Auto)
                .rows
                .iter()
                .map(|r| (r.kind, r.instead.clone()))
                .collect::<Vec<_>>()
        };
        let mo = || Some("Mo".to_string());
        let mut oc = SnapshotDTO::ok(ProviderId::Opencode, NOW);
        oc.five_hour = at(30.0, HOUR);
        oc.seven_day = at(60.0, 48 * HOUR);
        oc.monthly = at(40.0, 240 * HOUR);
        assert_eq!(rows(&oc), [(FiveHour, None), (Monthly, None)]);
        oc.seven_day = at(100.0, 48 * HOUR);
        assert_eq!(rows(&oc), [(FiveHour, None), (SevenDay, mo())]);
        let c = lines(&oc, CompactWindow::Auto).rows[1].clone();
        assert_eq!(
            (c.label.as_str(), c.level, c.outlook),
            ("7d", Level::Blocked, Outlook::Exhausted)
        );
        oc.monthly = at(100.0, 240 * HOUR);
        assert_eq!(rows(&oc), [(FiveHour, None), (Monthly, None)]);
        oc.seven_day = at(100.0, 480 * HOUR);
        assert_eq!(rows(&oc), [(FiveHour, None), (SevenDay, mo())]);
        oc.five_hour = at(100.0, 960 * HOUR);
        assert_eq!(rows(&oc), [(FiveHour, None), (SevenDay, mo())]);

        let mut claude = SnapshotDTO::ok(ProviderId::Claude, NOW);
        claude.five_hour = at(20.0, HOUR);
        claude.seven_day = at(30.0, 48 * HOUR);
        claude.model_weekly = at(100.0, 48 * HOUR);
        claude.extra_usage = at(100.0, 240 * HOUR);
        assert_eq!(rows(&claude), [(FiveHour, None), (SevenDay, None)]);

        let mut codex = SnapshotDTO::ok(ProviderId::Codex, NOW);
        codex.five_hour = at(20.0, HOUR);
        codex.seven_day = at(30.0, 48 * HOUR);
        assert_eq!(rows(&codex), [(FiveHour, None), (SevenDay, None)]);

        let mut ag = SnapshotDTO::ok(ProviderId::Antigravity, NOW);
        ag.slots = vec![Slot {
            group: "Gemini Models".into(),
            five_hour: at(20.0, HOUR),
            seven_day: at(30.0, 48 * HOUR),
        }];
        assert_eq!(rows(&ag), [(FiveHour, None), (SevenDay, None)]);

        let mut kiro = SnapshotDTO::ok(ProviderId::Kiro, NOW);
        kiro.monthly = at(30.0, 240 * HOUR);
        assert_eq!(rows(&kiro), [(Monthly, None)]);

        let mut weekly = SnapshotDTO::ok(ProviderId::Claude, NOW);
        weekly.five_hour = at(20.0, HOUR);
        weekly.model_weekly = at(30.0, 48 * HOUR);
        assert_eq!(rows(&weekly), [(FiveHour, None), (ModelWeekly, None)]);
    }

    #[test]
    fn every_line_carries_its_outlook() {
        let mut codex = SnapshotDTO::ok(ProviderId::Codex, NOW);
        codex.five_hour = at(50.0, 3 * HOUR);
        codex.seven_day = at(60.0, 120 * HOUR);
        let pace = Pace::default();
        let mut snap = codex.clone();
        decorate(&mut snap, Look::default(), &pace, NOW);
        let rows: Vec<_> = snap
            .rows
            .iter()
            .map(|r| (r.outlook, r.runs_out_at))
            .collect();
        assert_eq!(
            rows,
            [
                (Outlook::Unknown, None),
                (Outlook::RunsOut, Some(NOW + 32 * HOUR))
            ]
        );
        let compact = snap.compact.as_ref().unwrap();
        assert_eq!(
            (compact.kind, compact.outlook, compact.runs_out_at),
            (WindowKind::FiveHour, Outlook::Unknown, None)
        );
        assert_eq!(snap.headline.as_ref().unwrap().outlook, Outlook::RunsOut);

        let mut stale = codex.clone();
        stale.stale = true;
        decorate(&mut stale, Look::default(), &pace, NOW + 31 * HOUR);
        assert_eq!(stale.rows[1].outlook, Outlook::RunsOut);
        decorate(&mut stale, Look::default(), &pace, NOW + 32 * HOUR);
        assert_eq!(
            (stale.rows[1].outlook, stale.rows[1].runs_out_at),
            (Outlook::Unknown, None)
        );

        let mut fresh = codex.clone();
        fresh.seven_day = at(30.0, 96 * HOUR);
        decorate(&mut fresh, Look::default(), &pace, NOW);
        assert_eq!(fresh.rows[1].outlook, Outlook::Safe);
        let mut history = Pace::default();
        let mut earlier = codex.clone();
        earlier.observed_at = Some(NOW - 24 * HOUR);
        earlier.five_hour = at(10.0, 2 * HOUR);
        earlier.seven_day = at(10.0, 96 * HOUR);
        assert!(history.record(&earlier, NOW - 24 * HOUR));
        assert_eq!(
            history.samples(
                ProviderId::Codex,
                "",
                WindowKind::SevenDay,
                Some(NOW + 96 * HOUR)
            ),
            [Sample {
                at: NOW - 24 * HOUR,
                percent: 10.0
            }]
        );
        assert!(
            history
                .samples(
                    ProviderId::Codex,
                    "",
                    WindowKind::FiveHour,
                    Some(NOW + 2 * HOUR)
                )
                .is_empty()
        );
        decorate(&mut fresh, Look::default(), &history, NOW);
        assert_eq!(
            (fresh.rows[1].outlook, fresh.rows[1].runs_out_at),
            (Outlook::RunsOut, Some(NOW + 84 * HOUR))
        );
        assert_eq!(
            (fresh.rows[0].outlook, fresh.rows[0].runs_out_at),
            (Outlook::Unknown, None)
        );
    }
    #[test]
    fn every_line_carries_the_even_pace_mark() {
        let mut claude = SnapshotDTO::ok(ProviderId::Claude, NOW);
        claude.five_hour = at(20.0, 4 * HOUR);
        claude.seven_day = at(30.0, 42 * HOUR);
        claude.extra_usage = at(50.0, 24 * HOUR);
        let all = lines(&claude, CompactWindow::Auto);
        let marks: Vec<_> = all.rows.iter().map(|r| r.pace_expected_percent).collect();
        assert_eq!(marks, [Some(20.0), Some(75.0)]);
        let top = all.headline.unwrap();
        assert_eq!(
            (top.kind, top.pace_expected_percent),
            (WindowKind::ExtraUsage, None)
        );
        let mut old = SnapshotDTO::ok(ProviderId::Claude, NOW - HOUR);
        old.five_hour = at(20.0, 4 * HOUR);
        assert_eq!(
            lines(&old, CompactWindow::Auto).rows[0].pace_expected_percent,
            None
        );
        old.five_hour = at(20.0, 3 * HOUR);
        assert_eq!(
            lines(&old, CompactWindow::Auto).rows[0].pace_expected_percent,
            Some(20.0)
        );
        let mut open = SnapshotDTO::ok(ProviderId::Codex, NOW);
        open.five_hour = Some(UsageWindow::new(20.0, None));
        assert_eq!(
            lines(&open, CompactWindow::Auto).rows[0].pace_expected_percent,
            None
        );
        let json = serde_json::to_value(&lines(&claude, CompactWindow::Auto).rows[0]).unwrap();
        assert_eq!(json["paceExpectedPercent"], 20.0);
        let none = serde_json::to_value(&lines(&open, CompactWindow::Auto).rows[0]).unwrap();
        assert!(none.get("paceExpectedPercent").is_none());
    }

    #[test]
    fn detail_lines_carry_the_pace_gap_and_the_trend() {
        let mut snap = SnapshotDTO::ok(ProviderId::Codex, NOW);
        snap.five_hour = at(50.0, 3 * HOUR);
        snap.seven_day = at(30.0, 96 * HOUR);
        snap.monthly = Some(UsageWindow::new(10.0, None));
        let mut history = Pace::default();
        let mut earlier = snap.clone();
        earlier.observed_at = Some(NOW - HOUR);
        earlier.five_hour = at(20.0, 3 * HOUR);
        earlier.seven_day = at(25.0, 96 * HOUR);
        assert!(history.record(&earlier, NOW - HOUR));
        let got = |snap: &SnapshotDTO, now| headline(snap, Look::default(), &history, now);
        let gaps = |lines: &[Headline]| -> Vec<Option<f64>> {
            lines.iter().map(|h| h.pace_delta_percent).collect()
        };
        let points = |lines: &[Headline]| -> Vec<usize> {
            lines.iter().map(|h| h.pace_series.len()).collect()
        };

        let lines = got(&snap, NOW);
        assert_eq!(gaps(&lines.details), [Some(10.0), Some(-12.9), None]);
        assert_eq!(gaps(&lines.rows)[0], Some(10.0));
        assert_eq!(points(&lines.details), [2, 0, 0]);
        assert_eq!(points(&lines.rows), [0, 0]);
        assert!(lines.headline.unwrap().pace_series.is_empty());
        assert_eq!(lines.details[0].pace_series[0].used, 20.0);
        assert_eq!(lines.details[0].pace_series[1].used, 50.0);
        let json = serde_json::to_value(&lines.details[0]).unwrap();
        assert_eq!(json["paceDeltaPercent"], 10.0);
        assert_eq!(json["paceSeries"][1]["elapsed"], 40.0);
        assert_eq!(json["paceSeries"][1]["used"], 50.0);
        let bare = serde_json::to_value(&lines.details[2]).unwrap();
        assert!(bare.get("paceDeltaPercent").is_none() && bare.get("paceSeries").is_none());

        let mut stale = snap.clone();
        stale.stale = true;
        let old = got(&stale, NOW);
        assert_eq!(gaps(&old.details), [None, None, None]);
        assert_eq!(points(&old.details), [2, 0, 0]);

        let past = got(&snap, NOW + 4 * HOUR);
        assert_eq!(gaps(&past.details)[0], None);
        assert_eq!(points(&past.details)[0], 0);

        let mut broken = snap.clone();
        broken.five_hour = at(f64::NAN, 3 * HOUR);
        let nan = got(&broken, NOW);
        assert_eq!((gaps(&nan.details)[0], points(&nan.details)[0]), (None, 0));

        let mut ag = SnapshotDTO::ok(ProviderId::Antigravity, NOW);
        let slot = |group: &str, percent| Slot {
            group: group.into(),
            five_hour: at(percent, 3 * HOUR),
            seven_day: None,
        };
        ag.slots = vec![slot("Gemini Models", 60.0), slot("Other", 20.0)];
        let mut before = ag.clone();
        before.observed_at = Some(NOW - HOUR);
        before.slots = vec![slot("Gemini Models", 30.0), slot("Other", 5.0)];
        let mut groups = Pace::default();
        assert!(groups.record(&before, NOW - HOUR));
        for (group, first) in [("Gemini Models", 30.0), ("Other", 5.0)] {
            let look = Look {
                group: Some(group.into()),
                ..Look::default()
            };
            let lines = headline(&ag, look, &groups, NOW);
            assert_eq!(lines.details[0].pace_series[0].used, first, "{group}");
        }
    }

    #[test]
    fn decorate_fills_the_display_fields() {
        let mut snap = SnapshotDTO::failed(
            ProviderId::Opencode,
            true,
            crate::model::Trouble::auth("signed out"),
        );
        decorate(&mut snap, Look::default(), &Pace::default(), NOW);
        assert_eq!(
            (snap.name.as_str(), snap.short.as_str()),
            ("OpenCode", "OC")
        );
        assert!(snap.headline.is_none() && snap.rows.is_empty() && snap.compact.is_none());
        assert!(snap.blocked_by.is_none() && snap.active_group.is_none());
        assert!(snap.details.is_empty());
    }

    #[test]
    fn a_used_up_longer_limit_blocks_an_open_shorter_one() {
        let mut claude = SnapshotDTO::ok(ProviderId::Claude, NOW);
        claude.five_hour = at(40.0, 2 * HOUR);
        claude.seven_day = at(100.0, 50 * HOUR);
        claude.extra_usage = at(100.0, 300 * HOUR);
        claude.model_weekly = at(100.0, 400 * HOUR);
        let got = lines(&claude, CompactWindow::Auto);
        assert_eq!(
            got.blocked_by,
            Some(BlockedBy {
                kind: WindowKind::SevenDay,
                label: "7d".into(),
                resets_at: Some(NOW + 50 * HOUR),
            })
        );
        assert_eq!(got.details.len(), 4);
        assert_eq!(got.active_group, None);

        claude.five_hour = at(100.0, 2 * HOUR);
        assert_eq!(lines(&claude, CompactWindow::Auto).blocked_by, None);
        claude.five_hour = at(40.0, 2 * HOUR);
        claude.seven_day = at(99.9, 50 * HOUR);
        assert_eq!(lines(&claude, CompactWindow::Auto).blocked_by, None);

        let mut kiro = SnapshotDTO::ok(ProviderId::Kiro, NOW);
        kiro.seven_day = at(30.0, 20 * HOUR);
        kiro.monthly = Some(UsageWindow::new(100.0, None));
        let blocked = lines(&kiro, CompactWindow::Auto).blocked_by.unwrap();
        assert_eq!(
            (blocked.kind, blocked.label.as_str()),
            (WindowKind::Monthly, "Mo")
        );
        assert_eq!(blocked.resets_at, None);

        kiro.five_hour = at(10.0, HOUR);
        kiro.seven_day = at(100.0, 30 * HOUR);
        kiro.monthly = at(100.0, 20 * HOUR);
        let blocked = lines(&kiro, CompactWindow::Auto).blocked_by.unwrap();
        assert_eq!(
            (blocked.kind, blocked.resets_at),
            (WindowKind::SevenDay, Some(NOW + 30 * HOUR))
        );
    }

    #[test]
    fn the_chosen_antigravity_group_is_used_until_it_disappears() {
        let mut ag = SnapshotDTO::ok(ProviderId::Antigravity, NOW);
        ag.slots = vec![
            Slot {
                group: "Gemini Models".into(),
                five_hour: at(90.0, 4 * HOUR),
                seven_day: at(100.0, 120 * HOUR),
            },
            Slot {
                group: "Claude and GPT models".into(),
                five_hour: at(20.0, 2 * HOUR),
                seven_day: None,
            },
        ];
        let auto = lines(&ag, CompactWindow::Auto);
        assert_eq!(auto.active_group.as_deref(), Some("Gemini Models"));
        assert_eq!(auto.blocked_by.unwrap().kind, WindowKind::SevenDay);
        assert_eq!(auto.details.len(), 2);

        let look = |group: Option<&str>| Look {
            group: group.map(Into::into),
            ..Look::default()
        };
        let chosen = headline(
            &ag,
            look(Some("Claude and GPT models")),
            &Pace::default(),
            NOW,
        );
        assert_eq!(
            chosen.active_group.as_deref(),
            Some("Claude and GPT models")
        );
        assert_eq!(chosen.headline.unwrap().name, "AG·3P");
        assert_eq!(chosen.rows.len(), 1);
        assert_eq!(chosen.compact.unwrap().name, "AG·3P");
        assert_eq!(chosen.blocked_by, None);
        assert_eq!(chosen.details.len(), 1);

        let gone = headline(&ag, look(Some("Retired group")), &Pace::default(), NOW);
        assert_eq!(gone.active_group.as_deref(), Some("Gemini Models"));
        assert!(gone.blocked_by.is_some());

        let mut codex = SnapshotDTO::ok(ProviderId::Codex, NOW);
        codex.five_hour = at(10.0, HOUR);
        let other = headline(&codex, look(Some("Gemini Models")), &Pace::default(), NOW);
        assert_eq!(other.headline.unwrap().name, "Codex");
    }

    #[test]
    fn lines_carry_a_fresh_reset_and_the_urgent_time() {
        let mut codex = SnapshotDTO::ok(ProviderId::Codex, NOW);
        codex.five_hour = at(2.0, 5 * HOUR);
        codex.five_hour.as_mut().unwrap().reset_seen_at = Some(NOW - 5 * 60_000);
        codex.seven_day = at(60.0, 120 * HOUR);
        let rows = lines(&codex, CompactWindow::Auto).rows;
        assert_eq!(
            (
                rows[0].runs_out_at,
                rows[0].urgent_at,
                rows[0].reset_seen_at
            ),
            (None, None, Some(NOW - 5 * 60_000))
        );
        assert_eq!(
            (
                rows[1].runs_out_at,
                rows[1].urgent_at,
                rows[1].reset_seen_at
            ),
            (
                Some(NOW + 32 * HOUR),
                Some(NOW + 15 * HOUR + 12 * 60_000),
                None
            )
        );

        let late = headline(&codex, Look::default(), &Pace::default(), NOW + 10 * 60_000);
        assert_eq!(late.rows[0].reset_seen_at, None);
        codex.five_hour.as_mut().unwrap().used_percent = 80.0;
        let warned = lines(&codex, CompactWindow::Auto).rows;
        assert_eq!(
            (warned[0].level, warned[0].reset_seen_at),
            (Level::Warn, None)
        );
    }
}
