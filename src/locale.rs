use std::collections::HashMap;
use std::sync::OnceLock;

pub const EN_CATALOG: &str = include_str!("../locales/en.toml");
pub const TR_CATALOG: &str = include_str!("../locales/tr.toml");

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Locale {
    pub language: String,
}

impl Locale {
    pub fn detect<F>(lookup: F) -> Locale
    where
        F: Fn(&str) -> Option<String>,
    {
        let base = lookup("LC_ALL")
            .or_else(|| lookup("LC_MESSAGES"))
            .or_else(|| lookup("LANG"))
            .unwrap_or_else(|| "C".to_string());
        let base = base.trim().to_string();
        let posix = {
            let lowered = base.to_ascii_lowercase();
            lowered == "c" || lowered == "posix"
        };
        let selected = if posix {
            base
        } else {
            lookup("LANGUAGE")
                .and_then(|value| {
                    value
                        .split(':')
                        .map(|entry| entry.trim().to_string())
                        .find(|entry| !entry.is_empty())
                })
                .unwrap_or(base)
        };
        Locale {
            language: language_of(&selected),
        }
    }

    pub fn detect_from_environment() -> Locale {
        Locale::detect(|name| std::env::var(name).ok())
    }
}

fn language_of(tag: &str) -> String {
    let text = tag.trim();
    let text = match text.find('@') {
        Some(position) => &text[..position],
        None => text,
    };
    let text = match text.find('.') {
        Some(position) => &text[..position],
        None => text,
    };
    let base = text
        .split(['-', '_'])
        .next()
        .unwrap_or("")
        .to_ascii_lowercase();
    if base.len() < 2 || !base.chars().all(|c| c.is_ascii_alphabetic()) {
        return "en".to_string();
    }
    base
}

pub struct Catalog {
    english: HashMap<String, String>,
    turkish: HashMap<String, String>,
}

impl Catalog {
    pub fn global() -> &'static Catalog {
        static CATALOG: OnceLock<Catalog> = OnceLock::new();
        CATALOG.get_or_init(|| Catalog::from_sources(EN_CATALOG, TR_CATALOG))
    }

    pub fn from_sources(english: &str, turkish: &str) -> Catalog {
        Catalog {
            english: flatten(english),
            turkish: flatten(turkish),
        }
    }

    pub fn message(&self, locale: &Locale, key: &str, replacements: &[(&str, &str)]) -> String {
        let table = if locale.language == "tr" {
            &self.turkish
        } else {
            &self.english
        };
        let template = table
            .get(key)
            .or_else(|| self.english.get(key))
            .map(String::as_str)
            .unwrap_or(key);
        let mut text = template.to_string();
        for (name, value) in replacements {
            let pattern = format!("{{{name}}}");
            text = text.replace(&pattern, value);
        }
        text
    }
}

fn flatten(source: &str) -> HashMap<String, String> {
    let mut out = HashMap::new();
    let Ok(document) = source.parse::<toml_edit::DocumentMut>() else {
        return out;
    };
    collect_table(document.as_table(), "", &mut out);
    out
}

fn collect_table(table: &toml_edit::Table, prefix: &str, out: &mut HashMap<String, String>) {
    for (key, item) in table.iter() {
        let full_key = if prefix.is_empty() {
            key.to_string()
        } else {
            format!("{prefix}.{key}")
        };
        match item {
            toml_edit::Item::Value(value) => {
                if let Some(text) = value.as_str() {
                    out.insert(full_key, text.to_string());
                }
            }
            toml_edit::Item::Table(nested) => collect_table(nested, &full_key, out),
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detection_prefers_lc_all_then_lc_messages_then_lang() {
        let table: HashMap<&str, String> = [
            ("LC_ALL", "de_DE.UTF-8"),
            ("LC_MESSAGES", "fr_FR.UTF-8"),
            ("LANG", "en_US.UTF-8"),
        ]
        .into_iter()
        .map(|(key, value)| (key, value.to_string()))
        .collect();
        let locale = Locale::detect(|name| table.get(name).cloned());
        assert_eq!(locale.language, "de");
        let without_all: HashMap<&str, String> =
            [("LC_MESSAGES", "tr_TR.UTF-8"), ("LANG", "en_US.UTF-8")]
                .into_iter()
                .map(|(key, value)| (key, value.to_string()))
                .collect();
        let locale = Locale::detect(|name| table.get(name).cloned());
        assert_eq!(locale.language, "de");
        let locale = Locale::detect(|name| without_all.get(name).cloned());
        assert_eq!(locale.language, "tr");
    }

    #[test]
    fn language_variable_beats_lang_except_in_posix_locales() {
        let table: HashMap<&str, String> = [("LANG", "en_US.UTF-8"), ("LANGUAGE", "tr:en")]
            .into_iter()
            .map(|(key, value)| (key, value.to_string()))
            .collect();
        let locale = Locale::detect(|name| table.get(name).cloned());
        assert_eq!(locale.language, "tr");
        let posix: HashMap<&str, String> = [("LC_ALL", "C"), ("LANGUAGE", "tr:en")]
            .into_iter()
            .map(|(key, value)| (key, value.to_string()))
            .collect();
        let locale = Locale::detect(|name| posix.get(name).cloned());
        assert_eq!(locale.language, "en");
    }

    #[test]
    fn turkish_catalog_used_for_tr() {
        let catalog = Catalog::global();
        let turkish = Locale::detect(|_| Some("tr_TR.UTF-8".to_string()));
        assert_eq!(
            catalog.message(&turkish, "error.socket_taken", &[("name", "wayland-7")]),
            "Wayland soketi wayland-7 başka bir derleyici tarafından kullanılıyor"
        );
    }

    #[test]
    fn english_fallback_for_missing_turkish_key() {
        let catalog = Catalog::from_sources(
            "[a]\nhello = \"Hello\"\nonly_en = \"English only\"\n",
            "[a]\nhello = \"Merhaba\"\n",
        );
        let turkish = Locale::detect(|_| Some("tr_TR.UTF-8".to_string()));
        assert_eq!(catalog.message(&turkish, "a.hello", &[]), "Merhaba");
        assert_eq!(catalog.message(&turkish, "a.only_en", &[]), "English only");
    }
}
