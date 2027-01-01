//! `cargo run -p rml_doc [-- --check]`
//!
//! Generates the documentation of RML from its sources, in `docs/`:
//! - `COMPONENTS.md`: the components of `rml_components/`, from their declarations and the
//!   comments above them (properties, signals, functions), with the examples using them;
//! - `EXAMPLES.md`: the examples (the binaries of `rml_example` and the time tracker), how to
//!   run them, what they show, the components they use;
//! - in `GUIDE.md` (written by hand), the code between `<!-- example NAME -->` and
//!   `<!-- /example -->`: the lines of an example between `// doc:begin NAME` and
//!   `// doc:end NAME`, so that the guide shows code that compiles and runs. A line ending with
//!   `// doc:hide` is left out.
//!
//! `--check` writes nothing, and fails if a file is not up to date (also a test of this crate,
//! run by `cargo test`).

use std::collections::{BTreeMap, HashMap};
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

fn main() -> ExitCode {
    let check = std::env::args().any(|a| a == "--check");
    let root = repo_root();
    match generate(&root) {
        Ok(files) => {
            let mut stale = Vec::new();
            for (path, content) in files {
                let full = root.join(&path);
                if std::fs::read_to_string(&full).ok().as_deref() == Some(content.as_str()) {
                    continue;
                }
                if check {
                    stale.push(path);
                } else if let Err(e) = std::fs::write(&full, content) {
                    eprintln!("rml_doc: {}: {e}", full.display());
                    return ExitCode::FAILURE;
                } else {
                    println!("written: {path}");
                }
            }
            if !stale.is_empty() {
                eprintln!("rml_doc: not up to date: {} (run `cargo run -p rml_doc`)", stale.join(", "));
                return ExitCode::FAILURE;
            }
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("rml_doc: {e}");
            ExitCode::FAILURE
        }
    }
}

/// The directory of the workspace (`rml/`).
fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap().to_path_buf()
}

/// The generated files, by their path in the workspace, and their content.
fn generate(root: &Path) -> Result<Vec<(String, String)>, String> {
    let sources = example_sources(root)?;
    let components = components(root)?;
    let examples = examples(root, &components)?;
    let guide = guide(root, &sources)?;
    Ok(vec![
        ("docs/COMPONENTS.md".into(), components_md(&components, &sources)),
        ("docs/EXAMPLES.md".into(), examples_md(&examples)),
        ("docs/GUIDE.md".into(), guide),
    ])
}

fn read(path: &Path) -> Result<String, String> {
    std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))
}

/// The files of `dir` and its subdirectories with one of `extensions`, sorted.
fn files(dir: &Path, extensions: &[&str], out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    let mut entries: Vec<PathBuf> = entries.flatten().map(|e| e.path()).collect();
    entries.sort();
    for path in entries {
        let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
        if path.is_dir() {
            if !matches!(name, "target" | "tests" | "snapshots" | "demo" | "demo_volume" | "reports") {
                files(&path, extensions, out);
            }
        } else if extensions.iter().any(|ext| name.ends_with(ext)) {
            out.push(path);
        }
    }
}

/// A source file, by its path in the workspace.
struct Source {
    path: String,
    text: String,
}

/// The sources of the examples and of the components.
fn example_sources(root: &Path) -> Result<Vec<Source>, String> {
    let mut paths = Vec::new();
    files(&root.join("rml_example"), &[".rs", ".rml"], &mut paths);
    files(&root.join("rml_components"), &[".rml"], &mut paths);
    // The tests (not their subdirectories: compile errors, snapshots…), for the excerpts.
    if let Ok(entries) = std::fs::read_dir(root.join("rml_example/tests")) {
        let mut tests: Vec<PathBuf> = entries.flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|e| e == "rs")).collect();
        tests.sort();
        paths.extend(tests);
    }
    paths
        .into_iter()
        .map(|p| {
            let path = p.strip_prefix(root).unwrap().to_string_lossy().replace('\\', "/");
            Ok(Source { path, text: read(&p)? })
        })
        .collect()
}

// ---------------------------------------------------------------------------
// Components
// ---------------------------------------------------------------------------

