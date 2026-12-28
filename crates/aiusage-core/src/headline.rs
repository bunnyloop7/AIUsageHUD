use crate::model::{ProviderId, SnapshotDTO, UsageWindow, WindowKind};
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

fn group_name(group: &str) -> &'static str {
    if group.to_lowercase().contains("gemini") {
        "AG·Gem"
    } else {
        "AG·3P"
    }
}

type Limit<'a> = (WindowKind, &'a UsageWindow);

fn fullest<'a>(limits: &[Limit<'a>]) -> Option<Limit<'a>> {
    limits.iter().copied().fold(None, |best, next| match best {
        Some(b) if next.1.used_percent <= b.1.used_percent => Some(b),
        _ => Some(next),
    })
}

fn present(limits: &[Limit], name: &str, short: &str, th: Thresholds) -> Vec<Headline> {
    limits
        .iter()
        .map(|&(kind, w)| {
            let percent = if w.used_percent.is_finite() {
                w.used_percent.clamp(0.0, 100.0)
            } else {
                0.0
            };
            Headline {
                name: name.to_string(),
                short: short.to_string(),
                kind,
                label: kind_label(kind).to_string(),
                percent,
                resets_at: w.resets_at,
                level: th.level(percent),
            }
        })
        .collect()
}

fn pair<'a>(five: &'a Option<UsageWindow>, seven: &'a Option<UsageWindow>) -> Vec<Limit<'a>> {
    [(WindowKind::FiveHour, five), (WindowKind::SevenDay, seven)]
        .into_iter()
        .filter_map(|(k, w)| w.as_ref().map(|w| (k, w)))
        .collect()
}

pub fn headline(snap: &SnapshotDTO, th: Thresholds) -> (Option<Headline>, Vec<Headline>) {
    let (name, limits) = if snap.provider == ProviderId::Antigravity && !snap.slots.is_empty() {
        let mut best: Option<(&str, Vec<Limit>, f64)> = None;
        for slot in &snap.slots {
            let limits = pair(&slot.five_hour, &slot.seven_day);
            if let Some((_, w)) = fullest(&limits)
                && best.as_ref().is_none_or(|(_, _, p)| w.used_percent > *p)
            {
                best = Some((group_name(&slot.group), limits, w.used_percent));
            }
        }
        match best {
            Some((name, limits, _)) => (name, limits),
            None => (tool_name(snap.provider), Vec::new()),
        }
    } else {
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
        (tool_name(snap.provider), limits)
    };
    let short = short_name(snap.provider);
    let top = fullest(&limits).map(|l| present(&[l], name, short, th).remove(0));
    let rows = present(&limits[..limits.len().min(2)], name, short, th);
    (top, rows)
}

pub fn decorate(snap: &mut SnapshotDTO, th: Thresholds) {
    snap.name = tool_name(snap.provider).to_string();
    (snap.headline, snap.rows) = headline(snap, th);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Slot;

    fn window(p: f64) -> Option<UsageWindow> {
        Some(UsageWindow::new(p, Some(1_000)))
    }

    fn summary(h: &Headline) -> (String, &str, f64, Level) {
        (h.name.clone(), h.label.as_str(), h.percent, h.level)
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
        let th = Thresholds::default();
        let mut claude = SnapshotDTO::ok(ProviderId::Claude, 0);
        claude.five_hour = window(10.0);
        claude.seven_day = window(20.0);
        claude.model_weekly = window(95.0);
        let (top, rows) = headline(&claude, th);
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
        assert_eq!(headline(&tie, th).0.unwrap().kind, WindowKind::FiveHour);

        let mut kiro = SnapshotDTO::ok(ProviderId::Kiro, 0);
        kiro.monthly = window(130.0);
        let (top, rows) = headline(&kiro, th);
        assert_eq!(
            summary(&top.unwrap()),
            ("Kiro".into(), "Mo", 100.0, Level::Blocked)
        );
        assert_eq!(rows.len(), 1);

        let mut partial = SnapshotDTO::ok(ProviderId::Claude, 0);
        partial.seven_day = window(5.0);
        partial.extra_usage = window(7.0);
        partial.monthly = window(9.0);
        let kinds: Vec<_> = headline(&partial, th).1.iter().map(|r| r.kind).collect();
        assert_eq!(kinds, [WindowKind::SevenDay, WindowKind::ExtraUsage]);

        let empty = SnapshotDTO::ok(ProviderId::Opencode, 0);
        assert_eq!(headline(&empty, th), (None, Vec::new()));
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
        let (top, rows) = headline(&ag, Thresholds::default());
        let top = top.unwrap();
        assert_eq!(summary(&top), ("AG·3P".into(), "7d", 55.0, Level::Normal));
        assert_eq!(top.short, "AG");
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].name, "AG·3P");

        ag.slots[0].five_hour = window(91.0);
        let (top, rows) = headline(&ag, Thresholds::default());
        assert_eq!(
            summary(&top.unwrap()),
            ("AG·Gem".into(), "5h", 91.0, Level::Danger)
        );
        assert_eq!(
            rows.iter().map(|r| r.percent).collect::<Vec<_>>(),
            [91.0, 20.0]
        );
    }

    #[test]
    fn decorate_fills_the_display_fields() {
        let mut snap = SnapshotDTO::failed(
            ProviderId::Opencode,
            true,
            crate::model::Trouble::auth("signed out"),
        );
        decorate(&mut snap, Thresholds::default());
        assert_eq!(snap.name, "OpenCode");
        assert!(snap.headline.is_none() && snap.rows.is_empty());
    }
}
