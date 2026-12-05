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
fn color_value(c: rml_core::prelude::Color) -> Value {
    let (r, g, b, a) = (c.r, c.g, c.b, c.a);
    Value::Block(quote! { Color::new(#r, #g, #b, #a) })
}

/// A string literal on a color property: converted at compile time, or a compile error.
fn color_string_value(lit: &LitStr) -> syn::Result<Value> {
    rml_core::parse_color(&lit.value()).map(color_value).ok_or_else(|| {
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

fn dollar_stand_in(ts: TokenStream) -> TokenStream {
    ts.into_iter()
        .map(|t| match t {
            TokenTree::Punct(p) if p.as_char() == '$' => TokenTree::Ident(Ident::new(DOLLAR_STAND_IN, p.span())),
            TokenTree::Group(g) => {
                let mut group = proc_macro2::Group::new(g.delimiter(), dollar_stand_in(g.stream()));
                group.set_span(g.span());
                TokenTree::Group(group)
            }
            other => other,
        })
        .collect()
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
    let stand_in = dollar_stand_in(rest.iter().cloned().collect());
    let (expr, left) = syn::parse::Parser::parse2(
        |input: ParseStream| {
            let expr: Expr = input.parse()?;
            let left: TokenStream = input.parse()?;
            Ok((expr, left.into_iter().count()))
        },
        stand_in,
    )?;
    let mut tokens = TokenStream::new();
    for _ in 0..rest.len() - left {
        tokens.extend(std::iter::once(content.parse::<TokenTree>()?));
    }
    Ok((tokens, expr))
}

pub fn property_parse(content: &ParseBuffer) -> Result<Value, syn::Error> {
    let value: Value;

    // --- rgb(r, g, b) / rgba(r, g, b, a) color literals ---
    if content.peek(Ident) {
        let fork = content.fork();
        let fn_name: Ident = fork.parse()?;
        let fn_str = fn_name.to_string();
        if (fn_str == "rgb" || fn_str == "rgba") && fork.peek(syn::token::Paren) {
            content.parse::<Ident>()?; // consume rgb/rgba
            let args_buf;
            syn::parenthesized!(args_buf in content);
            let r: Expr = args_buf.parse()?;
            args_buf.parse::<Token![,]>()?;
            let g: Expr = args_buf.parse()?;
            args_buf.parse::<Token![,]>()?;
            let b: Expr = args_buf.parse()?;
            let a_ts = if fn_str == "rgba" {
                args_buf.parse::<Token![,]>()?;
                let a: Expr = args_buf.parse()?;
                match &a {
                    // Integer literal: 0–255, like r, g, b and Color::from_rgba (`rgba(0, 0, 0, 90)`).
                    Expr::Lit(syn::ExprLit { lit: Lit::Int(_), .. }) => quote! { (#a) as f32 / 255.0 },
                    // Decimal literal or expression: 0.0–1.0 (`rgba(0, 0, 255, 0.5)`).
                    _ => quote! { (#a) as f32 },
                }
            } else {
                quote! { 1.0f32 }
            };
            let ts = quote! { Color::new((#r) as f32 / 255.0, (#g) as f32 / 255.0, (#b) as f32 / 255.0, #a_ts) };
            return Ok(Value::Block(ts));
        }
    }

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
        if let Some(color) = raw.as_deref().and_then(rml_core::color::parse_hex_color) {
            // Valid — consume the same tokens from content
            content.parse::<Token![#]>()?;
            content.parse::<TokenTree>()?;
            return Ok(color_value(color));
        }
        // Not a valid hex — fall through without consuming
    }

    // An expression starting with `$` (`text: $.todos.model.text`, `x: $.a.w / 2.0`):
    // kept as written, resolved during code generation.
    if matches!(content.fork().parse::<TokenTree>(), Ok(TokenTree::Punct(ref p)) if p.as_char() == '$') {
        let (tokens, _) = parse_value_expr(content)?;
        return Ok(Value::Block(tokens));
    }

    if content.peek(Lit) {
        value = Value::Lit(content.parse()?);
    } else if content.peek(Ident) {
        if content.peek(Ident) && content.peek2(Token![|]) {
            // handle composed values with |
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
            value = Value::Ident(Ident::new(&composed_value, Span::call_site()));
        } else {
            // A full expression: an identifier (`fill`, `DARKGRAY`), a path, a call...
            let (tokens, expr) = parse_value_expr(content)?;
            match expr {
                Expr::Path(ref path_expr) if path_expr.path.segments.len() == 1 && path_expr.qself.is_none() => {
                    value = Value::Ident(path_expr.path.segments[0].ident.clone());
                }
                _ => {
                    value = Value::Block(tokens);
                }
            }
        }
    } else if content.peek(syn::token::Brace) {
        // Capture the raw token content of the brace group.
        // We do NOT attempt to parse it as a syn::Block because it may contain
        // `$.node.prop` expressions which are not valid Rust syntax.
        // The transformation happens later during code generation.
        let inner;
        syn::braced!(inner in content);
        let raw_tokens: TokenStream = inner.parse()?;
        value = Value::Block(raw_tokens);
    } else {
        // Last resort: try raw token tree — handles keywords used as values (e.g. `bool`, `u32`)
        // syn::Ident == proc_macro2::Ident, so we can reuse the ident directly without Ident::new()
        if let Ok(TokenTree::Ident(i)) = content.parse::<TokenTree>() {
            value = Value::Ident(i);
        } else {
            return Err(content.error("Expected literal, identifier, block, rgb(...), rgba(...), or #RRGGBB"));
        }
    }
    Ok(value)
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
            return Ok(RmlFn { name, rest });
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

        while !content.is_empty() {
            if content.peek(Token![fn]) {
                functions.push(parse_fn(&content)?);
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
                            if fork.peek(Token![:]) {
                                content.parse::<Ident>()?; // consume type keyword
                                let key = parse_property_key(&content)?;
                                content.parse::<Token![:]>()?;
                                let value = property_parse(&content)?;
                                content.parse::<Token![,]>().ok();
                                // color type + bare ident (e.g. DARKGRAY) → wrap in block
                                let value = match (&property_type, value) {
                                    (PropertyType::Color, Value::Ident(ident)) => Value::Block(quote! { #ident }),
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
                    let value = property_parse(&content)?;
                    content.parse::<Token![,]>().ok();
                    // infer Color type from property name ending with "color"
                    // For color-named properties with a bare ident (e.g. `color: DARKGRAY`),
                    // wrap the ident in a block so it goes through the initializer path
                    // where `.into()` converts it to AbstractValue::Color at runtime.
                    // Keep PropertyType::Unknown to avoid triggering component-override warnings.
                    let key_str = key.to_string();
                    let value = if key_str == "color" || key_str.ends_with("_color") {
                        match value {
                            Value::Ident(ident) => Value::Block(quote! { #ident }),
                            Value::Lit(Lit::Str(s)) => color_string_value(&s)?,
                            v => v,
                        }
                    } else {
                        value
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

        Ok(Self {
            _ident,
            _span,
            properties,
            children,
            functions,
        })
    }
}