#[derive(Default)]
struct Component {
    name: String,
    path: String,
    /// The comment above its root node.
    about: String,
    /// The type of its root node.
    base: String,
    properties: Vec<Property>,
    /// The values it gives to properties of its base type (`radius: 8`): see [`set_on_base`].
    set: Vec<Property>,
    signals: Vec<(String, String)>,
    functions: Vec<(String, String)>,
}

struct Property {
    name: String,
    ty: String,
    default: String,
    about: String,
}

fn components(root: &Path) -> Result<Vec<Component>, String> {
    let mut paths = Vec::new();
    files(&root.join("rml_components"), &[".rml"], &mut paths);
    let mut out = Vec::new();
    for p in paths {
        let name = p.file_stem().unwrap().to_string_lossy().to_string();
        let path = p.strip_prefix(root).unwrap().to_string_lossy().replace('\\', "/");
        out.push(parse_component(name, path, &read(&p)?));
    }
    set_on_base(&mut out);
    Ok(out)
}

/// The text of a line without its comment, and its comment (`//`), outside strings.
fn split_comment(line: &str) -> (&str, Option<&str>) {
    let bytes = line.as_bytes();
    let mut in_str = false;
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'\\' if in_str => i += 1,
            b'"' => in_str = !in_str,
            b'\'' if !in_str && i + 2 < bytes.len() && bytes[i + 2] == b'\'' => i += 2,
            b'/' if !in_str && bytes.get(i + 1) == Some(&b'/') => return (&line[..i], Some(line[i + 2..].trim())),
            _ => {}
        }
        i += 1;
    }
    (line, None)
}

/// The braces a line opens minus those it closes, outside strings and comments.
fn brace_delta(code: &str) -> i32 {
    let bytes = code.as_bytes();
    let (mut delta, mut in_str, mut i) = (0, false, 0);
    while i < bytes.len() {
        match bytes[i] {
            b'\\' if in_str => i += 1,
            b'"' => in_str = !in_str,
            b'\'' if !in_str && i + 2 < bytes.len() && bytes[i + 2] == b'\'' => i += 2,
            b'{' if !in_str => delta += 1,
            b'}' if !in_str => delta -= 1,
            _ => {}
        }
        i += 1;
    }
    delta
}

fn is_ident(s: &str) -> bool {
    !s.is_empty() && s.chars().all(|c| c.is_alphanumeric() || c == '_') && !s.starts_with(|c: char| c.is_ascii_digit())
}

/// The declarations of the root node of a component (depth 1), with the comments just above.
fn parse_component(name: String, path: String, text: &str) -> Component {
    let mut c = Component { name, path, ..Default::default() };
    let mut depth = 0;
    let mut pending: Vec<String> = Vec::new();
    // Whether the last line at depth 1 gave a value (`radius: 8`) rather than declared.
    let mut last_set = false;
    for line in text.lines() {
        let (code, comment) = split_comment(line);
        // The marks of the excerpts of the guide.
        if code.trim().is_empty() && comment.is_some_and(|c| c.starts_with("doc:")) {
            continue;
        }
        let code = code.trim();
        let delta = brace_delta(code);
        if depth == 0 {
            if code.is_empty() {
                match comment {
                    Some(text) => pending.push(text.to_string()),
                    None if !pending.is_empty() => pending.push(String::new()),
                    None => {}
                }
            } else if code.starts_with("import ") {
                pending.clear();
            } else if let Some(base) = code.strip_suffix('{').map(str::trim).filter(|b| is_ident(b)) {
                c.base = base.to_string();
                c.about = paragraphs(&pending);
                pending.clear();
            }
        } else if depth == 1 {
            if code.is_empty() {
                match comment {
                    Some(text) => pending.push(text.to_string()),
                    None => pending.clear(),
                }
            } else if continues(code) {
                // The value of the declaration above goes on: `else { … }`, `.max(0.0)`…
                let last = if last_set { c.set.last_mut() } else { c.properties.last_mut() };
                if let Some(p) = last.filter(|p| !p.default.ends_with('…')) {
                    p.default.push_str(" …");
                }
            } else {
                let mut about = paragraphs(&pending);
                if about.is_empty() {
                    about = comment.unwrap_or("").to_string();
                }
                pending.clear();
                last_set = declaration(&mut c, code, delta, about);
            }
        }
        depth += delta;
    }
    c
}

