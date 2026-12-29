use crate::model::{ProviderId, SnapshotDTO, Status, UsageWindow, WindowKind};
use crate::pace;

const LEAD: f64 = 1.2;
const SOFT_FIVE_HOUR: f64 = 50.0;
const MIN_TIME_LEFT: f64 = 0.05;
const MIN_FIVE_HOUR_FACTOR: f64 = 0.1;

#[derive(Clone, Copy)]
struct Live {
    used: f64,
    resets_at: Option<i64>,
}

fn live(w: &UsageWindow, now: i64) -> Live {
    match w.resets_at {
        Some(r) if r <= now => Live {
            used: 0.0,
            resets_at: None,
        },
        resets_at => Live {
            used: w.used_percent,
            resets_at,
        },
    }
}

fn headroom(kind: WindowKind, w: Live, now: i64) -> f64 {
    let remaining = (100.0 - w.used).clamp(0.0, 100.0) / 100.0;
    let time = w
        .resets_at
        .and_then(|r| {
            pace::period(kind, r)
                .filter(|&s| s > 0)
                .map(|s| ((r - now) as f64 / s as f64).clamp(MIN_TIME_LEFT, 1.0))
        })
        .unwrap_or(1.0);
    remaining / time
}

fn group_score(
    five: Option<&UsageWindow>,
    seven: Option<&UsageWindow>,
    monthly: Option<&UsageWindow>,
    warn_at: f64,
    now: i64,
) -> f64 {
    let limits: Vec<(WindowKind, Live)> = [
        (WindowKind::Monthly, monthly),
        (WindowKind::SevenDay, seven),
        (WindowKind::FiveHour, five),
    ]
    .into_iter()
    .filter_map(|(k, w)| w.map(|w| (k, live(w, now))))
    .collect();
    let Some(&(kind, longest)) = limits.first() else {
        return 0.0;
    };
    if limits
        .iter()
        .any(|(_, w)| w.used.is_nan() || w.used >= warn_at)
    {
        return 0.0;
    }
    let mut score = headroom(kind, longest, now);
    if kind != WindowKind::FiveHour
        && let Some(&(_, short)) = limits.iter().find(|(k, _)| *k == WindowKind::FiveHour)
        && short.used > SOFT_FIVE_HOUR
    {
        score *= ((100.0 - short.used) / SOFT_FIVE_HOUR).clamp(MIN_FIVE_HOUR_FACTOR, 1.0);
    }
    score
}

fn healthy(snap: &SnapshotDTO) -> bool {
    snap.status == Status::Ok && !snap.stale && snap.has_usage()
}

fn slot_peak(slot: &crate::model::Slot, now: i64) -> f64 {
    [slot.five_hour.as_ref(), slot.seven_day.as_ref()]
        .into_iter()
        .flatten()
        .map(|w| live(w, now).used)
        .fold(f64::NEG_INFINITY, f64::max)
}

fn score(snap: &SnapshotDTO, warn_at: f64, now: i64) -> f64 {
    if snap.provider == ProviderId::Antigravity && !snap.slots.is_empty() {
        let slot = snap
            .active_group
            .as_deref()
            .and_then(|g| snap.slots.iter().find(|s| s.group == g))
            .or_else(|| {
                snap.slots
                    .iter()
                    .fold(None, |best: Option<&crate::model::Slot>, next| match best {
                        Some(b) if slot_peak(next, now) <= slot_peak(b, now) => best,
                        _ => Some(next),
                    })
            });
        return slot.map_or(0.0, |s| {
            group_score(
                s.five_hour.as_ref(),
                s.seven_day.as_ref(),
                None,
                warn_at,
                now,
            )
        });
    }
    group_score(
        snap.five_hour.as_ref(),
        snap.seven_day.as_ref(),
        snap.monthly.as_ref(),
        warn_at,
        now,
    )
}

