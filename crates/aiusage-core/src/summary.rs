use crate::config::{Display, ResetFormat};
use crate::headline::{Headline, kind_label, tool_name};
use crate::model::{
    Amount, BlockedBy, ProviderId, SnapshotDTO, Status, TroubleSeverity, UsageWindow, WindowKind,
};
use crate::pace::Outlook;
use crate::providers::login_command;
use crate::redact;
use jiff::tz::TimeZone;
use serde_json::Value;
use std::sync::OnceLock;

const STRINGS: &str = include_str!("../../../apps/desktop/src/strings.json");
const MINUTE: i64 = 60_000;

fn table() -> &'static Value {
    static TABLE: OnceLock<Value> = OnceLock::new();
    TABLE.get_or_init(|| serde_json::from_str(STRINGS).unwrap_or(Value::Null))
}

struct Words {
    lang: &'static str,
}

impl Words {
    fn new(lang: &str) -> Words {
        Words {
            lang: if lang.trim().to_ascii_lowercase().starts_with("ko") {
                "ko"
            } else {
                "en"
            },
        }
    }

    fn t(&self, key: &str, values: &[&str]) -> String {
        let raw = table()[self.lang][key]
            .as_str()
            .or_else(|| table()["en"][key].as_str())
            .unwrap_or(key);
        let mut out = raw.to_string();
        for (slot, value) in ["{t}", "{u}", "{v}"].into_iter().zip(values) {
            out = out.replacen(slot, value, 1);
        }
        out
    }
}

pub fn format_countdown(ms: i64) -> String {
    let total = (ms / MINUTE).max(0);
    let (days, hours, minutes) = (total / 1440, (total % 1440) / 60, total % 60);
    if days > 0 {
        format!("{days}d{hours}h")
    } else if hours > 0 {
        format!("{hours}h{minutes:02}")
    } else {
        format!("{minutes}m")
    }
}

fn format_age(ms: i64) -> String {
    let total = (ms / MINUTE).max(0);
    if total < 60 {
        format!("{total}m")
    } else if total < 1440 {
        format!("{}h", total / 60)
    } else {
        format!("{}d", total / 1440)
    }
}

fn format_clock(at: i64, tz: &TimeZone) -> String {
    jiff::Timestamp::from_millisecond(at)
        .map(|ts| {
            ts.to_zoned_datetime(tz.clone())
                .strftime("%Y-%m-%d %H:%M")
                .to_string()
        })
        .unwrap_or_default()
}

fn grouped(value: f64) -> String {
    let hundredths = (value.abs() * 100.0).round() as u64;
    let (whole, cents) = (hundredths / 100, hundredths % 100);
    let digits = whole.to_string();
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(c);
    }
    if cents > 0 {
        let frac = format!("{cents:02}");
        out.push('.');
        out.push_str(frac.trim_end_matches('0'));
    }
    if value < 0.0 && hundredths > 0 {
        out.insert(0, '-');
    }
    out
}

pub fn format_amount(amount: Amount) -> String {
    format!("{} / {}", grouped(amount.used), grouped(amount.total))
}

pub fn percent_number(percent: f64) -> String {
    if percent > 0.0 && percent < 1.0 {
        "<1".to_string()
    } else if percent > 99.0 && percent < 100.0 {
        ">99".to_string()
    } else {
        (percent.round() as i64).to_string()
    }
}

fn shown(used: f64, display: Display) -> String {
    let clamped = if used.is_finite() {
        used.clamp(0.0, 100.0)
    } else {
        0.0
    };
    let value = match display {
        Display::Used => clamped,
        Display::Remaining => 100.0 - clamped,
    };
    format!("{}%", percent_number(value))
}

fn reason_key(snap: &SnapshotDTO) -> &'static str {
    if snap.locked {
        return "err.locked";
    }
    match (snap.status, snap.trouble_severity) {
        (Status::Unsupported, _) => "err.unsupported",
        (Status::NoData, _) => "err.nodata",
        (_, Some(TroubleSeverity::Auth)) => "err.auth",
        (Status::Setup, _) | (_, Some(TroubleSeverity::Setup)) => "err.setup",
        _ => "err.transient",
    }
}

struct Ctx<'a> {
    words: Words,
    display: Display,
    reset: ResetFormat,
    now: i64,
    tz: &'a TimeZone,
}