/// Comment lines as text: a blank line between paragraphs.
fn paragraphs(lines: &[String]) -> String {
    let text = lines.join("\n");
    let mut out = String::new();
    for paragraph in text.split("\n\n") {
        let mut lines = paragraph.lines().peekable();
        let mut block = String::new();
        // An indented line (`    Graph { … }`): code, kept as it is.
        while let Some(line) = lines.next() {
            if line.starts_with("    ") {
                let _ = writeln!(block, "{line}");
            } else {
                if !block.is_empty() && !block.ends_with('\n') {
                    block.push(' ');
                }
                block.push_str(line.trim());
                if lines.peek().is_some_and(|l| l.starts_with("    ")) {
                    block.push('\n');
                }
            }
        }
        if !block.trim().is_empty() {
            if !out.is_empty() {
                out.push_str("\n\n");
            }
            out.push_str(block.trim_end());
        }
    }
    out
}

/// A value of several lines: its first one.
fn first_line(delta: i32, value: &str) -> String {
    match (delta > 0, value) {
        (true, "{") => "{…}".to_string(),
        (true, d) => format!("{} …", short(d)),
        (false, d) => short(d),
    }
}

/// Reads a line of the root node into `c`; true when it gives a value without a type
/// (`radius: 8`), kept in `c.set` until [`set_on_base`] sorts them out.
fn declaration(c: &mut Component, code: &str, delta: i32, about: String) -> bool {
    let mut words = code.split_whitespace();
    let mut first = words.next().unwrap_or("");
    let mut ty_prefix = "";
    if first == "mutex" {
        ty_prefix = "mutex ";
        first = words.next().unwrap_or("");
    }
    match first {
        "number" | "string" | "bool" | "color" => {
            let rest = code.splitn(if ty_prefix.is_empty() { 2 } else { 3 }, ' ').last().unwrap_or("").trim();
            let (name, default) = match rest.split_once(':') {
                Some((n, d)) => (n.trim(), d.trim()),
                None => (rest, ""),
            };
            if !is_ident(name) || name.starts_with('_') {
                return false;
            }
            let default = first_line(delta, default);
            c.properties.push(Property { name: name.into(), ty: format!("{ty_prefix}{first}"), default, about });
        }
        "signal" => {
            if let Some(name) = words.next().filter(|n| is_ident(n)) {
                c.signals.push((name.into(), about));
            }
        }
        "fn" => {
            let signature = code.trim_end_matches('{').trim();
            let name = signature[3..].split('(').next().unwrap_or("");
            if !name.starts_with('_') {
                c.functions.push((signature.to_string(), about));
            }
        }
        _ => {
            let Some((name, value)) = code.split_once(':') else { return false };
            let name = name.trim();
            if !is_ident(name) || value.starts_with(':') {
                return false;
            }
            let value = first_line(delta, value.trim());
            c.set.push(Property { name: name.into(), ty: String::new(), default: value, about });
            return true;
        }
    }
    false
}

/// Keeps in `set` the values a component gives to properties of its base type, with their
/// type: those of the built-in type under it, or declared by the components between.
/// Left out: `id`, the place in the parent (`anchors`, margins), the handlers, the internal
/// ones (`_`), what the layout computes.
fn set_on_base(components: &mut [Component]) {
    // The declared properties of each component, and its base.
    let bases: Bases = components
        .iter()
        .map(|c| (c.name.clone(), (c.base.clone(), c.properties.iter().map(|p| (p.name.clone(), p.ty.clone())).collect())))
        .collect();
    for c in components.iter_mut() {
        let set = std::mem::take(&mut c.set);
        c.set = set
            .into_iter()
            .filter(|p| {
                let n = p.name.as_str();
                !(n == "id" || n == "anchors" || n == "margins" || n.ends_with("_margin") || n.starts_with("on_")
                    || n.starts_with('_') || n.starts_with("computed_") || n == "model")
            })
            .filter_map(|mut p| {
                p.ty = base_property_type(&c.base, &p.name, &bases)?;
                // An optional property of the engine is of the type of its value.
                if p.ty.is_empty() {
                    p.ty = literal_type(&p.default).to_string();
                }
                Some(p)
            })
            .collect();
    }
}

