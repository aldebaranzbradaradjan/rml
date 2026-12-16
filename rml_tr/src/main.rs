//! `rml_tr [--check] [--source <language>] <app dir>`, or `... <lang dir> <file or directory>...`
//!
//! Finds the texts given to `tr` in the `.rml` and `.rs` files, and adds to each `<language>.toml`
//! of the app's `lang` directory those it doesn't have, empty: to be translated. What is in the
//! files is never changed. The imports are followed: the texts of a directory of components go to
//! its own `lang` directory, or to the app's if it has none.
//!
//! Reported: the texts not translated, those no code uses anymore, and the translations whose
//! `{name}`s are not their text's. `--check` writes nothing, and fails if there is something to
//! do. `--source` names the language of the code: its file holds only the plurals.

use proc_macro2::{Delimiter, TokenStream, TokenTree};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

/// A text given to `tr`, by its context ("" for none) and itself.
type Key = (String, String);

#[derive(Debug, Default, PartialEq)]
struct Use {
    places: Vec<String>,
    /// It has a plural (an argument `n`).
    plural: bool,
}

type Uses = BTreeMap<Key, Use>;

/// A directory of languages, and the texts of its code.
struct Unit {
    lang_dir: PathBuf,
    uses: Uses,
}

fn main() -> ExitCode {
    match run(std::env::args().skip(1).collect()) {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => ExitCode::FAILURE,
        Err(e) => {
            eprintln!("rml_tr: {e}");
            ExitCode::from(2)
        }
    }
}

/// Whether there is nothing left to do (always, without `--check`).
fn run(args: Vec<String>) -> Result<bool, String> {
    let (mut check, mut source, mut paths) = (false, None, Vec::new());
    let mut args = args.into_iter();
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--check" => check = true,
            "--source" => source = Some(args.next().ok_or("--source takes a language")?),
            option if option.starts_with('-') => return Err(format!("unknown option {option}")),
            _ => paths.push(PathBuf::from(arg)),
        }
    }
    let units = match &paths[..] {
        [] => return Err("usage: rml_tr [--check] [--source <language>] <app dir>, or <lang dir> <file or directory>...".into()),
        [app] => find_units(app.join("lang"), std::slice::from_ref(app))?,
        [lang_dir, sources @ ..] => find_units(lang_dir.clone(), sources)?,
    };

    // The texts of the app and those of its components are shown together, by text: an app may
    // translate a text of its components its own way.
    let mut done = true;
    let mut app_languages: Option<BTreeMap<String, toml::Table>> = None;
    for unit in &units {
        let mut tables = BTreeMap::new();
        for path in languages_of(&unit.lang_dir)? {
            let language = path.file_stem().unwrap_or_default().to_string_lossy().into_owned();
            let text = std::fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))?;
            let table = parse(&text).map_err(|e| format!("{}: {e}", path.display()))?;
            let used = |key: &Key| units.iter().any(|unit| unit.uses.contains_key(key));
            let report = compare(&table, &unit.uses, used, source.as_ref() == Some(&language));
            println!("{}: {} texts, {} to see", path.display(), report.texts, report.problems.len());
            for problem in &report.problems {
                println!("  {problem}");
            }
            if let Some(app) = app_languages.as_ref().and_then(|languages| languages.get(&language)) {
                for (context, text) in unit.uses.keys() {
                    let (theirs, ours) = (lookup(&table, context, text), lookup(app, context, text));
                    if ours.is_some_and(|ours| theirs.is_some_and(|theirs| theirs != ours)) {
                        println!("  note: {} is translated otherwise by the app, for these components too", shown(context, text));
                    }
                }
            }
            if !report.missing.is_empty() && !check {
                let updated = add_texts(&text, &report.missing).map_err(|e| format!("{}: {e}", path.display()))?;
                std::fs::write(&path, updated).map_err(|e| format!("{}: {e}", path.display()))?;
            }
            done &= report.problems.is_empty();
            tables.insert(language, table);
        }
        match &app_languages {
            None => app_languages = Some(tables),
            Some(app) => {
                for language in app.keys().filter(|l| !tables.contains_key(*l) && source.as_ref() != Some(l)) {
                    println!("{}: note: no {language}.toml, which the app has", unit.lang_dir.display());
                }
            }
        }
    }
    Ok(done || !check)
}