impl Ctx<'_> {
    fn when(&self, at: i64) -> String {
        match self.reset {
            ResetFormat::Countdown => self
                .words
                .t("ui.resets", &[&format_countdown(at - self.now)]),
            ResetFormat::Datetime => self.words.t("ui.resetsAt", &[&format_clock(at, self.tz)]),
        }
    }

    fn blocked(&self, b: &BlockedBy) -> String {
        match b.resets_at.filter(|&r| r > self.now) {
            Some(at) => self.words.t(
                "ui.blockedBy.at",
                &[
                    &b.label,
                    &format_countdown(at - self.now),
                    &format_clock(at, self.tz),
                ],
            ),
            None => self.words.t("ui.blockedBy", &[&b.label]),
        }
    }

    fn outlook(&self, h: &Headline) -> Option<String> {
        if h.kind == WindowKind::FiveHour {
            return None;
        }
        match h.outlook {
            Outlook::RunsOut => h.runs_out_at.filter(|&at| at > self.now).map(|at| {
                self.words
                    .t("ui.outlook.soon", &[&format_countdown(at - self.now)])
            }),
            Outlook::Safe => Some(self.words.t("summary.safe", &[])),
            Outlook::Exhausted => Some(self.words.t("level.blocked", &[])),
            Outlook::Unknown => None,
        }
    }

    fn line(
        &self,
        label: String,
        kind: WindowKind,
        w: &UsageWindow,
        detail: Option<&Headline>,
    ) -> String {
        let key = match self.display {
            Display::Used => "ui.used",
            Display::Remaining => "ui.left",
        };
        let mut parts = vec![format!(
            "{label} {}",
            self.words.t(key, &[&shown(w.used_percent, self.display)])
        )];
        parts.extend(w.amount.map(format_amount));
        parts.extend(w.resets_at.filter(|&r| r > self.now).map(|r| self.when(r)));
        parts.extend(
            detail
                .filter(|h| h.kind == kind)
                .and_then(|h| self.outlook(h)),
        );
        parts.join(" · ")
    }
}

fn scoped(words: &Words, kind: WindowKind, w: &UsageWindow) -> String {
    let base = kind_label(kind).to_string();
    let scope = match kind {
        WindowKind::ModelWeekly => w.label.clone(),
        WindowKind::ExtraUsage => Some(words.t("ui.extra", &[])),
        _ => None,
    };
    match scope.filter(|s| !s.trim().is_empty()) {
        Some(s) => format!("{base} {}", s.trim()),
        None => base,
    }
}

pub fn format_summary(
    snap: &SnapshotDTO,
    display: Display,
    reset_format: ResetFormat,
    lang: &str,
    now: i64,
) -> String {
    format_summary_in(snap, display, reset_format, lang, now, &TimeZone::system())
}