/// The type of a literal value (`true`, `"a"`, `4`), else nothing.
fn literal_type(value: &str) -> &'static str {
    match value {
        "true" | "false" => "bool",
        v if v.starts_with('"') => "string",
        v if v.parse::<f32>().is_ok() => "number",
        _ => "",
    }
}

/// By component: the type of its root, and its properties with their types.
type Bases = HashMap<String, (String, Vec<(String, String)>)>;

/// The type of property `name` on the nodes of type `base`, a built-in type or a component.
fn base_property_type(base: &str, name: &str, bases: &Bases) -> Option<String> {
    use rml_types::{DefaultValue, ItemTypeEnum, COMMON_PROPS, OPTIONAL_COLORS, OPTIONAL_NUMBERS};
    if let Some(kind) = ItemTypeEnum::from_name(base) {
        if !kind.knows(name) || ["node_name", "node_id"].contains(&name) {
            return None;
        }
        let ty = match COMMON_PROPS.iter().chain(kind.default_props()).find(|(n, _)| *n == name) {
            Some((_, DefaultValue::Number(_))) => "number",
            Some((_, DefaultValue::Bool(_))) => "bool",
            Some((_, DefaultValue::Color(_))) => "color",
            Some((_, DefaultValue::String(_))) => "string",
            None if OPTIONAL_NUMBERS.contains(&name) => "number",
            None if OPTIONAL_COLORS.contains(&name) => "color",
            None if rml_types::property_words(name).is_some() => "word",
            None => "",
        };
        return Some(ty.to_string());
    }
    let (next, declared) = bases.get(base)?;
    match declared.iter().find(|(n, _)| n == name) {
        Some((_, ty)) => Some(ty.clone()),
        None => base_property_type(next, name, bases),
    }
}

/// A line going on with the expression of the line above.
fn continues(code: &str) -> bool {
    ["else", ".", "||", "&&", "+", "-", "*", "/", "?", ")", "]"].iter().any(|t| code.starts_with(t))
}

/// A default value for a table: on one line, at most 60 characters.
fn short(value: &str) -> String {
    let value = value.split_whitespace().collect::<Vec<_>>().join(" ");
    if value.chars().count() > 60 {
        format!("{}…", value.chars().take(59).collect::<String>())
    } else {
        value
    }
}

/// Text for a cell of a Markdown table.
fn cell(text: &str) -> String {
    text.replace('|', "\\|").replace('\n', " ")
}

/// The places using component `name` (`Name {`), by file.
fn uses(name: &str, sources: &[Source], own: &str) -> Vec<String> {
    let mut out = Vec::new();
    for s in sources.iter().filter(|s| s.path != own && !s.path.contains("/tests/")) {
        if uses_type(&s.text, name) {
            out.push(s.path.clone());
        }
    }
    out
}

/// Whether `text` has a node of type `name` (`Name {`, not in a comment).
fn uses_type(text: &str, name: &str) -> bool {
    text.lines().any(|line| {
        let code = split_comment(line).0;
        let mut from = 0;
        while let Some(at) = code[from..].find(name) {
            let start = from + at;
            let end = start + name.len();
            let before = code[..start].chars().next_back();
            // `UI::Button {`: a component of an import with an alias.
            let ok_before = before.is_none_or(|c| !(c.is_alphanumeric() || c == '_' || c == '.' || c == ':'))
                || code[..start].ends_with("::");
            let after = code[end..].trim_start();
            if ok_before && after.starts_with('{') && !code[..start].trim_end().ends_with("struct") {
                return true;
            }
            from = end;
        }
        false
    })
}

