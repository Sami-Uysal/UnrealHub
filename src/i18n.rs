use serde_json::Value;
use std::{collections::HashMap, fmt::Display};

static LOCALES: &[(&str, &str)] = include!(concat!(env!("OUT_DIR"), "/locales.rs"));
const FALLBACK: &str = "en";

type Strings = HashMap<String, String>;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Language {
    pub code: &'static str,
    pub name: String,
}

pub struct I18n {
    code: &'static str,
    strings: Strings,
    fallback: Strings,
}

impl I18n {
    pub fn new(language: &str) -> Self {
        let code = match_language(language);
        Self {
            code,
            strings: load(code),
            fallback: load(FALLBACK),
        }
    }

    pub fn code(&self) -> &'static str {
        self.code
    }

    pub fn t<'a>(&'a self, key: &'a str) -> &'a str {
        self.strings
            .get(key)
            .or_else(|| self.fallback.get(key))
            .map_or(key, String::as_str)
    }

    pub fn tf(&self, key: &str, values: &[(&str, &dyn Display)]) -> String {
        interpolate(self.t(key), values)
    }
}

pub fn languages() -> Vec<Language> {
    let mut languages: Vec<_> = LOCALES
        .iter()
        .map(|(code, text)| Language {
            code,
            name: parse(text)
                .remove("language")
                .unwrap_or_else(|| code.to_string()),
        })
        .collect();
    languages.sort_by_key(|language| language.name.to_lowercase());
    languages
}

pub fn match_language(language: &str) -> &'static str {
    let wanted = language.replace('_', "-").to_lowercase();
    let base = |code: &str| code.split('-').next().unwrap_or_default().to_lowercase();
    let codes = || LOCALES.iter().map(|(code, _)| *code);
    codes()
        .find(|code| code.to_lowercase() == wanted)
        .or_else(|| codes().find(|code| base(code) == base(&wanted)))
        .unwrap_or(FALLBACK)
}

fn load(code: &str) -> Strings {
    LOCALES
        .iter()
        .find(|(name, _)| *name == code)
        .map(|(_, text)| parse(text))
        .unwrap_or_default()
}

fn parse(text: &str) -> Strings {
    fn flatten(prefix: &str, value: Value, into: &mut Strings) {
        match value {
            Value::Object(map) => {
                for (key, child) in map {
                    let path = if prefix.is_empty() {
                        key
                    } else {
                        format!("{prefix}.{key}")
                    };
                    flatten(&path, child, into);
                }
            }
            Value::String(text) => {
                into.insert(prefix.to_string(), text);
            }
            _ => {}
        }
    }
    let mut strings = Strings::new();
    flatten(
        "",
        serde_json::from_str(text).unwrap_or_default(),
        &mut strings,
    );
    strings
}

fn interpolate(template: &str, values: &[(&str, &dyn Display)]) -> String {
    let mut output = String::with_capacity(template.len());
    let mut rest = template;
    while let Some((before, after)) = rest.split_once("{{") {
        let Some((name, tail)) = after.split_once("}}") else {
            break;
        };
        output.push_str(before);
        match values.iter().find(|(key, _)| *key == name.trim()) {
            Some((_, value)) => output.push_str(&value.to_string()),
            None => output.push_str(&format!("{{{{{name}}}}}")),
        }
        rest = tail;
    }
    output + rest
}

#[cfg(test)]
mod tests {
    use super::*;

    fn placeholders(text: &str) -> Vec<&str> {
        let mut names: Vec<_> = text
            .split("{{")
            .skip(1)
            .filter_map(|part| part.split_once("}}"))
            .map(|(name, _)| name.trim())
            .collect();
        names.sort();
        names
    }

    #[test]
    fn locale_files_are_valid() {
        let english = load(FALLBACK);
        for (code, text) in LOCALES {
            serde_json::from_str::<Value>(text)
                .unwrap_or_else(|error| panic!("{code}.json: {error}"));
            let strings = parse(text);
            assert!(
                strings.contains_key("language"),
                "{code}.json: \"language\" is missing"
            );
            for (key, value) in strings {
                let reference = english
                    .get(&key)
                    .unwrap_or_else(|| panic!("{code}.json: unknown key \"{key}\""));
                assert!(!value.trim().is_empty(), "{code}.json: \"{key}\" is empty");
                assert_eq!(
                    placeholders(&value),
                    placeholders(reference),
                    "{code}.json: placeholders in \"{key}\""
                );
            }
        }
    }

    #[test]
    fn every_error_code_has_a_message() {
        for (code, text) in LOCALES {
            let strings = parse(text);
            for error in crate::Code::ALL {
                assert!(strings.contains_key(&error.key()), "{code}: {error:?}");
            }
        }
        assert_eq!(crate::Code::GitLfsMissing.key(), "errors.gitLfsMissing");
    }

    #[test]
    fn looks_up_with_english_fallback() {
        let mut i18n = I18n::new("tr-TR");
        assert_eq!(i18n.code(), "tr");
        assert_ne!(i18n.t("tray.quit"), "Quit UnrealHub");
        i18n.strings.remove("tray.quit");
        assert_eq!(i18n.t("tray.quit"), "Quit UnrealHub");
        assert_eq!(i18n.t("no.such.key"), "no.such.key");
        assert_eq!(match_language("zh_cn"), "zh-CN");
        assert_eq!(match_language("zh-TW"), "zh-CN");
        assert_eq!(match_language("xx"), "en");
        assert!(
            languages()
                .iter()
                .any(|item| item.code == "tr" && item.name == "Türkçe")
        );
    }

    #[test]
    fn fills_placeholders() {
        let values: &[(&str, &dyn Display)] = &[("count", &3), ("name", &"{{count}}")];
        assert_eq!(
            interpolate("{{count}} / {{ name }} {{other}} {{", values),
            "3 / {{count}} {{other}} {{"
        );
    }
}
