//! Interface translations for text the Rust side shows (notices, errors, tray). Same catalogs and rules as
//! shared/i18n: the English text is the key, `{name}` placeholders, anything missing stays in English.

use regex::Regex;
use serde_json::Value;
use std::collections::HashMap;
use std::sync::{LazyLock, RwLock};

macro_rules! catalogs {
    ($($code:literal),*) => {
        [$(($code, include_str!(concat!("../../shared/i18n/locales/", $code, ".json")))),*]
    };
}

static CATALOGS: LazyLock<HashMap<&'static str, HashMap<String, String>>> = LazyLock::new(|| {
    let mut all = HashMap::new();
    for (code, json) in catalogs!(
        "ar", "bg", "cs", "da", "de", "es", "et", "fi", "fr", "hi", "hr", "hu", "it", "ja", "ko", "nl", "no", "pl", "pt", "ro",
        "ru", "sk", "sv", "tr", "uk", "vi", "zh"
    ) {
        let parsed: HashMap<String, Value> = serde_json::from_str(json).unwrap_or_default();
        let map = parsed.into_iter().filter_map(|(k, v)| v.as_str().map(|s| (k, s.to_string()))).collect();
        all.insert(code, map);
    }
    all
});

static LOCALE: RwLock<String> = RwLock::new(String::new());

/// The interface language: the user's choice, or the system's when Meetingly speaks it, else English.
pub fn resolve_locale(preference: &str, system: &str) -> String {
    if preference != "auto" && crate::shared::is_language(preference) {
        return preference.to_string();
    }
    let lower = system.to_lowercase();
    let base = lower.split(['-', '_']).next().unwrap_or("en");
    if crate::shared::is_language(base) {
        base.to_string()
    } else {
        "en".to_string()
    }
}

pub fn set_locale(code: &str) {
    *LOCALE.write().unwrap() = code.to_string();
}

pub fn locale() -> String {
    let l = LOCALE.read().unwrap();
    if l.is_empty() {
        "en".into()
    } else {
        l.clone()
    }
}

/// Translates `text` into the interface language.
pub fn t(text: &str) -> String {
    translate(&locale(), text)
}

pub fn translate(code: &str, text: &str) -> String {
    CATALOGS
        .get(code)
        .and_then(|c| c.get(text))
        .filter(|s| !s.is_empty())
        .cloned()
        .unwrap_or_else(|| text.to_string())
}

/// Translates and fills `{name}` placeholders.
pub fn tv(text: &str, vars: &[(&str, String)]) -> String {
    static VAR: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\{(\w+)\}").unwrap());
    let translated = t(text);
    VAR.replace_all(&translated, |c: &regex::Captures| {
        vars.iter().find(|(k, _)| *k == &c[1]).map(|(_, v)| v.clone()).unwrap_or_else(|| c[0].to_string())
    })
    .into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolves_the_system_language_or_english() {
        assert_eq!(resolve_locale("auto", "ru-RU"), "ru");
        assert_eq!(resolve_locale("auto", "pt_BR"), "pt");
        assert_eq!(resolve_locale("auto", "xx-YY"), "en");
        assert_eq!(resolve_locale("de", "ru"), "de");
    }

    #[test]
    fn translates_and_fills_placeholders() {
        // Other tests read the global locale: this one never changes it.
        assert_eq!(translate("ru", "Auto-answer is paused."), "Автоответ приостановлен.");
        assert_eq!(translate("ru", "Some text nobody translated"), "Some text nobody translated");
        let text = "Hello {name}, {missing}"; // not a literal in the call: stays out of the catalogs (scripts/i18n.mjs)
        assert_eq!(tv(text, &[("name", "Ann".into())]), "Hello Ann, {missing}");
    }
}