fn components_md(components: &[Component], sources: &[Source]) -> String {
    let mut md = String::new();
    md.push_str(
        "<!-- Generated by `cargo run -p rml_doc` from rml_components/: do not edit, edit the \
         comments of the components. -->\n\n# The components\n\n\
         The components of `rml_components/`, imported with `import \"path/to/rml_components\"`. \
         Each is a `.rml` file: its root node's type is the base type, whose properties it has \
         too (`width`, `visible`, `anchors`…). Its properties, signals and functions are those \
         declared on its root node, with the comment above them; under **Set on**, the values it \
         gives to properties of its base type (`radius`, `color`…). The properties starting with `_` \
         are internal and left out here (they can still be read: nothing is private).\n\n",
    );
    for c in components {
        let _ = writeln!(md, "- [{}](#{})", c.name, c.name.to_lowercase());
    }
    for c in components {
        let _ = write!(md, "\n## {}\n\n", c.name);
        let _ = writeln!(md, "`{}` · base type `{}`\n", c.path, c.base);
        if !c.about.is_empty() {
            let _ = writeln!(md, "{}\n", c.about);
        }
        if !c.properties.is_empty() {
            md.push_str("| Property | Type | Default | |\n|---|---|---|---|\n");
            for p in &c.properties {
                let default = if p.default.is_empty() { String::new() } else { format!("`{}`", cell(&p.default)) };
                let _ = writeln!(md, "| `{}` | {} | {} | {} |", p.name, p.ty, default, cell(&p.about));
            }
            md.push('\n');
        }
        if !c.set.is_empty() {
            let _ = write!(md, "**Set on `{}`** (its values here, which an instance can change)\n\n", c.base);
            md.push_str("| Property | Type | Value | |\n|---|---|---|---|\n");
            for p in &c.set {
                let _ = writeln!(md, "| `{}` | {} | `{}` | {} |", p.name, p.ty, cell(&p.default), cell(&p.about));
            }
            md.push('\n');
        }
        if !c.signals.is_empty() {
            md.push_str("**Signals** (handled with `on_<name>:`)\n\n");
            for (name, about) in &c.signals {
                let sep = if about.is_empty() { "" } else { ": " };
                let _ = writeln!(md, "- `{name}`{sep}{}", about.replace('\n', " "));
            }
            md.push('\n');
        }
        if !c.functions.is_empty() {
            md.push_str("**Functions** (called with `$.instance.name(…)`)\n\n");
            for (signature, about) in &c.functions {
                let sep = if about.is_empty() { "" } else { ": " };
                let _ = writeln!(md, "- `{signature}`{sep}{}", about.replace('\n', " "));
            }
            md.push('\n');
        }
        let used = uses(&c.name, sources, &c.path);
        if !used.is_empty() {
            let links: Vec<String> = used.iter().map(|p| format!("[{}](../{p})", p.rsplit('/').next().unwrap())).collect();
            let _ = writeln!(md, "Used in: {}\n", links.join(", "));
        }
    }
    md
}

// ---------------------------------------------------------------------------
// Examples
// ---------------------------------------------------------------------------

struct Example {
    command: String,
    path: String,
    about: String,
    components: Vec<String>,
}

fn examples(root: &Path, components: &[Component]) -> Result<Vec<Example>, String> {
    let mut out = Vec::new();
    // The binaries of rml_example, with the comment above their `[[bin]]`.
    let manifest = read(&root.join("rml_example/Cargo.toml"))?;
    let mut comment = Vec::new();
    let mut bins: Vec<(String, String, String)> = Vec::new();
    for block in manifest.split("\n[[") {
        let (head, body) = block.split_once('\n').unwrap_or((block, ""));
        if head.trim() == "bin]]" {
            let table: toml::Table = toml::from_str(body.split("\n\n").next().unwrap_or("")).map_err(|e| e.to_string())?;
            let get = |k: &str| table.get(k).and_then(|v| v.as_str()).unwrap_or("").to_string();
            bins.push((get("name"), get("path"), comment.join(" ")));
        }
        // The comment at the end of this block is above the next one.
        comment = block.lines().rev().take_while(|l| l.starts_with('#')).map(|l| l.trim_start_matches('#').trim().to_string()).collect();
        comment.reverse();
    }
    for (name, path, comment) in bins {
        if name == "visual_tests" {
            continue;
        }
        let file = format!("rml_example/{path}");
        let text = read(&root.join(&file))?;
        let about = if comment.is_empty() { about_of(&text) } else { comment };
        out.push(Example { command: format!("cargo run -p rml_example --bin {name}"), components: used_components(&text, components), path: file, about });
    }
    // The time tracker: a crate of its own, its screens in .rml files.
    let main = "rml_example/timetracker/src/main.rs";
    let mut text = read(&root.join(main))?;
    let mut screens = Vec::new();
    files(&root.join("rml_example/timetracker/screens"), &[".rml"], &mut screens);
    for s in screens {
        text.push_str(&read(&s)?);
    }
    out.push(Example {
        command: "cargo run -p timetracker".into(),
        path: main.into(),
        about: about_of(&read(&root.join(main))?),
        components: used_components(&text, components),
    });
    Ok(out)
}