pub fn recommend_next(snaps: &[SnapshotDTO], warn_at: f64, now: i64) -> Option<ProviderId> {
    let scored: Vec<(ProviderId, f64)> = snaps
        .iter()
        .filter(|s| healthy(s))
        .map(|s| (s.provider, score(s, warn_at, now)))
        .collect();
    if scored.len() < 2 {
        return None;
    }
    let (best_at, &(winner, best)) = scored.iter().enumerate().fold(
        None,
        |top: Option<(usize, &(ProviderId, f64))>, (i, next)| match top {
            Some((_, t)) if next.1 <= t.1 => top,
            _ => Some((i, next)),
        },
    )?;
    let second = scored
        .iter()
        .enumerate()
        .filter(|&(i, _)| i != best_at)
        .map(|(_, s)| s.1)
        .fold(0.0, f64::max);
    (best > 0.0 && (second == 0.0 || best >= second * LEAD)).then_some(winner)
}

pub fn apply_recommendations(snaps: &mut [SnapshotDTO], warn_at: f64, now: i64) {
    let winner = recommend_next(snaps, warn_at, now);
    for s in snaps {
        s.recommended_next = Some(s.provider) == winner;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Slot, Trouble};

    const NOW: i64 = 1_800_000_000_000;
    const HOUR: i64 = 3_600_000;
    const WEEK: i64 = 7 * 24 * HOUR;

    fn snap(provider: ProviderId, five: Option<f64>, seven: Option<f64>) -> SnapshotDTO {
        let mut s = SnapshotDTO::ok(provider, NOW);
        s.five_hour = five.map(|p| UsageWindow::new(p, Some(NOW + 5 * HOUR)));
        s.seven_day = seven.map(|p| UsageWindow::new(p, Some(NOW + WEEK)));
        s
    }

    fn pick(list: &[SnapshotDTO]) -> Option<ProviderId> {
        recommend_next(list, 75.0, NOW)
    }

    #[test]
    fn fewer_than_two_healthy_tools_recommend_nothing() {
        assert_eq!(pick(&[]), None);
        assert_eq!(
            pick(&[snap(ProviderId::Codex, Some(10.0), Some(10.0))]),
            None
        );
        let mut stale = snap(ProviderId::Claude, Some(80.0), Some(80.0));
        stale.stale = true;
        let failed = SnapshotDTO::failed(ProviderId::Kiro, true, Trouble::transient("x"));
        let empty = SnapshotDTO::ok(ProviderId::Opencode, NOW);
        let list = [
            snap(ProviderId::Codex, Some(10.0), Some(10.0)),
            stale,
            failed,
            empty,
        ];
        assert_eq!(pick(&list), None);
    }

    #[test]
    fn the_winner_needs_a_clear_lead() {
        let close = [
            snap(ProviderId::Claude, Some(10.0), Some(40.0)),
            snap(ProviderId::Codex, Some(10.0), Some(30.0)),
        ];
        assert_eq!(pick(&close), None);
        let clear = [
            snap(ProviderId::Claude, Some(10.0), Some(50.0)),
            snap(ProviderId::Codex, Some(10.0), Some(30.0)),
        ];
        assert_eq!(pick(&clear), Some(ProviderId::Codex));
        let tie = [
            snap(ProviderId::Claude, Some(10.0), Some(20.0)),
            snap(ProviderId::Codex, Some(10.0), Some(20.0)),
        ];
        assert_eq!(pick(&tie), None);
        let mut list = clear.to_vec();
        apply_recommendations(&mut list, 75.0, NOW);
        assert_eq!(
            list.iter().map(|s| s.recommended_next).collect::<Vec<_>>(),
            [false, true]
        );
        apply_recommendations(&mut list[..1], 75.0, NOW);
        assert!(!list[0].recommended_next);
    }

    #[test]
    fn warned_or_blocked_tools_cannot_win() {
        let warned = [
            snap(ProviderId::Claude, Some(10.0), Some(75.0)),
            snap(ProviderId::Codex, Some(10.0), Some(70.0)),
        ];
        assert_eq!(pick(&warned), Some(ProviderId::Codex));
        let blocked = [
            snap(ProviderId::Claude, Some(100.0), Some(5.0)),
            snap(ProviderId::Codex, Some(10.0), Some(60.0)),
        ];
        assert_eq!(pick(&blocked), Some(ProviderId::Codex));
        let both = [
            snap(ProviderId::Claude, Some(100.0), Some(5.0)),
            snap(ProviderId::Codex, Some(80.0), Some(10.0)),
        ];
        assert_eq!(pick(&both), None);
        let mut extra = snap(ProviderId::Claude, Some(5.0), Some(5.0));
        extra.extra_usage = Some(UsageWindow::new(100.0, Some(NOW + HOUR)));
        extra.model_weekly = Some(UsageWindow::new(100.0, Some(NOW + HOUR)));
        let ignored = [extra, snap(ProviderId::Codex, Some(10.0), Some(60.0))];
        assert_eq!(pick(&ignored), Some(ProviderId::Claude));
    }

    #[test]
    fn a_busy_five_hour_limit_lowers_the_score() {
        let calm = snap(ProviderId::Claude, Some(10.0), Some(20.0));
        let busy = snap(ProviderId::Claude, Some(70.0), Some(20.0));
        let (a, b) = (score(&calm, 75.0, NOW), score(&busy, 75.0, NOW));
        assert!((a - 0.8).abs() < 1e-9 && (b - 0.48).abs() < 1e-9, "{a} {b}");
        let list = [busy, snap(ProviderId::Codex, Some(10.0), Some(30.0))];
        assert_eq!(pick(&list), Some(ProviderId::Codex));
        let only_five = snap(ProviderId::Kiro, Some(60.0), None);
        assert!((score(&only_five, 75.0, NOW) - 0.4).abs() < 1e-9);
    }

    #[test]
    fn a_reset_that_is_close_counts_as_more_headroom() {
        let mut soon = snap(ProviderId::Claude, None, Some(50.0));
        soon.seven_day = Some(UsageWindow::new(50.0, Some(NOW + WEEK / 4)));
        assert!((score(&soon, 75.0, NOW) - 2.0).abs() < 1e-9);
        let mut gone = snap(ProviderId::Claude, None, Some(70.0));
        gone.seven_day = Some(UsageWindow::new(70.0, Some(NOW - 1)));
        assert!((score(&gone, 75.0, NOW) - 1.0).abs() < 1e-9);
        let mut monthly = SnapshotDTO::ok(ProviderId::Kiro, NOW);
        monthly.monthly = Some(UsageWindow::new(10.0, None));
        monthly.five_hour = Some(UsageWindow::new(90.0, None));
        assert_eq!(score(&monthly, 75.0, NOW), 0.0);
        monthly.five_hour = None;
        assert!((score(&monthly, 75.0, NOW) - 0.9).abs() < 1e-9);
    }

    #[test]
    fn antigravity_scores_its_displayed_group() {
        let mut ag = SnapshotDTO::ok(ProviderId::Antigravity, NOW);
        ag.slots = vec![
            Slot {
                group: "Gemini Models".into(),
                five_hour: Some(UsageWindow::new(100.0, Some(NOW + HOUR))),
                seven_day: Some(UsageWindow::new(5.0, Some(NOW + WEEK))),
            },
            Slot {
                group: "Claude and GPT models".into(),
                five_hour: Some(UsageWindow::new(10.0, Some(NOW + HOUR))),
                seven_day: Some(UsageWindow::new(20.0, Some(NOW + WEEK))),
            },
        ];
        assert_eq!(score(&ag, 75.0, NOW), 0.0);
        assert_eq!(
            pick(&[snap(ProviderId::Codex, Some(10.0), Some(60.0)), ag.clone()]),
            Some(ProviderId::Codex)
        );
        ag.active_group = Some("Claude and GPT models".into());
        assert!((score(&ag, 75.0, NOW) - 0.8).abs() < 1e-9);
        assert_eq!(
            pick(&[snap(ProviderId::Codex, Some(10.0), Some(60.0)), ag.clone()]),
            Some(ProviderId::Antigravity)
        );
        ag.slots[1].seven_day = Some(UsageWindow::new(90.0, Some(NOW + WEEK)));
        assert_eq!(score(&ag, 75.0, NOW), 0.0);
    }
}
