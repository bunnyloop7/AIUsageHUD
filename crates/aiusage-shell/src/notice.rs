use crate::i18n::{self, Lang};
use aiusage_core::headline::{group_name, kind_label, tool_name};
use aiusage_core::{Alert, AlertKind};

#[derive(Clone, Debug, PartialEq)]
pub struct Notification {
    pub only_hidden: bool,
    pub alerts: Vec<Alert>,
}

impl Notification {
    pub fn due(&self, hud_visible: bool) -> bool {
        !(self.only_hidden && hud_visible)
    }

    pub fn message(&self, lang: Lang) -> (String, String) {
        let body: Vec<String> = self.alerts.iter().map(|a| line(lang, a)).collect();
        ("AIUsageHUD".to_string(), body.join("\n"))
    }
}

fn line(lang: Lang, alert: &Alert) -> String {
    let name = if alert.group.is_empty() {
        tool_name(alert.provider)
    } else {
        group_name(&alert.group)
    };
    let key = match alert.kind {
        AlertKind::Limit => "notify.limit",
        AlertKind::Recovered => "notify.recovered",
    };
    i18n::text(lang, key)
        .replace("{t}", &format!("{name} {}", kind_label(alert.window)))
        .replace("{u}", &format!("{:.0}", alert.percent))
}

#[cfg(test)]
mod tests {
    use super::*;
    use aiusage_core::{ProviderId, WindowKind};

    fn alert(provider: ProviderId, group: &str, kind: AlertKind, percent: f64) -> Alert {
        Alert {
            provider,
            group: group.into(),
            window: WindowKind::FiveHour,
            kind,
            percent,
        }
    }

    #[test]
    fn hidden_only_notices_wait_for_a_hidden_hud() {
        let n = |only_hidden| Notification {
            only_hidden,
            alerts: Vec::new(),
        };
        assert!(n(true).due(false));
        assert!(!n(true).due(true));
        assert!(n(false).due(true) && n(false).due(false));
    }

    #[test]
    fn messages_name_the_limit_in_both_languages() {
        let n = Notification {
            only_hidden: false,
            alerts: vec![
                alert(ProviderId::Codex, "", AlertKind::Limit, 91.6),
                alert(
                    ProviderId::Antigravity,
                    "Gemini Models",
                    AlertKind::Recovered,
                    0.0,
                ),
            ],
        };
        assert_eq!(
            n.message(Lang::En),
            (
                "AIUsageHUD".to_string(),
                "Codex 5h limit at 92%\nAG·Gem 5h limit reset · ready to use".to_string()
            )
        );
        assert_eq!(
            n.message(Lang::Ko).1,
            "Codex 5h 한도 92% 도달\nAG·Gem 5h 한도 리셋 · 다시 사용 가능"
        );
    }
}