fn parse(file: &str) -> Result<toml::Table, String> {
    file.parse().map_err(|e: toml::de::Error| e.to_string())
}

fn files_of(dir: &Path) -> Result<Vec<PathBuf>, String> {
    let entries = std::fs::read_dir(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    let mut paths: Vec<PathBuf> = entries.flatten().map(|entry| entry.path()).collect();
    paths.sort();
    Ok(paths)
}

fn languages_of(lang_dir: &Path) -> Result<Vec<PathBuf>, String> {
    let mut languages = files_of(lang_dir)?;
    languages.retain(|path| path.extension().is_some_and(|e| e == "toml"));
    if languages.is_empty() {
        return Err(format!("no language in {} (create an empty en.toml)", lang_dir.display()));
    }
    Ok(languages)
}

// ── The code ──────────────────────────────────────────────────────────────────

/// The app's texts, then those of the directories it imports that have languages of their own.
fn find_units(lang_dir: PathBuf, sources: &[PathBuf]) -> Result<Vec<Unit>, String> {
    let mut units = vec![Unit { lang_dir, uses: Uses::new() }];
    let mut seen = BTreeSet::new();
    let mut todo: Vec<(usize, PathBuf)> = sources.iter().rev().map(|path| (0, path.clone())).collect();
    while let Some((unit, path)) = todo.pop() {
        if !seen.insert(path.canonicalize().map_err(|e| format!("{}: {e}", path.display()))?) {
            continue;
        }
        if path.is_dir() {
            let is_code = |p: &PathBuf| p.is_dir() && !p.ends_with("target") || p.extension().is_some_and(|e| e == "rml" || e == "rs");
            todo.extend(files_of(&path)?.into_iter().rev().filter(is_code).map(|p| (unit, p)));
            continue;
        }
        let text = std::fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))?;
        let tokens: TokenStream = text.parse().map_err(|e| format!("{}: {e}", path.display()))?;
        let mut imports = Vec::new();
        find_uses(tokens, &path.display().to_string(), &mut units[unit].uses, &mut imports);
        for import in imports {
            let Some(dir) = resolve_import(&path, &import).filter(|dir| dir.is_dir()) else { continue };
            let lang_dir = dir.join("lang");
            let same = |known: &Path| known.canonicalize().ok() == lang_dir.canonicalize().ok();
            let unit = match units.iter().position(|known| lang_dir.is_dir() && same(&known.lang_dir)) {
                Some(known) => known,
                None if lang_dir.is_dir() => {
                    units.push(Unit { lang_dir, uses: Uses::new() });
                    units.len() - 1
                }
                None => unit,
            };
            // After what is left of the app: a directory it gives and imports is its own.
            todo.insert(0, (unit, dir));
        }
    }
    Ok(units)
}

/// As the `rml!` macro: from the directory of a `.rml` file, from the crate's for Rust code.
fn resolve_import(file: &Path, import: &str) -> Option<PathBuf> {
    let base = if file.extension().is_some_and(|e| e == "rs") {
        file.ancestors().skip(1).find(|dir| dir.join("Cargo.toml").is_file())?
    } else {
        file.parent()?
    };
    // `a/b/../../c` is shown as `c`.
    let mut dir = PathBuf::new();
    for part in base.join(import).components() {
        match part {
            std::path::Component::ParentDir if dir.file_name().is_some() => {
                dir.pop();
            }
            std::path::Component::CurDir => {}
            part => dir.push(part),
        }
    }
    Some(if dir.as_os_str().is_empty() { PathBuf::from(".") } else { dir })
}

