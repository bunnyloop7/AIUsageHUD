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

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UsageWindow {
    pub used_percent: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub resets_at: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub amount: Option<Amount>,
}

impl UsageWindow {
    pub fn new(used_percent: f64, resets_at: Option<i64>) -> UsageWindow {
        UsageWindow {
            used_percent,
            resets_at,
            label: None,
            amount: None,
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

pub fn merge_snapshot(previous: Option<&SnapshotDTO>, fresh: SnapshotDTO, now: i64) -> SnapshotDTO {
    let Some(previous) = previous.filter(|p| p.status == Status::Ok && p.has_usage()) else {
        return fresh;
    };
    if fresh.status == Status::Ok {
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
    }
}
