//! Translations: `tr("{n} lignes", n: rows)` in RML code is [`RmlEngine::tr`]. A text is its
//! own key; a language is a TOML file giving the text to show for each:
//!
//! ```toml
//! "Rapports" = "Reports"
//! "{n} lignes" = { one = "{n} line", other = "{n} lines" }
//!
//! # Where the same text means something else: `tr("Temps", context: "météo")`.
//! ["@météo"]
//! "Temps" = "Weather"
//! ```

use crate::RmlEngine;
use std::collections::HashMap;

/// What a binding that read the language waits for: the id of no node.
const LANGUAGE: &str = "\0language";

enum Entry {
    Text(String),
    Plural { one: String, other: String },
}

/// The texts of a context, by their source.
type Texts = HashMap<String, Entry>;

#[derive(Default)]
pub(crate) struct Translations {
    language: String,
    /// The texts of each language by context, "" for those without.
    languages: HashMap<String, HashMap<String, Texts>>,
}

fn read_texts(table: toml::Table) -> Result<Texts, String> {
    let read = |(source, value): (String, toml::Value)| {
        let form = |name: &str| value.get(name).and_then(|v| v.as_str());
        let entry = match (value.as_str(), form("one"), form("other")) {
            (Some(text), _, _) => Entry::Text(text.to_string()),
            (_, Some(one), Some(other)) => Entry::Plural { one: one.to_string(), other: other.to_string() },
            _ => return Err(format!("{source:?} is neither a text nor {{ one = \"…\", other = \"…\" }}")),
        };
        Ok((source, entry))
    };
    table.into_iter().map(read).collect()
}

/// Whether `language` uses its singular form for `n`.
fn is_singular(language: &str, n: f64) -> bool {
    match language.split(['_', '-']).next().unwrap_or_default() {
        "fr" | "pt" => n.abs() < 2.0,
        "ja" | "ko" | "zh" | "vi" | "th" | "id" => false,
        _ => n == 1.0,
    }
}

/// `text` with each `{name}` of `args` replaced by its value. The other braces are kept.
fn fill(text: &str, args: &[(&str, &str)]) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(open) = rest.find('{') {
        out.push_str(&rest[..open]);
        rest = &rest[open..];
        let arg = rest.find('}').and_then(|close| {
            let (_, value) = args.iter().find(|(name, _)| *name == &rest[1..close])?;
            Some((close, value))
        });
        match arg {
            Some((close, value)) => {
                out.push_str(value);
                rest = &rest[close + 1..];
            }
            None => {
                out.push('{');
                rest = &rest[1..];
            }
        }
    }
    out + rest
}

impl RmlEngine {
    /// Add the texts of `language` ("en"), a TOML file (see the module `i18n`), to those it
    /// has: an app adds its own after those of its components. An empty text is one not
    /// translated yet.
    pub fn add_language(&mut self, language: &str, toml: &str) -> Result<(), String> {
        let error = |e: String| format!("language `{language}`: {e}");
        let table: toml::Table = toml.parse().map_err(|e: toml::de::Error| error(e.to_string()))?;
        let (mut plain, mut contexts) = (toml::Table::new(), Vec::new());
        for (key, value) in table {
            match (key.strip_prefix('@'), value) {
                (Some(context), toml::Value::Table(texts)) => contexts.push((context.to_string(), texts)),
                (_, value) => {
                    plain.insert(key, value);
                }
            }
        }
        contexts.push((String::new(), plain));
        let contexts = contexts.into_iter().map(|(context, texts)| Ok((context, read_texts(texts)?)));
        let contexts: Vec<(String, Texts)> = contexts.collect::<Result<_, _>>().map_err(error)?;
        let known = self.translations.languages.entry(language.to_string()).or_default();
        for (context, texts) in contexts {
            known.entry(context).or_default().extend(texts);
        }
        self.language_changed();
        Ok(())
    }

    /// Show the texts in `language`: the bindings that use `tr` are evaluated again. Without
    /// texts for it, they are shown as written in the code.
    pub fn set_language(&mut self, language: &str) {
        if self.translations.language != language {
            self.translations.language = language.to_string();
            self.language_changed();
        }
    }

    fn language_changed(&mut self) {
        self.binds.notify_name(LANGUAGE, &mut self.jobs);
    }

    /// The language set ("" if none). A binding that reads it follows it.
    pub fn language(&self) -> &str {
        self.binds.track_name(LANGUAGE);
        &self.translations.language
    }