/// The calls `tr("…", …)`, `engine.tr("…", …)` and `engine.tr_in("…", "…", …)`, and the
/// imports.
fn find_uses(tokens: TokenStream, file: &str, uses: &mut Uses, imports: &mut Vec<String>) {
    let tokens: Vec<TokenTree> = tokens.into_iter().collect();
    for (i, token) in tokens.iter().enumerate() {
        let before = match i.checked_sub(1).map(|i| &tokens[i]) {
            Some(TokenTree::Ident(name)) => name.to_string(),
            _ => String::new(),
        };
        let TokenTree::Group(group) = token else {
            if before == "import" {
                imports.extend(string_value(token));
            }
            continue;
        };
        if group.delimiter() == Delimiter::Parenthesis && (before == "tr" || before == "tr_in") {
            let args: Vec<TokenTree> = group.stream().into_iter().collect();
            let args: Vec<&[TokenTree]> = args.split(|t| matches!(t, TokenTree::Punct(p) if p.as_char() == ',')).collect();
            let string = |arg: usize| args.get(arg).filter(|arg| arg.len() == 1).and_then(|arg| string_value(&arg[0]));
            let named = |name: &str| args.iter().find(|arg| matches!(arg.first(), Some(TokenTree::Ident(i)) if i == name));
            let (context, text) = if before == "tr_in" {
                (string(0), string(1))
            } else {
                (named("context").and_then(|arg| string_value(arg.get(2)?)), string(0))
            };
            if let Some(text) = text {
                let found = uses.entry((context.unwrap_or_default(), text)).or_default();
                found.places.push(format!("{file}:{}", token.span().start().line));
                found.plural |= named("n").is_some() || group.stream().to_string().replace(' ', "").contains("(\"n\",");
            }
        }
        find_uses(group.stream(), file, uses, imports);
    }
}

/// The value of a string literal: TOML's basic strings have the escapes used in practice
/// (`\n`, `\t`, `\"`, `\\`), and `\u{e9}` is turned into theirs.
fn string_value(token: &TokenTree) -> Option<String> {
    let literal = token.to_string();
    let quoted = match literal.strip_prefix('r') {
        Some(raw) => return Some(raw.trim_matches('#').strip_prefix('"')?.strip_suffix('"')?.to_string()),
        None => literal.strip_prefix('"')?.strip_suffix('"')?,
    };
    let mut out = String::new();
    let mut chars = quoted.chars();
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match chars.next()? {
            'n' => out.push('\n'),
            't' => out.push('\t'),
            'r' => out.push('\r'),
            '0' => out.push('\0'),
            'u' => {
                let code: String = chars.by_ref().skip(1).take_while(|c| *c != '}').collect();
                out.push(char::from_u32(u32::from_str_radix(&code, 16).ok()?)?);
            }
            // The line break and the indent after it are no part of the text.
            '\n' => {
                let rest = chars.as_str().trim_start();
                chars = rest.chars();
            }
            other => out.push(other),
        }
    }
    Some(out)
}

// ── The language files ────────────────────────────────────────────────────────

struct Report {
    texts: usize,
    /// The texts the file lacks, and whether they have a plural.
    missing: Vec<(Key, bool)>,
    problems: Vec<String>,
}

fn lookup<'a>(table: &'a toml::Table, context: &str, text: &str) -> Option<&'a toml::Value> {
    match context {
        "" => table.get(text),
        _ => table.get(&format!("@{context}"))?.get(text),
    }
}

fn shown(context: &str, text: &str) -> String {
    if context.is_empty() { format!("{text:?}") } else { format!("{text:?} (context {context:?})") }
}

/// `used`: whether some code uses a text, the components' included.
fn compare(table: &toml::Table, uses: &Uses, used: impl Fn(&Key) -> bool, is_source: bool) -> Report {
    let mut report = Report { texts: 0, missing: Vec::new(), problems: Vec::new() };
    for (key, found) in uses.iter().filter(|(_, found)| found.plural || !is_source) {
        report.texts += 1;
        let (context, text) = key;
        let name = shown(context, text);
        let at = found.places.join(", ");
        let Some(value) = lookup(table, context, text) else {
            report.missing.push((key.clone(), found.plural));
            report.problems.push(format!("not translated: {name} ({at})"));
            continue;
        };
        let forms: Vec<&str> = match value.as_str() {
            Some(text) => vec![text],
            None => ["one", "other"].iter().filter_map(|form| value.get(form)?.as_str()).collect(),
        };
        if forms.is_empty() || forms.contains(&"") || (value.is_table() && forms.len() != 2) {
            report.problems.push(format!("not translated: {name} ({at})"));
            continue;
        }
        // The number may be left out of a form ("one line").
        let names = |text: &str| -> BTreeSet<String> { placeholders(text).filter(|name| name != "n" || !found.plural).collect() };
        for form in forms.into_iter().filter(|form| names(form) != names(text)) {
            report.problems.push(format!("the {{name}}s of {form:?} are not those of {name} ({at})"));
        }
    }
    for (key, value) in table {
        let keys: Vec<Key> = match (key.strip_prefix('@'), value.as_table()) {
            (Some(context), Some(texts)) => texts.keys().map(|text| (context.to_string(), text.clone())).collect(),
            _ => vec![(String::new(), key.clone())],
        };
        for (context, text) in keys.iter().filter(|key| !used(key)) {
            report.problems.push(format!("not used anymore: {}", shown(context, text)));
        }
    }
    report
}