/// What an example shows: its `//!` comment (first paragraph), else the title of its window.
fn about_of(text: &str) -> String {
    let doc: Vec<&str> = text
        .lines()
        .take_while(|l| l.starts_with("//!"))
        .map(|l| l.trim_start_matches("//!").trim())
        .take_while(|l| !l.is_empty() && !l.starts_with("- "))
        .collect();
    if !doc.is_empty() {
        return doc.join(" ");
    }
    text.lines()
        .find_map(|l| l.trim().strip_prefix("window_title: \""))
        .and_then(|l| l.split('"').next())
        .map(|t| format!("Window \"{t}\"."))
        .unwrap_or_default()
}

fn used_components(text: &str, components: &[Component]) -> Vec<String> {
    components.iter().filter(|c| uses_type(text, &c.name)).map(|c| c.name.clone()).collect()
}

fn examples_md(examples: &[Example]) -> String {
    let mut md = String::from(
        "<!-- Generated by `cargo run -p rml_doc`: do not edit. An example's line is the comment \
         above its `[[bin]]` in rml_example/Cargo.toml, else the `//!` comment of its file, else \
         the title of its window. -->\n\n# The examples\n\n\
         Run them from `rml_example/` (they load `NotoSans-Regular.ttf` from the current \
         directory), the time tracker from `rml_example/timetracker/`.\n\n\
         | Example | File | What it shows | Components |\n|---|---|---|---|\n",
    );
    for e in examples {
        let file = e.path.rsplit('/').next().unwrap();
        let _ = writeln!(
            md,
            "| `{}` | [{file}](../{}) | {} | {} |",
            e.command,
            e.path,
            cell(&e.about),
            e.components.join(", ")
        );
    }
    md
}

// ---------------------------------------------------------------------------
// The excerpts of the guide
// ---------------------------------------------------------------------------

struct Excerpt {
    path: String,
    line: usize,
    code: String,
}

/// The excerpts marked in the sources (`// doc:begin NAME` … `// doc:end NAME`).
fn excerpts(sources: &[Source]) -> Result<BTreeMap<String, Excerpt>, String> {
    let mut out = BTreeMap::new();
    for s in sources {
        let lines: Vec<&str> = s.text.lines().collect();
        for (i, line) in lines.iter().enumerate() {
            let Some(name) = line.trim().strip_prefix("// doc:begin ") else { continue };
            let name = name.trim().to_string();
            let end = format!("// doc:end {name}");
            let Some(len) = lines[i + 1..].iter().position(|l| l.trim() == end) else {
                return Err(format!("{}:{}: `// doc:begin {name}` without `{end}`", s.path, i + 1));
            };
            let body: Vec<&str> = lines[i + 1..i + 1 + len]
                .iter()
                .copied()
                .filter(|l| !l.trim_start().starts_with("// doc:") && !l.trim_end().ends_with("// doc:hide"))
                .collect();
            let indent = body.iter().filter(|l| !l.trim().is_empty()).map(|l| l.len() - l.trim_start().len()).min().unwrap_or(0);
            let code = body.iter().map(|l| if l.len() >= indent { &l[indent..] } else { l.trim() }).collect::<Vec<_>>().join("\n");
            let excerpt = Excerpt { path: s.path.clone(), line: i + 2, code };
            if let Some(other) = out.insert(name.clone(), excerpt) {
                return Err(format!("two excerpts `{name}`: {} and {}", other.path, s.path));
            }
        }
    }
    Ok(out)
}