    /// `source` in the current language, its `{name}`s replaced by the values of `args`; as
    /// it is when not translated. The argument `n` chooses between singular and plural.
    /// In RML code: `tr("{n} lignes", n: rows)`.
    pub fn tr(&self, source: &str, args: &[(&str, &str)]) -> String {
        self.tr_in("", source, args)
    }

    /// [`Self::tr`] for a text that means something else in `context`: its translation there,
    /// or the one without context. In RML code: `tr("Temps", context: "météo")`.
    pub fn tr_in(&self, context: &str, source: &str, args: &[(&str, &str)]) -> String {
        let language = self.language();
        let contexts = self.translations.languages.get(language);
        let translated = [context, ""].into_iter().find_map(|context| {
            let text = match contexts?.get(context)?.get(source)? {
                Entry::Text(text) => text,
                Entry::Plural { one, other } => {
                    let n = args.iter().find(|(name, _)| *name == "n").and_then(|(_, n)| n.parse().ok());
                    if n.is_some_and(|n| is_singular(language, n)) { one } else { other }
                }
            };
            (!text.is_empty()).then_some(text)
        });
        fill(translated.map_or(source, String::as_str), args)
    }
}

/// The language of the system ("fr" for `LANG=fr_FR.UTF-8`), "" if unknown.
pub fn system_language() -> String {
    let variables = ["LC_ALL", "LC_MESSAGES", "LANG"];
    let locale = variables.iter().filter_map(|name| std::env::var(name).ok()).find(|value| !value.is_empty());
    let language = locale.unwrap_or_default().split(['_', '.', '@']).next().unwrap_or_default().to_string();
    if language == "C" || language == "POSIX" { String::new() } else { language }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_text_is_translated_filled_and_pluralized() {
        let mut engine = RmlEngine::new();
        assert_eq!(engine.tr("Bonjour {name}", &[("name", "{name}")]), "Bonjour {name}");
        let lines = "\"{n} lignes\" = { one = \"{n} line\", other = \"{n} lines\" }";
        engine.add_language("en", &format!("\"Bonjour {{name}}\" = \"Hello {{name}}\"\n\"Vide\" = \"\"\n{lines}")).unwrap();
        engine.add_language("fr", "\"{n} lignes\" = { one = \"{n} ligne\", other = \"{n} lignes\" }").unwrap();
        // Added to the texts of the language, over the same ones.
        engine.add_language("en", "\"Oui\" = \"Yes\"").unwrap();
        let line = |engine: &RmlEngine, n: &str| engine.tr("{n} lignes", &[("n", n)]);
        assert_eq!(line(&engine, "1"), "1 lignes");
        engine.set_language("en");
        assert_eq!(engine.tr("Bonjour {name}", &[("name", "Ana")]), "Hello Ana");
        assert_eq!((engine.tr("Oui", &[]), engine.tr("Vide", &[]), engine.tr("Non", &[])), ("Yes".into(), "Vide".into(), "Non".into()));
        assert_eq!(["0", "1", "2"].map(|n| line(&engine, n)), ["0 lines", "1 line", "2 lines"]);
        engine.set_language("fr");
        assert_eq!(["0", "1", "2"].map(|n| line(&engine, n)), ["0 ligne", "1 ligne", "2 lignes"]);
        // Braces that are no argument stay.
        assert_eq!(engine.tr("temps_{yyyy}-{n}.csv {", &[("n", "3")]), "temps_{yyyy}-3.csv {");
    }

    #[test]
    fn a_context_has_its_own_texts() {
        let mut engine = RmlEngine::new();
        let en = "\"Temps\" = \"Time\"\n\"Jour\" = \"Day\"\n[\"@météo\"]\n\"Temps\" = \"Weather\"\n\"Jour\" = \"\"";
        engine.add_language("en", en).unwrap();
        engine.set_language("en");
        assert_eq!(engine.tr("Temps", &[]), "Time");
        assert_eq!(engine.tr_in("météo", "Temps", &[]), "Weather");
        // Not translated there, or an unknown context: the text without context.
        assert_eq!(engine.tr_in("météo", "Jour", &[]), "Day");
        assert_eq!(engine.tr_in("sport", "Temps", &[]), "Time");
        assert_eq!(engine.tr_in("météo", "Nuit", &[]), "Nuit");
    }

    #[test]
    fn a_wrong_file_is_an_error() {
        let mut engine = RmlEngine::new();
        assert!(engine.add_language("en", "\"a\" = ").is_err());
        let err = engine.add_language("en", "\"a\" = { one = \"b\" }").unwrap_err();
        assert!(err.contains("\"a\" is neither"), "{err}");
    }
}