/// `file` with the texts of `missing`, empty: each in the section of its context, those
/// without before the first one.
fn add_texts(file: &str, missing: &[(Key, bool)]) -> Result<String, String> {
    let mut lines: Vec<String> = file.lines().map(String::from).collect();
    for ((context, text), plural) in missing {
        let empty = if *plural { "{ one = \"\", other = \"\" }" } else { "\"\"" };
        let line = format!("{} = {empty}", toml_string(text));
        let is_header = |line: &String| line.trim_start().starts_with('[');
        let start = if context.is_empty() {
            0
        } else {
            let header = format!("[{}]", toml_string(&format!("@{context}")));
            let known = lines.iter().position(|line| line.trim() == header);
            known.unwrap_or_else(|| {
                if !lines.is_empty() {
                    lines.push(String::new());
                }
                lines.push(header);
                lines.len() - 1
            }) + 1
        };
        // At the end of the section: before the next header, its comment and the blank lines.
        let mut at = lines[start..].iter().position(is_header).map_or(lines.len(), |next| start + next);
        if at < lines.len() {
            while at > start && lines[at - 1].trim_start().starts_with('#') {
                at -= 1;
            }
        }
        while at > start && lines[at - 1].trim().is_empty() {
            at -= 1;
        }
        lines.insert(at, line);
    }
    let updated = lines.join("\n") + "\n";
    // The file may be written in a way this doesn't foresee: never write a wrong one.
    let table = parse(&updated)?;
    match missing.iter().find(|((context, text), _)| lookup(&table, context, text).is_none()) {
        Some(((context, text), _)) => Err(format!("can't add {}: add it by hand", shown(context, text))),
        None => Ok(updated),
    }
}

/// The names between braces in `text`.
fn placeholders(text: &str) -> impl Iterator<Item = String> + '_ {
    text.split('{').skip(1).filter_map(|part| part.split_once('}')).map(|(name, _)| name.to_string())
}

fn toml_string(text: &str) -> String {
    let mut out = String::from("\"");
    for c in text.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\t' => out.push_str("\\t"),
            c if c.is_control() => out.push_str(&format!("\\u{:04X}", c as u32)),
            c => out.push(c),
        }
    }
    out + "\""
}

#[cfg(test)]
mod tests {
    use super::*;

    fn uses(code: &str) -> Uses {
        let mut uses = Uses::new();
        find_uses(code.parse().unwrap(), "a.rml", &mut uses, &mut Vec::new());
        uses
    }

    fn report(file: &str, uses: &Uses, is_source: bool) -> Report {
        compare(&parse(file).unwrap(), uses, |key| uses.contains_key(key), is_source)
    }

