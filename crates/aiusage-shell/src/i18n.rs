use serde::Serialize;
use serde_json::Value;
use std::sync::OnceLock;

const STRINGS: &str = include_str!("../../../apps/desktop/src/strings.json");

pub fn raw_strings_json() -> &'static str {
    STRINGS
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Lang {
    Ko,
    En,
}

impl Lang {
    pub fn from_locale(tag: &str) -> Lang {
        if tag.trim().to_ascii_lowercase().starts_with("ko") {
            Lang::Ko
        } else {
            Lang::En
        }
    }

    pub fn code(self) -> &'static str {
        match self {
            Lang::Ko => "ko",
            Lang::En => "en",
        }
    }
}

fn table() -> &'static Value {
    static TABLE: OnceLock<Value> = OnceLock::new();
    TABLE.get_or_init(|| serde_json::from_str(STRINGS).unwrap_or(Value::Null))
}

pub fn text(lang: Lang, key: &str) -> String {
    table()[lang.code()][key]
        .as_str()
        .unwrap_or(key)
        .to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;

    fn keys(lang: Lang) -> BTreeSet<String> {
        table()[lang.code()]
            .as_object()
            .expect("language table")
            .keys()
            .cloned()
            .collect()
    }

    #[test]
    fn both_languages_have_the_same_keys() {
        let ko = keys(Lang::Ko);
        assert!(!ko.is_empty());
        assert_eq!(ko, keys(Lang::En));
        for lang in [Lang::Ko, Lang::En] {
            for (key, value) in table()[lang.code()].as_object().unwrap() {
                assert!(
                    value.as_str().is_some_and(|s| !s.trim().is_empty()),
                    "{key}"
                );
            }
        }
    }

    #[test]
    fn tray_strings_exist() {
        for key in [
            "tray.toggle",
            "tray.pin",
            "tray.protect",
            "tray.clickThrough",
            "tray.lockPosition",
            "tray.refresh",
            "tray.reset",
            "tray.quit",
            "tray.empty",
        ] {
            assert_ne!(text(Lang::Ko, key), key);
            assert_ne!(text(Lang::En, key), key);
        }
        assert_eq!(text(Lang::Ko, "tray.quit"), "종료");
        assert_eq!(text(Lang::En, "tray.quit"), "Quit");
    }

    #[test]
    fn locale_tags() {
        assert_eq!(Lang::from_locale("ko-KR"), Lang::Ko);
        assert_eq!(Lang::from_locale("ko"), Lang::Ko);
        assert_eq!(Lang::from_locale("en-US"), Lang::En);
        assert_eq!(Lang::from_locale("ja-JP"), Lang::En);
        assert_eq!(Lang::from_locale(""), Lang::En);
    }
}