pub fn format_summary_in(
    snap: &SnapshotDTO,
    display: Display,
    reset_format: ResetFormat,
    lang: &str,
    now: i64,
    tz: &TimeZone,
) -> String {
    let ctx = Ctx {
        words: Words::new(lang),
        display,
        reset: reset_format,
        now,
        tz,
    };
    let w = &ctx.words;
    let active = snap
        .active_group
        .as_deref()
        .filter(|g| snap.slots.iter().any(|s| s.group == *g))
        .or_else(|| snap.slots.first().map(|s| s.group.as_str()))
        .filter(|_| snap.provider == ProviderId::Antigravity);
    let mut head = tool_name(snap.provider).to_string();
    if let Some(group) = active {
        head = format!("{head} · {group}");
    }
    let mut header = vec![head];
    let troubled = snap.trouble.is_some() || snap.locked || snap.status != Status::Ok;
    if !snap.has_usage() && troubled {
        header.push(w.t(reason_key(snap), &[]));
    }
    if snap.stale
        && let Some(at) = snap.observed_at
    {
        header.push(w.t("ui.updated", &[&format_age(now - at)]));
    }
    if snap.recommended_next {
        header.push(format!("★ {}", w.t("ui.recommended", &[])));
    }
    let mut lines = vec![header.join(" · ")];
    if let Some(b) = &snap.blocked_by {
        lines.push(ctx.blocked(b));
    }
    let detail = |kind: WindowKind| snap.details.iter().find(|h| h.kind == kind);
    if snap.provider == ProviderId::Antigravity && !snap.slots.is_empty() {
        let mut slots: Vec<_> = snap.slots.iter().collect();
        slots.sort_by_key(|s| Some(s.group.as_str()) != active);
        for slot in slots {
            let own = Some(slot.group.as_str()) == active;
            for (kind, win) in [
                (WindowKind::FiveHour, &slot.five_hour),
                (WindowKind::SevenDay, &slot.seven_day),
            ] {
                let Some(win) = win else {
                    continue;
                };
                let label = if own {
                    kind_label(kind).to_string()
                } else {
                    format!("{} {}", slot.group, kind_label(kind))
                };
                lines.push(ctx.line(label, kind, win, detail(kind).filter(|_| own)));
            }
        }
    } else {
        for (kind, win) in [
            (WindowKind::FiveHour, &snap.five_hour),
            (WindowKind::SevenDay, &snap.seven_day),
            (WindowKind::ModelWeekly, &snap.model_weekly),
            (WindowKind::Monthly, &snap.monthly),
            (WindowKind::ExtraUsage, &snap.extra_usage),
        ] {
            if let Some(win) = win {
                lines.push(ctx.line(scoped(w, kind, win), kind, win, detail(kind)));
            }
        }
    }
    if troubled {
        let reason = w.t(reason_key(snap), &[]);
        let trouble = snap
            .trouble
            .as_deref()
            .map(|t| redact::redact(t.trim()))
            .filter(|t| !t.is_empty());
        lines.push(match trouble {
            Some(t) if snap.has_usage() || !lines[0].ends_with(&reason) => format!("{reason}: {t}"),
            Some(t) => t,
            None if snap.has_usage() => reason,
            None => String::new(),
        });
        if snap.locked {
            lines.push(w.t("hint.locked", &[]));
        } else if snap.trouble_severity == Some(TroubleSeverity::Auth) {
            lines.push(w.t("summary.signIn", &[&login_command(snap.provider)]));
        } else if snap.trouble_severity == Some(TroubleSeverity::Setup)
            || snap.status == Status::Setup
            || !snap.installed
        {
            lines.push(w.t("hint.setup", &[]));
        }
    }
    lines.retain(|l| !l.is_empty());
    lines.join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::headline::{Look, decorate};
    use crate::model::{Slot, Trouble};
    use crate::pace::Pace;

    const NOW: i64 = 1_798_454_734_000;
    const HOUR: i64 = 3_600_000;

    fn summary(snap: &SnapshotDTO, display: Display, reset: ResetFormat, lang: &str) -> String {
        format_summary_in(snap, display, reset, lang, NOW, &TimeZone::UTC)
    }

    fn decorated(mut snap: SnapshotDTO) -> SnapshotDTO {
        decorate(&mut snap, Look::default(), &Pace::default(), NOW);
        snap
    }

    #[test]
    fn numbers_and_times_are_written_the_same_way_as_the_hud() {
        assert_eq!(format_countdown((3 * 60 + 5) * 60_000 + 30_000), "3h05");
        assert_eq!(
            format_countdown((13 * 1440 + 21 * 60 + 7) * 60_000),
            "13d21h"
        );
        assert_eq!(format_countdown(-5), "0m");
        assert_eq!(
            format_amount(Amount {
                used: 2989.0,
                total: 10000.0
            }),
            "2,989 / 10,000"
        );
        assert_eq!(
            format_amount(Amount {
                used: 12.5,
                total: 1_234_567.25
            }),
            "12.5 / 1,234,567.25"
        );
        assert_eq!(format_clock(NOW, &TimeZone::UTC), "2026-12-28 10:45");
    }

    #[test]
    fn kiro_credits_and_every_limit_are_listed_in_english_and_korean() {
        let mut kiro = SnapshotDTO::ok(ProviderId::Kiro, NOW);
        kiro.monthly = Some(UsageWindow {
            amount: Some(Amount {
                used: 2989.0,
                total: 10000.0,
            }),
            ..UsageWindow::new(29.89, Some(NOW + 72 * HOUR + 5 * 60_000))
        });
        kiro.recommended_next = true;
        let kiro = decorated(kiro);
        assert_eq!(
            summary(&kiro, Display::Used, ResetFormat::Countdown, "en"),
            "Kiro · ★ Recommended next tool\nMo 30% used · 2,989 / 10,000 · Resets in 3d0h · lasts until the reset"
        );
        assert_eq!(
            summary(&kiro, Display::Remaining, ResetFormat::Datetime, "ko-KR"),
            "Kiro · ★ 다음 추천 도구\nMo 70% 남음 · 2,989 / 10,000 · 리셋 2026-12-31 10:50 · 리셋까지 여유"
        );

        let mut claude = SnapshotDTO::ok(ProviderId::Claude, NOW);
        claude.five_hour = Some(UsageWindow::new(20.0, Some(NOW + 2 * HOUR)));
        claude.seven_day = Some(UsageWindow::new(80.0, Some(NOW + 120 * HOUR)));
        claude.model_weekly = Some(UsageWindow {
            label: Some("Sonnet".into()),
            ..UsageWindow::new(40.0, Some(NOW + 144 * HOUR))
        });
        claude.extra_usage = Some(UsageWindow::new(10.0, None));
        let text = summary(
            &decorated(claude),
            Display::Used,
            ResetFormat::Countdown,
            "en",
        );
        let lines: Vec<&str> = text.lines().collect();
        assert_eq!(lines[0], "Claude");
        assert_eq!(lines[1], "5h 20% used · Resets in 2h00");
        assert!(
            lines[2].starts_with("7d 80% used · Resets in 5d0h"),
            "{text}"
        );
        assert!(lines[3].starts_with("7d Sonnet 40% used"), "{text}");
        assert_eq!(lines[4], "Mo Extra 10% used");
        assert_eq!(lines.len(), 5);
    }

    #[test]
    fn a_blocking_limit_and_the_other_groups_are_named() {
        let mut ag = SnapshotDTO::ok(ProviderId::Antigravity, NOW);
        ag.slots = vec![
            Slot {
                group: "Gemini Models".into(),
                five_hour: Some(UsageWindow::new(90.0, Some(NOW + 4 * HOUR))),
                seven_day: Some(UsageWindow::new(100.0, Some(NOW + 120 * HOUR))),
            },
            Slot {
                group: "Claude and GPT models".into(),
                five_hour: Some(UsageWindow::new(20.0, Some(NOW + 2 * HOUR))),
                seven_day: None,
            },
        ];
        let ag = decorated(ag);
        assert_eq!(
            summary(&ag, Display::Used, ResetFormat::Countdown, "en"),
            [
                "Antigravity · Gemini Models",
                "Blocked by the used-up 7d limit for 5d0h more (until 2027-01-02 10:45)",
                "5h 90% used · Resets in 4h00",
                "7d 100% used · Resets in 5d0h · Used up",
                "Claude and GPT models 5h 20% used · Resets in 2h00",
            ]
            .join("\n")
        );
        let ko = summary(&ag, Display::Used, ResetFormat::Countdown, "ko");
        assert!(ko.lines().nth(1).unwrap().contains("7d 한도"), "{ko}");
    }

    #[test]
    fn troubles_are_redacted_and_say_how_to_sign_in() {
        let mut out = SnapshotDTO::failed(
            ProviderId::Opencode,
            true,
            Trouble::auth(
                "not signed in for me@example.com, see /Users/me/.config/opencode/auth.json",
            ),
        );
        out = decorated(out);
        let text = summary(&out, Display::Used, ResetFormat::Countdown, "en");
        assert_eq!(
            text,
            "OpenCode · Sign-in needed\nnot signed in for [email], see <path>\nSign in: opencode auth login"
        );
        let ko = summary(&out, Display::Used, ResetFormat::Countdown, "ko");
        assert!(ko.ends_with("로그인: opencode auth login"), "{ko}");
        assert!(!ko.contains("/Users") && !text.contains("me@"));

        let mut stale = SnapshotDTO::ok(ProviderId::Codex, NOW - 12 * 60_000);
        stale.five_hour = Some(UsageWindow::new(2.0, Some(NOW + HOUR)));
        stale.stale = true;
        stale.note(Trouble::transient("codex app-server timed out"));
        let text = summary(
            &decorated(stale),
            Display::Used,
            ResetFormat::Countdown,
            "en",
        );
        assert_eq!(
            text,
            "Codex · Updated 12m ago\n5h 2% used · Resets in 1h00\nTemporary error: codex app-server timed out"
        );

        let mut locked = SnapshotDTO::failed(ProviderId::Kiro, true, Trouble::transient("odd"));
        locked.locked = true;
        let text = summary(&locked, Display::Used, ResetFormat::Countdown, "en");
        assert_eq!(
            text,
            "Kiro · Auto refresh paused\nodd\nAutomatic checks are paused because they may be handled as a model request"
        );
        let missing = SnapshotDTO::failed(
            ProviderId::Claude,
            false,
            Trouble::setup("claude not found"),
        );
        let text = summary(&missing, Display::Used, ResetFormat::Countdown, "en");
        assert!(
            text.ends_with("Install it or set its program path in Settings"),
            "{text}"
        );
    }

    #[test]
    fn zero_and_a_hundred_percent_are_written_only_at_the_exact_ends() {
        for (used, as_used, as_left) in [
            (0.0, "0%", "100%"),
            (0.4, "<1%", ">99%"),
            (0.9, "<1%", ">99%"),
            (1.0, "1%", "99%"),
            (42.5, "43%", "58%"),
            (99.0, "99%", "1%"),
            (99.4, ">99%", "<1%"),
            (99.6, ">99%", "<1%"),
            (100.0, "100%", "0%"),
        ] {
            let mut snap = SnapshotDTO::ok(ProviderId::Codex, NOW);
            snap.five_hour = Some(UsageWindow::new(used, None));
            let text = summary(&snap, Display::Used, ResetFormat::Countdown, "en");
            assert_eq!(text, format!("Codex\n5h {as_used} used"));
            let text = summary(&snap, Display::Remaining, ResetFormat::Countdown, "ko");
            assert_eq!(text, format!("Codex\n5h {as_left} 남음"));
        }
    }
}