/// GUIDE.md with the code of its excerpts.
fn guide(root: &Path, sources: &[Source]) -> Result<String, String> {
    let excerpts = excerpts(sources)?;
    let text = read(&root.join("docs/GUIDE.md"))?;
    let mut out = String::new();
    let mut lines = text.lines();
    while let Some(line) = lines.next() {
        out.push_str(line);
        out.push('\n');
        let Some(name) = line.trim().strip_prefix("<!-- example ").and_then(|l| l.strip_suffix("-->")) else { continue };
        let name = name.trim();
        let e = excerpts.get(name).ok_or_else(|| format!("docs/GUIDE.md: no excerpt `{name}` (`// doc:begin {name}` in an example)"))?;
        // What was there, up to the end marker, is replaced.
        if !lines.by_ref().any(|l| l.trim() == "<!-- /example -->") {
            return Err(format!("docs/GUIDE.md: `<!-- example {name} -->` without `<!-- /example -->`"));
        }
        let lang = if e.path.ends_with(".rml") { "qml" } else { "rust" };
        let file = e.path.rsplit('/').next().unwrap();
        let _ = writeln!(out, "```{lang}\n{}\n```\n<sub>[{file}:{}](../{}#L{})</sub>", e.code, e.line, e.path, e.line);
        out.push_str("<!-- /example -->\n");
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The generated files are those in docs/: else `cargo run -p rml_doc`.
    #[test]
    fn docs_are_up_to_date() {
        let root = repo_root();
        for (path, content) in generate(&root).unwrap() {
            let on_disk = std::fs::read_to_string(root.join(&path)).unwrap_or_default();
            assert!(on_disk == content, "{path} is not up to date: run `cargo run -p rml_doc`");
        }
    }

    #[test]
    fn a_component_by_its_declarations() {
        let text = "// A box.\n// Second line.\nRectangle {\n    id: root_box\n    width: 10\n    \
                    // Its side.\n    number side: 4 // ignored\n    string _hidden: \"\"\n    \
                    bool on: true // On or off.\n\n    // Clicked.\n    signal clicked\n    \
                    fn go(n: f32) -> f32 {\n        Node { number deep: 1 }\n        n\n    }\n    \
                    Node { number child: 1 }\n}\n";
        let c = parse_component("Box".into(), "Box.rml".into(), text);
        assert_eq!(c.about, "A box. Second line.");
        assert_eq!(c.base, "Rectangle");
        let props: Vec<(&str, &str, &str)> = c.properties.iter().map(|p| (p.name.as_str(), p.default.as_str(), p.about.as_str())).collect();
        assert_eq!(props, [("side", "4", "Its side."), ("on", "true", "On or off.")]);
        assert_eq!(c.signals, [("clicked".to_string(), "Clicked.".to_string())]);
        assert_eq!(c.functions, [("fn go(n: f32) -> f32".to_string(), String::new())]);
    }

    #[test]
    fn the_values_given_to_the_base_type() {
        let base = "Rectangle {\n    id: root_b\n    anchors: fill\n    // Round.\n    radius: 4\n    width: if a {\n        1.0\n    } else { 2.0 }\n    \
                    tab_stop: true\n    number size: 2\n    on_click: {}\n    _h: 1\n    misspelled: 1\n}\n";
        let fancy = "Box {\n    id: root_f\n    size: 3\n    height: 5\n}\n";
        let mut cs = vec![
            parse_component("Box".into(), "Box.rml".into(), base),
            parse_component("Fancy".into(), "Fancy.rml".into(), fancy),
        ];
        set_on_base(&mut cs);
        let set = |c: &Component| c.set.iter().map(|p| format!("{} {} {} {}", p.name, p.ty, p.default, p.about)).collect::<Vec<_>>();
        assert_eq!(set(&cs[0]), ["radius number 4 Round.", "width number if a { … ", "tab_stop bool true "]);
        assert_eq!(set(&cs[1]), ["size number 3 ", "height number 5 "]);
    }

    #[test]
    fn a_node_of_a_type_is_found_not_a_struct_or_a_longer_name() {
        assert!(uses_type("    Button { id: b }", "Button"));
        assert!(!uses_type("struct Button {", "Button"));
        assert!(!uses_type("    FancyButton {", "Button"));
        assert!(!uses_type("    // Button {", "Button"));
        assert!(uses_type("    UI::Button {", "Button"));
    }
}
