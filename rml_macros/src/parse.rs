//! Parsing of the RML syntax: imports, nodes, properties, functions.
//!
//! The input is parsed once. What may use the `$` syntax, which is not Rust (property
//! blocks and expressions, function bodies), is kept as tokens and resolved during code
//! generation, once the components are expanded and the ids known.

use proc_macro2::{Delimiter, Span, TokenStream, TokenTree};
use quote::quote;
use std::cell::RefCell;
use std::collections::{BTreeSet, HashMap};
use std::fs;
use std::path::{Path, PathBuf};
use syn::ext::IdentExt;
use syn::parse::{Parse, ParseBuffer, ParseStream};
use syn::{Expr, ExprPath, Ident, Lit, LitStr, Member, Token};

use crate::structs::*;

thread_local! {
    /// Component files read during the current `rml!` expansion. The macro emits one
    /// `include_bytes!` per file so that cargo rebuilds the crate when a `.rml` changes
    /// (a proc macro reading files with `std::fs` is invisible to cargo's change tracking).
    static TRACKED_FILES: RefCell<BTreeSet<PathBuf>> = const { RefCell::new(BTreeSet::new()) };
}

/// Forget the files tracked by a previous `rml!` expansion.
pub fn reset_tracked_files() {
    TRACKED_FILES.with(|f| f.borrow_mut().clear());
}

/// Record a file the expansion depends on (stored as an absolute path).
pub fn track_file(path: &Path) {
    if let Ok(abs) = path.canonicalize() {
        TRACKED_FILES.with(|f| {
            f.borrow_mut().insert(abs);
        });
    }
}

/// Files recorded since the last `reset_tracked_files`, sorted.
pub fn take_tracked_files() -> Vec<PathBuf> {
    TRACKED_FILES.with(|f| std::mem::take(&mut *f.borrow_mut()).into_iter().collect())
}