    #[test]
    fn the_texts_of_tr_are_found() {
        let found = uses(
            "Text { text: tr(\"L'été\\t\\\"{x}\\\"\", x: 1) }\n// tr(\"no\")\nfn f() { tr(\"{n} a\", n: 2); tr(\"{n} a\", n);
             engine.tr(\"{n} b\", &[(\"n\", \"1\")]); other(\"no\"); tr(x); tr(\"a\", context: \"c\"); engine.tr_in(\"c\", \"a\", &[]); tr(\"a\") }",
        );
        let list: Vec<(&str, &str, bool)> = found.iter().map(|((context, text), u)| (context.as_str(), text.as_str(), u.plural)).collect();
        assert_eq!(list, [("", "L'été\t\"{x}\"", false), ("", "a", false), ("", "{n} a", true), ("", "{n} b", true), ("c", "a", false)]);
        assert_eq!(found[&(String::new(), "{n} a".to_string())].places, ["a.rml:3", "a.rml:3"]);
        assert_eq!(found[&("c".to_string(), "a".to_string())].places.len(), 2);
    }

    #[test]
    fn a_file_gets_the_texts_it_lacks() {
        let uses = uses("tr(\"A\\t\\\"q\\\"\") tr(\"B {x}\", x: 1) tr(\"{n} c\", n: 1)");
        let found = report("\"B {x}\" = \"b {y}\"\n\"old\" = \"z\"\n", &uses, false);
        assert_eq!(found.problems.len(), 4, "{:?}", found.problems);
        let added = add_texts("", &found.missing).unwrap();
        assert_eq!(added, "\"A\\t\\\"q\\\"\" = \"\"\n\"{n} c\" = { one = \"\", other = \"\" }\n");
        // What was added is read back, still to be translated.
        let found = report(&added, &uses, false);
        assert_eq!((found.missing.len(), found.problems.len()), (1, 3));
        let done = "\"A\\t\\\"q\\\"\" = \"a\"\n\"B {x}\" = \"b {x}\"\n\"{n} c\" = { one = \"one c\", other = \"{n} c\" }";
        assert!(report(done, &uses, false).problems.is_empty());
        // The language of the code: its plurals only.
        assert_eq!(report("", &uses, true).missing.len(), 1);
    }

    #[test]
    fn a_text_is_added_to_the_section_of_its_context() {
        let uses = uses("tr(\"a\") tr(\"b\") tr(\"a\", context: \"x\") tr(\"b\", context: \"x\") tr(\"a\", context: \"y z\")");
        let file = "\"a\" = \"1\"\n\n# About x.\n[\"@x\"]\n\"a\" = \"2\"\n\n[\"@w\"]\n\"a\" = \"3\"\n";
        let found = report(file, &uses, false);
        assert_eq!(found.problems.last().unwrap(), "not used anymore: \"a\" (context \"w\")");
        let updated = add_texts(file, &found.missing).unwrap();
        assert_eq!(
            updated,
            "\"a\" = \"1\"\n\"b\" = \"\"\n\n# About x.\n[\"@x\"]\n\"a\" = \"2\"\n\"b\" = \"\"\n\n[\"@w\"]\n\"a\" = \"3\"\n\n[\"@y z\"]\n\"a\" = \"\"\n"
        );
        assert!(report(&updated, &uses, false).missing.is_empty());
    }

    #[test]
    fn the_imports_are_followed() {
        let dir = std::env::temp_dir().join(format!("rml_tr_test_{}", std::process::id()));
        for (file, text) in [
            ("app/Cargo.toml", ""),
            ("app/src/main.rs", "fn main() { rml!(import \"../lib\" import \"pages\" Node { text: tr(\"main\") }) }"),
            ("app/pages/Page.rml", "import \"../../lib\" import \"../../plain\" Node { text: tr(\"page\") }"),
            ("app/lang/en.toml", ""),
            ("lib/Button.rml", "Node { text: tr(\"button\") }"),
            ("lib/lang/en.toml", ""),
            ("plain/Icon.rml", "Node { text: tr(\"icon\") }"),
        ] {
            let path = dir.join(file);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, text).unwrap();
        }
        let units = find_units(dir.join("app/lang"), &[dir.join("app")]).unwrap();
        let texts: Vec<Vec<&str>> = units.iter().map(|unit| unit.uses.keys().map(|(_, text)| text.as_str()).collect()).collect();
        assert_eq!(texts, [vec!["icon", "main", "page"], vec!["button"]]);
        assert_eq!(units[1].lang_dir, dir.join("lib/lang"));
        assert_eq!(units[0].uses.values().map(|u| u.places.len()).sum::<usize>(), 3);
        // Written each in its file.
        let app = dir.join("app").display().to_string();
        assert!(!run(vec!["--check".into(), app.clone()]).unwrap());
        assert!(run(vec![app]).unwrap());
        assert_eq!(std::fs::read_to_string(dir.join("lib/lang/en.toml")).unwrap(), "\"button\" = \"\"\n");
        std::fs::remove_dir_all(&dir).ok();
    }
}