/// A color known at compile time, as a property value.
fn color_value([r, g, b, a]: [f32; 4]) -> Value {
    Value::Block(quote! { Color::new(#r, #g, #b, #a) })
}

/// A string literal on a color property: converted at compile time, or a compile error.
fn color_string_value(lit: &LitStr) -> syn::Result<Value> {
    rml_types::color::parse_color(&lit.value()).map(color_value).ok_or_else(|| {
        syn::Error::new(
            lit.span(),
            format!(
                "invalid color {:?}: expected a color name (red, transparent, …), #RGB, #RRGGBB, \
                 #RRGGBBAA, rgb(r, g, b) or rgba(r, g, b, a)",
                lit.value()
            ),
        )
    })
}

/// Resolve an `import "dir"` path.
/// - absolute paths are kept;
/// - inside a component file, relative paths are resolved from that file's directory;
/// - in the root `rml!`, relative paths are resolved from the crate root (CARGO_MANIFEST_DIR)
///   and not from rustc's working directory, which is the workspace root in a workspace.
///   The working directory is still tried as a fallback for compatibility.
pub fn resolve_import_path(import_path: &str, parent_path: &str) -> PathBuf {
    let p = Path::new(import_path);
    if p.is_absolute() {
        return p.to_path_buf();
    }
    if !parent_path.is_empty() {
        return Path::new(parent_path).parent().unwrap_or(Path::new("")).join(p);
    }
    if let Ok(dir) = std::env::var("CARGO_MANIFEST_DIR") {
        let candidate = Path::new(&dir).join(p);
        if candidate.is_dir() {
            return candidate;
        }
    }
    p.to_path_buf()
}

pub fn load_components_from_path(path: &Path) -> Result<Vec<ComponentDefinition>, Box<dyn std::error::Error>> {
    if !path.is_dir() {
        return Err(format!("component directory '{}' not found", path.display()).into());
    }

    let mut components = Vec::new();
    for entry in fs::read_dir(path)? {
        let file_path = entry?.path();
        if file_path.extension().and_then(|s| s.to_str()) == Some("rml") {
            track_file(&file_path);
            let Some(name) = file_path.file_stem().and_then(|s| s.to_str()) else { continue };
            components.push(ComponentDefinition {
                name: name.to_string(),
                path: file_path.to_string_lossy().into_owned(),
            });
        }
    }
    Ok(components)
}


// Function to parse a property key; it can be a simple identifier or a composed one (base.field)
pub fn parse_property_key(input: ParseStream) -> syn::Result<PropertyKey> {
    let expr: Expr = input.parse()?;

    match expr {
        // it's a simple identifier : `width`
        Expr::Path(ExprPath { path, .. }) if path.segments.len() == 1 => {
            let ident = path.segments[0].ident.clone();
            Ok(PropertyKey::Simple(ident))
        }

        // it's a composed identifier (fake field access) : `layout.fill_width`
        Expr::Field(field_expr) => {
            if let Expr::Path(ExprPath { path, .. }) = &*field_expr.base {
                if path.segments.len() == 1 {
                    let base = path.segments[0].ident.clone();

                    if let Member::Named(field_ident) = &field_expr.member {
                        return Ok(PropertyKey::Composed {
                            base,
                            field: field_ident.clone()
                        });
                    }
                }
            }
            Err(input.error("Invalid field access in property"))
        }

        _ => Err(input.error("Expected simple identifier or field access (base.field)"))
    }
}

/// Stand-in for `$` while finding where an expression ends: `$.node.prop` is not Rust,
/// `__rml_dollar.node.prop` is.
const DOLLAR_STAND_IN: &str = "__rml_dollar";

/// `tokens` with each `$` replaced by [`DOLLAR_STAND_IN`], without the mark the assignments
/// of a component have after their `$` (see [`crate::format::mark_keep_binding`]). Returns,
/// for each token of the result, the index in `tokens` of the token it stands for.
fn dollar_stand_in(tokens: &[TokenTree]) -> (TokenStream, Vec<usize>) {
    let (mut out, mut from) = (Vec::new(), Vec::new());
    let mut i = 0;
    while i < tokens.len() {
        from.push(i);
        out.push(match &tokens[i] {
            TokenTree::Punct(p) if p.as_char() == '$' => {
                if crate::format::is_keep_marker(tokens.get(i + 1)) {
                    i += 1;
                }
                TokenTree::Ident(Ident::new(DOLLAR_STAND_IN, p.span()))
            }
            TokenTree::Group(g) => {
                let inner: Vec<TokenTree> = g.stream().into_iter().collect();
                let mut group = proc_macro2::Group::new(g.delimiter(), dollar_stand_in(&inner).0);
                group.set_span(g.span());
                TokenTree::Group(group)
            }
            other => other.clone(),
        });
        i += 1;
    }
    (out.into_iter().collect(), from)
}

/// Parse an expression that may use the `$` syntax (`$.node.prop / 2.0`). Returns the
/// tokens as written, and the expression with `$` replaced by a stand-in identifier.
fn parse_value_expr(content: &ParseBuffer) -> syn::Result<(TokenStream, Expr)> {
    // Plain Rust (`$` only inside a macro call, if any).
    if content.fork().parse::<Expr>().is_ok() {
        let expr: Expr = content.parse()?;
        return Ok((quote! { #expr }, expr));
    }
    let rest: Vec<TokenTree> = content.fork().parse::<TokenStream>()?.into_iter().collect();
    let (stand_in, from) = dollar_stand_in(&rest);
    let (expr, left) = syn::parse::Parser::parse2(
        |input: ParseStream| {
            let expr: Expr = input.parse()?;
            let left: TokenStream = input.parse()?;
            Ok((expr, left.into_iter().count()))
        },
        stand_in,
    )?;
    // The tokens of `rest` before the first one the expression leaves.
    let used = from.get(from.len() - left).copied().unwrap_or(rest.len());
    let mut tokens = TokenStream::new();
    for _ in 0..used {
        tokens.extend(std::iter::once(content.parse::<TokenTree>()?));
    }
    Ok((tokens, expr))
}

/// Whether the value of `key` is a word rather than an expression: the keywords of
/// `anchors` (`fill`, `top | left`), `accepted_buttons` (`left | right`, `none`) and
/// `rendering`, `elide`, `wrap`, `align`, the names given by `id` and `model`, the types of
/// `model.role: type`.
fn takes_words(key: &PropertyKey) -> bool {
    match key {
        PropertyKey::Simple(name) => {
            matches!(
                name.to_string().as_str(),
                "id" | "model" | "anchors" | "accepted_buttons" | "rendering" | "elide" | "wrap" | "align"
            )
        }
        PropertyKey::Composed { base, .. } => base == "model",
        PropertyKey::Signal(_) => true,
        PropertyKey::Animate(_) | PropertyKey::Mutex(_) => false,
    }
}

/// The value of the property `key`:
/// - a block `{ … }`, Rust code that may use the `$` syntax;
/// - a hex color, `#1e1e1e`;
/// - for a property that takes words (see [`takes_words`]), a word, or words joined by `|`;
/// - otherwise an expression, as in a block, ending where the next property or node
///   starts: a literal, a constant (`HDR_H`), a call (`rgba(60, 62, 72, 255)`), the
///   `$` syntax (`-$.grid.scroll_x`, `$.this.index as f32 * CELL_W`).
pub fn property_parse(content: &ParseBuffer, key: &PropertyKey) -> Result<Value, syn::Error> {
    // --- #RGB, #RGBA, #RRGGBB or #RRGGBBAA hex color ---
    // The digits after `#` are one token whose kind depends on the first character:
    //   #aabbcc → Ident("aabbcc");  #3c3c3f → int literal "3" + suffix "c3c3f";
    //   #1e1e1e / #2e3440 → float literals (exponent);  #0000ff → int literal "0000" + "ff".
    // So we use the token's source text: `base10_digits()` would normalise `0000ff` to `0ff`.
    if content.peek(Token![#]) {
        let fork = content.fork();
        fork.parse::<Token![#]>().ok();
        let raw = match fork.parse::<TokenTree>() {
            Ok(TokenTree::Ident(i)) => Some(i.to_string()),
            Ok(TokenTree::Literal(l)) => Some(l.to_string()),
            _ => None,
        };
        if let Some(color) = raw.as_deref().and_then(rml_types::color::parse_hex_color) {
            // Valid — consume the same tokens from content
            content.parse::<Token![#]>()?;
            content.parse::<TokenTree>()?;
            return Ok(color_value(color));
        }
        // Not a valid hex — fall through without consuming
    }

    if content.peek(syn::token::Brace) {
        // Capture the raw token content of the brace group.
        // We do NOT attempt to parse it as a syn::Block because it may contain
        // `$.node.prop` expressions which are not valid Rust syntax.
        // The transformation happens later during code generation.
        let inner;
        syn::braced!(inner in content);
        let raw_tokens: TokenStream = inner.parse()?;
        return Ok(Value::Block(raw_tokens));
    }

    let words = takes_words(key);
    if words && content.peek(Ident) && content.peek2(Token![|]) {
        // Words joined by `|`: `top | left` → `top__left`.
        let mut composed_value = String::new();
        loop {
            let ident: Ident = content.parse()?;
            composed_value.push_str(&ident.to_string());
            if content.peek(Token![|]) {
                content.parse::<Token![|]>()?;
                composed_value.push_str("__");
                continue;
            }
            break;
        }
        return Ok(Value::Ident(Ident::new(&composed_value, Span::call_site())));
    }

    match parse_value_expr(content) {
        Ok((tokens, expr)) => Ok(match expr {
            Expr::Lit(syn::ExprLit { lit, .. }) => Value::Lit(lit),
            // `-5`: a literal too.
            Expr::Unary(syn::ExprUnary { op: syn::UnOp::Neg(_), expr: ref operand, .. })
                if matches!(**operand, Expr::Lit(syn::ExprLit { lit: Lit::Int(_) | Lit::Float(_), .. })) =>
            {
                Value::Lit(syn::parse2(tokens)?)
            }
            Expr::Path(ref path) if words && path.qself.is_none() && path.path.segments.len() == 1 => {
                Value::Ident(path.path.segments[0].ident.clone())
            }
            _ => Value::Block(tokens),
        }),
        // A Rust keyword as a word (`rendering: super`).
        Err(_) if words && content.peek(Ident::peek_any) => Ok(Value::Ident(content.call(Ident::parse_any)?)),
        Err(e) => Err(syn::Error::new(
            e.span(),
            format!("expected the value of `{}`: an expression, a block {{ … }} or a color #RRGGBB ({})", key, e),
        )),
    }
}

/// The duration (ms) and the easing of `animate width: 200 ease_in`, as the code of a pair.
fn animation_parse(content: &ParseBuffer) -> syn::Result<Value> {
    let (duration, _) = parse_value_expr(content)
        .map_err(|e| syn::Error::new(e.span(), format!("expected the duration of the animation, in milliseconds ({e})")))?;
    let mut variant = "EaseOut";
    // A word that isn't the next property or node.
    if content.peek(Ident) && !content.peek2(Token![:]) {
        let word = content.fork().parse::<Ident>()?.to_string();
        if let Some((_, v)) = rml_types::EASINGS.iter().find(|(name, _)| *name == word) {
            content.parse::<Ident>()?;
            variant = v;
        } else if word.starts_with("ease") || word.starts_with("lin") {
            let words: Vec<&str> = rml_types::EASINGS.iter().map(|(name, _)| *name).collect();
            return Err(content.error(format!("`{word}` is not an easing: expected {}", words.join(", "))));
        }
    }
    let easing = Ident::new(variant, Span::call_site());
    Ok(Value::Block(quote! { ((#duration) as f32, Easing::#easing) }))
}

/// The value of a typed property declared without one (`string name`).
fn default_value(property_type: &PropertyType) -> Value {
    match property_type {
        PropertyType::Number => Value::Lit(syn::parse_quote!(0.0)),
        PropertyType::Bool => Value::Lit(syn::parse_quote!(false)),
        PropertyType::Color => color_value([0.0, 0.0, 0.0, 0.0]),
        _ => Value::Lit(syn::parse_quote!("")),
    }
}

/// `fn name(params) -> Ret { body }`, kept as tokens: the body may use the `$` syntax.
fn parse_fn(input: ParseStream) -> syn::Result<RmlFn> {
    input.parse::<Token![fn]>()?;
    let name: Ident = input.parse()?;
    let mut rest = TokenStream::new();
    loop {
        if input.is_empty() {
            return Err(syn::Error::new(name.span(), format!("fn `{}` has no body", name)));
        }
        let tt: TokenTree = input.parse()?;
        let is_body = matches!(&tt, TokenTree::Group(g) if g.delimiter() == Delimiter::Brace);
        rest.extend(std::iter::once(tt));
        if is_body {
            return Ok(RmlFn { name, rest, owner: None });
        }
    }
}

impl RmlParser {
    /// Parse an `rml!` input or a component file (`path`: the file, for relative imports).
    pub fn parse_with_path(input: ParseStream, path: &str) -> syn::Result<Self> {
        let mut components = HashMap::new();
        // Parse imports first
        while input.peek(Ident) && input.peek2(LitStr) {
            // Check if this is an import statement by looking ahead
            let fork = input.fork();
            if let Ok(ident) = fork.parse::<Ident>() {
                if ident == "import" {
                    let import: ImportStatement = input.parse()?;

                    // Load components from the import path
                    let resolved_path = resolve_import_path(&import.path, path);
                    let loaded_components = load_components_from_path(&resolved_path)
                        .map_err(|e| syn::Error::new(
                            import.span,
                            format!("import \"{}\": {} (resolved to '{}')", import.path, e, resolved_path.display()),
                        ))?;
                    for component in loaded_components {
                        let component_name = if let Some(alias) = &import.alias {
                            format!("{}::{}", alias, component.name)
                        } else {
                            component.name.clone()
                        };
                        components.insert(component_name, component);
                    }
                    continue;
                }
            }
            break;
        }

        // Parse the root node
        let root_node: RmlNode = input.parse()?;

        Ok(RmlParser {
            components,
            root_node
        })
    }
}


impl Parse for RmlParser {
    fn parse(input: ParseStream) -> syn::Result<Self> {
        Self::parse_with_path(input, "")
    }
}

impl Parse for ImportStatement {
    fn parse(input: ParseStream) -> syn::Result<Self> {
        // Parse "import" as an identifier
        let import_keyword: Ident = input.parse()?;
        if import_keyword != "import" {
            return Err(syn::Error::new(import_keyword.span(), "Expected 'import'"));
        }

        let path_str: LitStr = input.parse()?;
        let path = path_str.value();

        let alias = if input.peek(Token![as]) {
            input.parse::<Token![as]>()?;
            let alias_ident: Ident = input.parse()?;
            Some(alias_ident.to_string())
        } else {
            None
        };

        Ok(ImportStatement { path, alias, span: path_str.span() })
    }
}

impl Parse for RmlNode {
    fn parse(input: ParseStream) -> syn::Result<Self> {
        // node name can be a sigle Ident or Ident . Ident
        let _ident_tok: Ident = input.parse()?;
        let _span = _ident_tok.span();
        let mut _ident = _ident_tok.to_string();
        if input.peek(Token![::]) {
            input.parse::<Token![::]>()?;
            let second_ident: Ident = input.parse()?;
            _ident = format!("{}::{}", _ident, second_ident);
        }

        let content;
        syn::braced!(content in input);

        let mut properties = Vec::new();
        let mut children = Vec::new();
        let mut functions = Vec::new();
        let mut own_functions: Vec<RmlFn> = Vec::new();

        while !content.is_empty() {
            if content.peek(Token![fn]) {
                own_functions.push(parse_fn(&content)?);
                continue;
            }

            // Check for signal declaration first
            if content.peek(Ident) {
                let fork = content.fork();
                if let Ok(keyword) = fork.parse::<Ident>() {
                    if keyword == "signal" {
                        // parse signal declaration: signal identifier
                        content.parse::<Ident>()?; // consume "signal" string
                        let signal_name: Ident = content.parse()?;
                        content.parse::<Token![,]>().ok();
                        // add signal as a special property
                        properties.push((PropertyType::Signal, PropertyKey::Signal(signal_name), Value::Ident(Ident::new("signal", Span::call_site()))));
                        continue;
                    }

                    if keyword == "animate" && content.peek2(Token![$]) {
                        let fork = content.fork();
                        fork.parse::<Ident>()?;
                        let dollar: Token![$] = fork.parse()?;
                        return Err(syn::Error::new(
                            dollar.span,
                            "`animate` takes the name of a property of this node: `animate width: 200`, not `$.node.width`",
                        ));
                    }
                    if keyword == "animate" && content.peek2(Ident) {
                        content.parse::<Ident>()?; // "animate"
                        let property: Ident = content.parse()?;
                        content.parse::<Token![:]>()?;
                        let value = animation_parse(&content)?;
                        content.parse::<Token![,]>().ok();
                        properties.push((PropertyType::Unknown, PropertyKey::Animate(property), value));
                        continue;
                    }

                    // `mutex string name: value` (the value is optional): a typed property that
                    // threads read and write.
                    if keyword == "mutex" && content.peek2(Ident) {
                        content.parse::<Ident>()?; // "mutex"
                        let type_word: Ident = content.parse()?;
                        let property_type = match type_word.to_string().as_str() {
                            "number" => PropertyType::Number,
                            "bool" => PropertyType::Bool,
                            "string" => PropertyType::String,
                            "color" => PropertyType::Color,
                            other => {
                                return Err(syn::Error::new(
                                    type_word.span(),
                                    format!("`mutex {other}`: a mutex property is a `number`, a `bool`, a `string` or a `color`"),
                                ))
                            }
                        };
                        let name: Ident = content.parse()?;
                        let key = PropertyKey::Simple(name.clone());
                        let value = if content.peek(Token![:]) {
                            content.parse::<Token![:]>()?;
                            let value = property_parse(&content, &key)?;
                            match (&property_type, value) {
                                (PropertyType::Color, Value::Lit(Lit::Str(s))) => color_string_value(&s)?,
                                (_, v) => v,
                            }
                        } else {
                            default_value(&property_type)
                        };
                        content.parse::<Token![,]>().ok();
                        properties.push((property_type, key, value));
                        properties.push((PropertyType::Unknown, PropertyKey::Mutex(name), Value::Lit(syn::parse_quote!(true))));
                        continue;
                    }

                    if keyword == "number" || keyword == "bool" || keyword == "string" || keyword == "color" {

                        let property_type = match keyword.to_string().as_str() {
                            "number" => PropertyType::Number,
                            "bool" => PropertyType::Bool,
                            "string" => PropertyType::String,
                            "color" => PropertyType::Color,
                            _ => PropertyType::Unknown,
                        };

                        // Lookahead: only treat as "type_keyword name: value" if the fork
                        // (which already consumed the keyword) has a valid key followed by ":".
                        // If not (e.g. `color: DARKGRAY` where `color` IS the property name),
                        // fall through to the regular property-name parser below.
                        if let Ok(_key) = parse_property_key(&fork) {
                            // `string name` without a value: the type's default.
                            let next_is_property = fork.is_empty() || fork.peek(Ident) || fork.peek(Token![fn]);
                            if matches!(_key, PropertyKey::Simple(_)) && !fork.peek(Token![:]) && next_is_property {
                                content.parse::<Ident>()?; // type keyword
                                let key = parse_property_key(&content)?;
                                content.parse::<Token![,]>().ok();
                                let value = default_value(&property_type);
                                properties.push((property_type, key, value));
                                continue;
                            }
                            if fork.peek(Token![:]) {
                                content.parse::<Ident>()?; // consume type keyword
                                let key = parse_property_key(&content)?;
                                content.parse::<Token![:]>()?;
                                let value = property_parse(&content, &key)?;
                                content.parse::<Token![,]>().ok();
                                let value = match (&property_type, value) {
                                    (PropertyType::Color, Value::Lit(Lit::Str(s))) => color_string_value(&s)?,
                                    (_, v) => v,
                                };
                                properties.push((property_type, key, value));
                                continue;
                            }
                        }
                    }
                }
            }

            // will try to parse the property first
            let fork = content.fork();

            // try to parse a property key
            if let Ok(_key) = parse_property_key(&fork) {
                if fork.peek(Token![:]) {
                    // assume it's a property
                    let key = parse_property_key(&content)?;
                    content.parse::<Token![:]>()?;
                    let value = property_parse(&content, &key)?;
                    content.parse::<Token![,]>().ok();
                    // A string on a property named `color` or `*_color` is a color, checked
                    // here. Keep PropertyType::Unknown to avoid triggering component-override
                    // warnings.
                    let key_str = key.to_string();
                    let value = match value {
                        Value::Lit(Lit::Str(s)) if key_str == "color" || key_str.ends_with("_color") => {
                            color_string_value(&s)?
                        }
                        v => v,
                    };
                    properties.push((PropertyType::Unknown, key, value));
                    continue;
                }
            }

            // if we are here, it's not a property; try to parse a child node
            if content.peek(Ident) {
                let mut child: RmlNode = content.parse()?;
                // Functions are hoisted to the root of the file.
                functions.append(&mut child.functions);
                children.push(child);
            } else {
                return Err(content.error("Unexpected token"));
            }
        }

        let mut node = Self {
            _ident,
            _span,
            properties,
            children,
            functions: Vec::new(),
            scope: None,
        };
        let owner = node.explicit_id();
        for f in &mut own_functions {
            f.owner = owner.clone();
        }
        own_functions.append(&mut functions);
        node.functions = own_functions;
        Ok(node)
    }
}
