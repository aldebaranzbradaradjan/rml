
use proc_macro2::Span;
use quote::{format_ident, quote, quote_spanned};
use rml_core::prelude::{warn, RED, WHITE};
use syn::parse::{Parse, ParseBuffer, ParseStream};
use syn::{Ident, Lit, Token, Expr, ExprPath, Member, LitStr};
use rml_core::{AbstractValue, ItemTypeEnum};
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::cell::RefCell;
use std::collections::BTreeSet;
use regex::Regex;

use crate::structs::*;
use crate::format::*;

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

pub fn load_components_from_path(path: &str) -> Result<Vec<ComponentDefinition>, Box<dyn std::error::Error>> {
    let mut components = Vec::new();
    
    // Get the directory path relative to the current file
    let components_dir = Path::new(path);
    
    if !components_dir.exists() || !components_dir.is_dir() {
        return Err(format!("Component directory '{}' not found", path).into());
    }
    
    // Read all .rml files in the directory
    for entry in fs::read_dir(components_dir)? {
        let entry = entry?;
        let file_path = entry.path();
        
        if file_path.extension().and_then(|s| s.to_str()) == Some("rml") {
            track_file(&file_path);
            let component_name = file_path
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or("UnknownComponent")
                .to_string();

            components.push(ComponentDefinition {
                name: component_name,
                path: file_path.as_path().to_str().unwrap().to_string(),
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
            let ident = path.segments.first().unwrap().ident.clone();
            Ok(PropertyKey::Simple(ident))
        }
        
        // it's a composed identifier (fake field access) : `layout.fill_width`
        Expr::Field(field_expr) => {
            if let Expr::Path(ExprPath { path, .. }) = &*field_expr.base {
                if path.segments.len() == 1 {
                    let base = path.segments.first().unwrap().ident.clone();
                    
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

pub fn property_parse(content: &ParseBuffer, _pre_parse: bool) -> Result<Value, syn::Error> {
    let value: Value;

    // --- rgb(r, g, b) / rgba(r, g, b, a) color literals ---
    if content.peek(Ident) {
        let fork = content.fork();
        let fn_name: Ident = fork.parse().unwrap();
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
        let raw = match fork.parse::<proc_macro2::TokenTree>() {
            Ok(proc_macro2::TokenTree::Ident(i)) => Some(i.to_string()),
            Ok(proc_macro2::TokenTree::Literal(l)) => Some(l.to_string()),
            _ => None,
        };
        if let Some(color) = raw.as_deref().and_then(rml_core::color::parse_hex_color) {
            // Valid — consume the same tokens from content
            content.parse::<Token![#]>()?;
            content.parse::<proc_macro2::TokenTree>()?;
            return Ok(color_value(color));
        }
        // Not a valid hex — fall through without consuming
    }

    // Handle bare dollar-chain expressions: $.ident(.ident)* without braces
    // e.g. `text: $.todos.model.text`
    {
        let fork = content.fork();
        let is_dollar = matches!(
            fork.parse::<proc_macro2::TokenTree>(),
            Ok(proc_macro2::TokenTree::Punct(ref p)) if p.as_char() == '$'
        );
        if is_dollar {
            let mut tokens: Vec<proc_macro2::TokenTree> = vec![];
            let dollar: proc_macro2::TokenTree = content.parse()?;
            tokens.push(dollar);
            // Consume `. ident` chains greedily
            loop {
                if !content.peek(Token![.]) { break; }
                let dot: proc_macro2::TokenTree = content.parse()?;
                tokens.push(dot);
                if content.is_empty() { break; }
                let next: proc_macro2::TokenTree = content.parse()?;
                tokens.push(next);
            }
            let ts: proc_macro2::TokenStream = tokens.into_iter().collect();
            return Ok(Value::Block(ts));
        }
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
            // Parse a full expression — handles simple idents AND post-transformation
            // method chains like `engine.get_string_property_of_node(...)`.
            let expr: syn::Expr = content.parse()?;
            match expr {
                syn::Expr::Path(ref path_expr) if path_expr.path.segments.len() == 1 && path_expr.qself.is_none() => {
                    value = Value::Ident(path_expr.path.segments.first().unwrap().ident.clone());
                }
                other => {
                    value = Value::Block(quote! { #other });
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
        let raw_tokens: proc_macro2::TokenStream = inner.parse()?;
        value = Value::Block(raw_tokens);
    } else {
        // Last resort: try raw token tree — handles keywords used as values (e.g. `bool`, `u32`)
        // syn::Ident == proc_macro2::Ident, so we can reuse the ident directly without Ident::new()
        if let Ok(proc_macro2::TokenTree::Ident(i)) = content.parse::<proc_macro2::TokenTree>() {
            value = Value::Ident(i);
        } else {
            return Err(content.error("Expected literal, identifier, block, rgb(...), rgba(...), or #RRGGBB"));
        }
    }
    Ok(value)
}

impl RmlParser {
    pub fn empty() -> RmlParser {
        RmlParser { components: HashMap::new(), root_node: RmlNode { _ident: "".to_string(), _span: Span::call_site(), properties: Vec::new(), children: Vec::new(), functions: Vec::new() } }
    }

    pub fn parse_with_path(input: ParseStream, parent_path: String, pre_parse: bool) -> syn::Result<Self> {
        let mut components = HashMap::new();
        // Parse imports first
        while input.peek(Ident) && input.peek2(LitStr) {
            // Check if this is an import statement by looking ahead
            let fork = input.fork();
            if let Ok(ident) = fork.parse::<Ident>() {
                if ident == "import" {
                    let import: ImportStatement = input.parse()?;
                    
                    // Load components from the import path
                    let resolved_path = resolve_import_path(&import.path, &parent_path);
                    let loaded_components = load_components_from_path(&resolved_path.to_string_lossy())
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
        let root_node = RmlNode::parse_with_flag(input, pre_parse)?;

        Ok(RmlParser {
            components,
            root_node
        })
    }
}


impl Parse for RmlParser {
    fn parse(input: ParseStream) -> syn::Result<Self> {
        Self::parse_with_path(input, "".to_string(), false)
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
        let path = path_str.value(); //"components".to_string(); 
        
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
        // Parse par défaut sans pre_parse
        Self::parse_with_flag(input, false)
    }
}

// fn consume_function(tokens: &proc_macro::TokenStream) -> syn::Result<syn::Item> {
//     // Buffer permet de parcourir les tokens sans parsing strict
//     let buffer = Buffer::new(tokens.clone());
//     let mut cursor = buffer.begin();

//     // On consomme le mot-clé `fn`
//     cursor = cursor.skip(); // fn
//     cursor = cursor.skip(); // ident
//     cursor = cursor.skip(); // parenthèses (...), syn gère ça automatiquement

//     // Maintenant on cherche le bloc `{ ... }`
//     let mut depth = 0;

//     loop {
//         if cursor.eof() {
//             break; // sécurité
//         }

//         if let Some((tt, next)) = cursor.token_tree() {
//             match tt {
//                 proc_macro2::TokenTree::Group(g) if g.delimiter() == proc_macro2::Delimiter::Brace => {
//                     // Si c’est un bloc, on le consomme d’un coup
//                     depth += 1;
//                     cursor = next;

//                     // Avancer jusqu’à la fin du bloc — syn::Group contient déjà tous les tokens !
//                     // On saute l’intégralité du group
//                     cursor = cursor.skip(); 
//                     depth -= 1;

//                     if depth == 0 {
//                         break; // On a fini de consommer `{ ... }`
//                     }
//                 }
//                 _ => cursor = next,
//             }
//         } else {
//             break;
//         }
//     }

//     // Retourner un dummy propre
//     Ok(syn::parse_quote! {
//         fn dummy_function() {}
//     })
// }

impl RmlNode {
    pub fn parse_with_flag(input: ParseStream, pre_parse: bool) -> syn::Result<Self> {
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
            //println!("content : {:?}", content);

            if content.peek(Token![fn]) {
                //let item: syn::Item = content.parse()?;
                let item: syn::Item = match content.parse::<syn::Item>() {
                    Ok(block) => block,
                    Err(_) => {
                        if !pre_parse { warn!("Failed to parse Fn block directly, creating dummy block"); }

                        syn::Item::Fn(syn::ItemFn {
                            attrs: Vec::new(),
                            vis: syn::Visibility::Inherited,
                            sig: syn::Signature {
                                constness: None,
                                asyncness: None,
                                unsafety: None,
                                abi: None,
                                ident: Ident::new("dummy_function", Span::call_site()),
                                generics: Default::default(),
                                inputs: Default::default(),
                                output: syn::ReturnType::Default,
                                variadic: None,
                                fn_token: syn::token::Fn { span: Span::call_site() },
                                paren_token: syn::token::Paren::default(),
                            },
                            block: Box::new(syn::Block {
                                brace_token: syn::token::Brace::default(),
                                stmts: Vec::new(),
                            }),
                        })
                    }
                };

                if let syn::Item::Fn(func) = item {
                    functions.push(func);
                } else {
                    return Err(content.error("Expected function"));
                }
            }
            else {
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
                                    let value = property_parse(&content, pre_parse)?;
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
                        let value = property_parse(&content, pre_parse)?;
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
                    let mut child: RmlNode = RmlNode::parse_with_flag(&content, pre_parse)?;
                    functions.extend(child.functions.clone());
                    child.functions.clear();
                    children.push(child);
                } else {
                    return Err(content.error("Unexpected token"));
                }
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


/// Returns true if `ts` still contains unresolved `$` Punct tokens at any depth.
/// An unresolved `$` means a `$.node.prop` expression that couldn't be expanded
/// (e.g. inside a Repeater whose item ids are only known at runtime). We skip
/// syntax validation in that case to avoid false-positive "expected an expression"
/// errors — rustc will catch the real issue with its own message.
fn contains_dollar(ts: &proc_macro2::TokenStream) -> bool {
    for tt in ts.clone().into_iter() {
        match tt {
            proc_macro2::TokenTree::Punct(ref p) if p.as_char() == '$' => return true,
            proc_macro2::TokenTree::Group(ref g) if contains_dollar(&g.stream()) => return true,
            _ => {}
        }
    }
    false
}

/// Syntax-check a resolved block by parsing it with syn.
/// Returns `Some(compile_error! ts)` if the block has a syntax error.
/// `context` is used to annotate the error with the node/property name so the
/// user can find the block even when the span still shows the macro invocation.
/// Skips validation when unresolved `$` tokens remain (Repeater context or
/// unknown property — rustc will report those itself).
fn check_block_syntax(block_ts: &proc_macro2::TokenStream, context: &str) -> Option<proc_macro2::TokenStream> {
    if contains_dollar(block_ts) {
        return None;
    }
    let wrapped = quote! { { #block_ts } };
    if let Err(e) = syn::parse2::<syn::Block>(wrapped) {
        let msg = format!("{} — in rml block: {}", e, context);
        Some(syn::Error::new(e.span(), msg).to_compile_error())
    } else {
        None
    }
}

/// Applies `transform_dollar_tokens` to a block unless we are inside a Repeater
/// (where ids are only known at runtime and transformation is deferred).
fn resolve_block(
    oblock: proc_macro2::TokenStream,
    parent_is_repeater: bool,
    id: &str,
    parent_id: &str,
    pm: &HashMap<String, AbstractValue>,
    nh: &[(String, Vec<String>)],
) -> proc_macro2::TokenStream {
    if !parent_is_repeater {
        transform_dollar_tokens(oblock, id, parent_id, pm, nh)
    } else {
        oblock
    }
}

/// Wraps a callback body + binding call.
/// Inside a Repeater (`ancestor_is_repeater`) the Arc<str> `new_id` must be
/// re-cloned around any `move` closure so it doesn't get consumed early.
fn gen_callback_binding(
    block_ts: proc_macro2::TokenStream,
    binding: proc_macro2::TokenStream,
    ancestor_is_repeater: bool,
    context: &str,
) -> proc_macro2::TokenStream {
    if let Some(err) = check_block_syntax(&block_ts, context) {
        return err;
    }
    if ancestor_is_repeater {
        quote! {
            {
                let new_id_b = new_id.clone();
                let new_id = new_id.clone();
                let cb_id = engine.add_callback(move |engine| { #block_ts });
                let new_id = new_id_b.clone();
                #binding
            }
        }
    } else {
        quote! {
            let cb_id = engine.add_callback(move |engine| { #block_ts });
            #binding
        }
    }
}

/// Single source of truth for common default properties shared by all nodes.
/// `node_name` is intentionally absent — it uses the runtime node type string
/// and is emitted separately in the code-gen.
fn node_common_props() -> Vec<(&'static str, AbstractValue)> {
    vec![
        ("x",               AbstractValue::Number(0.0)),
        ("y",               AbstractValue::Number(0.0)),
        ("width",           AbstractValue::Number(0.0)),
        ("height",          AbstractValue::Number(0.0)),
        ("computed_x",      AbstractValue::Number(0.0)),
        ("computed_y",      AbstractValue::Number(0.0)),
        ("computed_width",  AbstractValue::Number(0.0)),
        ("computed_height", AbstractValue::Number(0.0)),
        ("color",           AbstractValue::Color(WHITE)),
        ("anchors",         AbstractValue::String(String::new())),
        ("margins",         AbstractValue::Number(0.0)),
        ("top_margin",      AbstractValue::Number(0.0)),
        ("bottom_margin",   AbstractValue::Number(0.0)),
        ("left_margin",     AbstractValue::Number(0.0)),
        ("right_margin",    AbstractValue::Number(0.0)),
        ("visible",         AbstractValue::Bool(true)),
        ("enabled",         AbstractValue::Bool(true)),
    ]
}

/// Single source of truth for type-specific default properties.
/// Used by both compile-time type inference (insert_default_props) and
/// runtime property creation in the generated code.
fn node_type_specific_props(node_type_str: &str) -> Vec<(&'static str, AbstractValue)> {
    match node_type_str {
        "Text" => vec![
            ("text",             AbstractValue::String(String::new())),
            ("font_size",        AbstractValue::Number(16.0)),
            ("implicit_width",   AbstractValue::Number(0.0)),
            ("implicit_height",  AbstractValue::Number(0.0)),
            ("rendering",        AbstractValue::String("super".to_string())),
        ],
        "TextInput" => vec![
            ("text",             AbstractValue::String(String::new())),
            ("placeholder",      AbstractValue::String(String::new())),
            ("focused",          AbstractValue::Bool(false)),
            ("font_size",        AbstractValue::Number(16.0)),
            ("cursor_pos",       AbstractValue::Number(0.0)),
            ("selection_anchor", AbstractValue::Number(0.0)),
            ("has_selection",    AbstractValue::Bool(false)),
        ],
        "Rectangle" => vec![
            ("border_width", AbstractValue::Number(0.0)),
            ("border_color", AbstractValue::Color(WHITE)),
        ],
        "Row" | "Column" => vec![
            ("spacing", AbstractValue::Number(0.0)),
        ],
        "Repeater" => vec![
            ("item_count", AbstractValue::Number(0.0)),
        ],
        // Mouse buttons the MouseArea reacts to: `accepted_buttons: left | right` (or `all`).
        "MouseArea" => vec![
            ("accepted_buttons", AbstractValue::String("left".to_string())),
        ],
        "Timer" => vec![
            ("running",  AbstractValue::Bool(true)),
            ("interval", AbstractValue::Number(0.0)),
            ("frame_time", AbstractValue::Number(0.0)),
        ],
        _ => vec![],
    }
}

fn insert_default_props(properties: &mut HashMap<String, AbstractValue>, id: &str, node_type_str: &str) {
    let mut n = |prop: &str, v: AbstractValue| {
        properties.entry(format!("{}.{}", id, prop)).or_insert(v);
    };
    n("node_name", AbstractValue::String(String::new()));
    n("node_id",   AbstractValue::String(id.to_string()));
    for (prop, value) in node_common_props() {
        n(prop, value);
    }
    for (prop, value) in node_type_specific_props(node_type_str) {
        n(prop, value);
    }
}

fn gen_repeater_functions(
    id: &str,
    child: &NodeCode,
    properties: &[(PropertyType, PropertyKey, Value)],
    properties_mapping: &HashMap<String, AbstractValue>,
    node_hierarchy: &[(String, Vec<String>)],
) -> (String, Vec<proc_macro2::TokenStream>) {
    let r_child_node_id = child.id.clone();
    let child_temp_var = format_ident!("temp_node_{}", r_child_node_id);
    let r_child_node = quote! { #child_temp_var };
    let r_child_functions = child.fns.clone();

    let mut pm = properties_mapping.clone();
    pm.insert(format!("{}.index", r_child_node_id), AbstractValue::Number(0.0));

    let r_child_initializer = transform_dollar_tokens(child.init.clone(), &r_child_node_id, id, &pm, node_hierarchy);
    let r_child_code     = transform_dollar_tokens(child.node.clone(), &r_child_node_id, id, &pm, node_hierarchy);

    // Diversify all ids in the child code so each repeater instance gets unique node ids.
    let mut replacement_map = Vec::new();
    collect_children(node_hierarchy, id, &mut replacement_map);

    let mut r_child_code_string = r_child_code.to_string();
    let mut r_child_initializer_string = r_child_initializer.to_string();
    for child_id in &replacement_map {
        let fmt_expr = format!("format!(\"{child_id}_{{}}\", &*new_id)");
        let pat_sp   = format!("\"{}\" . to_string ()", child_id);
        let pat_ns   = format!("\"{}\".to_string()", child_id);
        let ref_pat  = format!("\"{}\"", child_id);
        let ref_rep  = format!("(&{})", fmt_expr);
        for s in [&mut r_child_code_string, &mut r_child_initializer_string] {
            *s = s.replace(&pat_sp,  &fmt_expr);
            *s = s.replace(&pat_ns,  &fmt_expr);
            *s = s.replace(&ref_pat, &ref_rep);
        }
    }
    let r_child_code: proc_macro2::TokenStream = r_child_code_string.parse().unwrap();
    let r_child_initializer: proc_macro2::TokenStream = r_child_initializer_string.parse().unwrap();

    let create_fn_name     = format_ident!("{}_create_item", id);
    let delete_fn_name     = format_ident!("{}_delete_item", id);
    let delete_all_fn_name = format_ident!("{}_delete_all",  id);

    let model_field_props_code: proc_macro2::TokenStream = {
        let r_child_node_var = format_ident!("temp_node_{}", r_child_node_id);
        let creators: Vec<proc_macro2::TokenStream> = properties.iter().filter_map(|(_, k, v)| {
            if let PropertyKey::Composed { base, field } = k {
                if base == "model" {
                    let field_str = field.to_string();
                    let default_av = match v.to_string().as_str() {
                        "string" => quote! { AbstractValue::String(String::new()) },
                        "bool"   => quote! { AbstractValue::Bool(false) },
                        "number" => quote! { AbstractValue::Number(0.0) },
                        "color"  => quote! { AbstractValue::Color(::macroquad::color::WHITE) },
                        _ => return None,
                    };
                    return Some(quote! {
                        engine.create_property(#r_child_node_var, #field_str, #default_av);
                    });
                }
            }
            None
        }).collect();
        quote! { #(#creators)* }
    };

    let create_fn = quote! {
        fn #create_fn_name(engine: &mut RmlEngine, index: u32) -> u32 {
            let s = format!("{}", index);
            let new_id: ::std::sync::Arc<str> = ::std::sync::Arc::from(s);

            let repeater_node = engine.get_node_id(#id).unwrap();

            #r_child_functions
            #r_child_code;
            engine.add_child(repeater_node, #r_child_node);
            let prop = engine.add_property(Property::new(AbstractValue::Number(index as f32)));
            engine.add_property_to_node(#r_child_node, "index", prop);
            // `row` holds the actual data-model row currently displayed in this slot.
            // virtual_list_scroll updates it via set_property_of_node, which requires the
            // property to already exist on the node.
            let prop_row = engine.add_property(Property::new(AbstractValue::Number(index as f32)));
            engine.add_property_to_node(#r_child_node, "row", prop_row);
            #model_field_props_code

            #r_child_initializer

            0
        }
    };

    let delete_fn = quote! {
        fn #delete_fn_name(engine: &mut RmlEngine, index: u32) {
            let item_id = format!("{}_{}", #r_child_node_id, index);
            if let Some(node_id) = engine.get_node_id(&item_id) {
                engine.remove_node(node_id);
            }
        }
    };

    let delete_all_fn = quote! {
        fn #delete_all_fn_name(engine: &mut RmlEngine) {
            // The actual children: item keys are not `0..count` once items were removed.
            let items = engine.get_children_str_ids_by_id(#id).unwrap_or_default();
            for item_id in items.iter().rev() {
                if let Some(node_id) = engine.get_node_id(item_id) {
                    engine.remove_node(node_id);
                }
            }
        }
    };

    (r_child_node_id, vec![create_fn, delete_fn, delete_all_fn])
}

impl RmlNode {

    pub fn generate_with_components_and_counter(
        &mut self,
        components: &HashMap<String, ComponentDefinition>,
        id_counter: &mut u32,
        properties_mapping: &HashMap<String, AbstractValue>,
        node_hierarchy: &Vec<(String, Vec<String>)>,
        parent_id: &str,
        parent_is_repeater: bool,
        ancestor_is_repeater: bool,
    ) -> NodeCode {
        let node_type_str = self._ident.to_string();

        // Check if this is a custom component
        if let Some(component_def) = components.get(&node_type_str) {
            return self.generate_custom_component_with_counter(
                components,
                component_def,
                id_counter,
                properties_mapping,
                node_hierarchy,
                parent_id,
                parent_is_repeater,
                ancestor_is_repeater,
            );
        }

        let node_type = match node_type_str.as_str() {
            "Node" => ItemTypeEnum::Node,
            "Rectangle" => ItemTypeEnum::Rectangle,
            "Text" => ItemTypeEnum::Text,
            "MouseArea" => ItemTypeEnum::MouseArea,
            "Texture" => ItemTypeEnum::Texture,
            "Repeater" => ItemTypeEnum::Repeater,
            "Column" => ItemTypeEnum::Column,
            "Row" => ItemTypeEnum::Row,
            "TextInput" => ItemTypeEnum::TextInput,
            "Timer" => ItemTypeEnum::Timer,
            _ => {
                let span = self._span;
                let msg = format!(
                    "Unknown RML node type '{}'. Valid built-in types: Node, Rectangle, Text, MouseArea, Texture, Repeater, Column, Row, TextInput, Timer",
                    node_type_str
                );
                return NodeCode {
                    id: "error".to_string(),
                    node: quote_spanned! { span => compile_error!(#msg); },
                    fns: quote! {},
                    init: quote! {},
                };
            }
        };
        
        // search for the id property and generate a uuid if not found
        let id = self
            .properties
            .iter()
            .find_map(|(_t, k, v)| {
                if k.to_string() == "id" { 
                    Some(v.to_string()) 
                } else { 
                    None 
                }
            })
            .unwrap_or_else(|| {
                let n_id = format!("generated_id_{}", id_counter);
                *id_counter += 1;
                n_id
            });

        //println!("Generating node of type '{}' with id '{}'", node_type_str, id);

        let temp_node = format_ident!("temp_node_{}", id);

        let child_results: Vec<NodeCode> = self
                .children
                //.iter()
                .iter_mut()
                .map(|child| child.generate_with_components_and_counter(
                    components,
                    id_counter,
                    properties_mapping,
                    node_hierarchy,
                    &id,
                    node_type == ItemTypeEnum::Repeater,
                    ancestor_is_repeater || parent_is_repeater || node_type == ItemTypeEnum::Repeater,
                ))
                .collect();

        let initializer_of_childs: Vec<proc_macro2::TokenStream>;
        let child_code: Vec<proc_macro2::TokenStream>;
        let child_temp_nodes: Vec<proc_macro2::TokenStream>;
        let child_functions: Vec<proc_macro2::TokenStream>;
        let repeater_child_functions: Vec<proc_macro2::TokenStream>;
        // Template root id for the Repeater (first child id), used in model_attach.
        let mut repeater_template_root_id: String = String::new();

        if node_type != ItemTypeEnum::Repeater {
            repeater_child_functions = Vec::new();

            child_temp_nodes = child_results
                .iter()
                .map(|nc| {
                    let child_temp_var = format_ident!("temp_node_{}", nc.id);
                    quote! { #child_temp_var }
                })
                .collect();

            child_code = child_results.iter().map(|nc| nc.node.clone()).collect();
            child_functions = child_results.iter().map(|nc| nc.fns.clone()).collect();
            initializer_of_childs = child_results.iter().map(|nc| nc.init.clone()).collect();
        }
        else {
            initializer_of_childs = Vec::new();
            child_code = Vec::new();
            child_temp_nodes = Vec::new();
            child_functions = Vec::new();

            if child_results.len() != 1 {
                panic!("Repeater node '{}' must have exactly one child (found {})", id, child_results.len());
            }
            let (template_root_id, fns) = gen_repeater_functions(
                &id,
                &child_results[0],
                &self.properties,
                properties_mapping,
                node_hierarchy,
            );
            repeater_template_root_id = template_root_id;
            repeater_child_functions = fns;
        }

        // Property bindings (reactive expressions): run before children so children
        // can reference parent properties.
        let initializer_props: Vec<proc_macro2::TokenStream> = self
            .properties
            .iter()
            .map(|(_t, k, v)| {
                let k_string = k.to_string();
                let k_ident = k.to_ident();

                if !k_string.starts_with("on_") && !k_string.ends_with("_changed") {
                    let value = match v {
                        Value::Block(oblock) => {
                            let block_ts = resolve_block(oblock.clone(), parent_is_repeater, &id, parent_id, properties_mapping, node_hierarchy);

                            let ctx = format!("property '{}' in node '{}'", k_string, id);
                            if let Some(err) = check_block_syntax(&block_ts, &ctx) {
                                return err;
                            }

                            let block_string = block_ts.to_string();
                            let related_property = find_related_property_for_binding(id.clone(), k_string, block_string);
                            let binding_calls: Vec<proc_macro2::TokenStream> = related_property.iter().map(|(node, prop)| {
                                quote! {
                                    engine.bind_node_property_to_callback(#node, #prop, cb_id);
                                }
                            }).collect();

                            let temp_node_copy = temp_node.clone();

                            if ancestor_is_repeater {
                                quote! {
                                    {
                                        let new_id_b = new_id.clone();
                                        let new_id = new_id.clone();
                                        let value: AbstractValue = { #block_ts } .into();
                                        let node_name = engine.get_node(#temp_node_copy).map(|n| n.id.clone()).unwrap_or_default();
                                        engine.set_property_of_node(&node_name, stringify!(#k_ident), value);

                                        let captured_node_str: String = node_name.clone();
                                        let cb_id = engine.add_callback( move |engine| {
                                            let value: AbstractValue = { #block_ts } .into();
                                            engine.set_property_of_node(&captured_node_str, stringify!(#k_ident), value);
                                        });
                                        let new_id = new_id_b.clone();
                                        #(#binding_calls)*
                                    }
                                }
                            } else {
                                quote! {
                                    let value: AbstractValue = { #block_ts } .into();
                                    let node_name = engine.get_node(#temp_node_copy).map(|n| n.id.clone()).unwrap_or_default();
                                    engine.set_property_of_node(&node_name, stringify!(#k_ident), value);

                                    let captured_node_str: String = node_name.clone();
                                    let cb_id = engine.add_callback( move |engine| {
                                        let value: AbstractValue = { #block_ts } .into();
                                        engine.set_property_of_node(&captured_node_str, stringify!(#k_ident), value);
                                    });
                                    #(#binding_calls)*
                                }
                            }
                        }
                        _ => { quote! {} }
                    };
                    value
                }
                else {
                    quote! {}
                }
            }).collect();

        // on_ready blocks: run AFTER children and auto_repeater_init so children
        // (including Repeater instances) are fully created when on_ready executes.
        let initializer_ready: Vec<proc_macro2::TokenStream> = self
            .properties
            .iter()
            .filter_map(|(_t, k, v)| {
                let k_string = k.to_string();
                if !k_string.starts_with("on_ready") {
                    return None;
                }
                match v {
                    Value::Block(oblock) => {
                        let block_ts = resolve_block(oblock.clone(), parent_is_repeater, &id, parent_id, properties_mapping, node_hierarchy);
                        let ctx = format!("on_ready in node '{}'", id);
                        if let Some(err) = check_block_syntax(&block_ts, &ctx) {
                            return Some(err);
                        }
                        // `engine` is already a `&mut RmlEngine` in the generated code.
                        Some(quote! { { #block_ts } })
                    }
                    _ => None,
                }
            }).collect();

        // For Repeater nodes: auto-wire the model and optionally create items from item_count.
        //
        // The model name defaults to the Repeater's own id. Add `model: "other_name"` to
        // the Repeater properties to share a model across multiple Repeaters:
        //   Repeater { id: list_a  model: "shared"  Row { id: row_a … } }
        //   Repeater { id: list_b  model: "shared"  Row { id: row_b … } }
        // Then $.shared.append(item) updates both views.
        let auto_repeater_init = if node_type == ItemTypeEnum::Repeater
            && !self.properties.iter().any(|(_, k, _)| k.to_string().starts_with("on_ready"))
        {
            // Extract optional `model: "name"` or `model: name` property; default to repeater id.
            let model_name: String = self.properties.iter().find_map(|(_t, k, v)| {
                if k.to_string() == "model" {
                    match v {
                        Value::Lit(syn::Lit::Str(s)) => Some(s.value()),
                        Value::Ident(ident) => Some(ident.to_string()),
                        _ => None,
                    }
                } else { None }
            }).unwrap_or_else(|| id.clone());

            let repeater_create_fn = format_ident!("{}_create_item", id);
            let repeater_delete_fn = format_ident!("{}_delete_item", id);
            let tmpl_root = repeater_template_root_id.as_str();

            // Collect model.X role names declared in this Repeater.
            let role_names: Vec<proc_macro2::TokenStream> = self.properties.iter().filter_map(|(_, k, _)| {
                if let PropertyKey::Composed { base, field } = k {
                    if base == "model" {
                        let s = field.to_string();
                        return Some(quote! { #s });
                    }
                }
                None
            }).collect();

            quote! {
                // If the Repeater has an explicit `model_name` prop set at init time, use it.
                // This lets a component forward a caller-supplied model name via a reactive binding.
                {
                    let _mn = engine.get_string_property_of_node(#id, "model_name", #model_name.to_string());
                    let _mn = if _mn.is_empty() { #model_name.to_string() } else { _mn };
                    // Collect declared model.X role names for notify support.
                    let _roles: &[&str] = &[ #(#role_names),* ];
                    engine.model_attach(&_mn, #tmpl_root, #repeater_create_fn, #repeater_delete_fn, _roles);
                }
                {
                    let _r_count = engine.get_number_property_of_node(#id, "item_count", 0.0) as u32;
                    for _r_i in 0 .. _r_count {
                        #repeater_create_fn(engine, _r_i);
                    }
                }
            }
        } else {
            quote! {}
        };

        // Order: property bindings → children → Repeater item creation → on_ready.
        // on_ready runs last so all children (including Repeater instances) exist.
        let initializer_code = quote! {
            #(#initializer_props)*
            #(#initializer_of_childs)*
            #auto_repeater_init
            #(#initializer_ready)*
        };

        let functions: Vec<proc_macro2::TokenStream> = self
            .functions
            .iter()
            .map(|f| {

                let f_name = f.sig.ident.clone();
                let f_inputs = f.sig.inputs.clone();
                let f_output = f.sig.output.clone();
                let f_body = (*f.block).clone();

                
                if fn_needs_engine(f) {
                    match f_output {
                        syn::ReturnType::Default => {
                            quote! { fn #f_name(engine: &mut RmlEngine, #f_inputs) #f_body }
                        }
                        _ => {
                            quote! {
                                fn #f_name(engine: &mut RmlEngine, #f_inputs) #f_output
                                #f_body
                            }
                        }
                    }
                } else {
                    match f_output {
                        syn::ReturnType::Default => quote! { fn #f_name(#f_inputs) #f_body },
                        _ => quote! { fn #f_name(#f_inputs) #f_output #f_body },
                    }
                }
            })
            .collect();

        let functions_code = quote! {
            #(#functions)*
            #(#child_functions)*
            #(#repeater_child_functions)*
        };

        // Generate the properties code
        // We need to check if the property is a block with initializer, a callback or a value
        let properties: Vec<proc_macro2::TokenStream> = self
            .properties
            .iter()
            .map(|(_t, k, v)| {
                let k_string = k.to_string();
                let k_ident = k.to_ident();

                // Skip meta model declarations (model: name, model.field: type) for
                // Repeater-style annotations (PropertyType::Unknown). Do NOT skip typed
                // property declarations like `string model: ""` on a component root.
                // Match the key's structure, not its flattened name: `model.name` flattens
                // to `model_name`, the property that selects the Repeater's model.
                let is_model_decl = match k {
                    PropertyKey::Simple(ident) => ident == "model",
                    PropertyKey::Composed { base, .. } => base == "model",
                    PropertyKey::Signal(_) => false,
                };
                if is_model_decl && matches!(_t, PropertyType::Unknown) {
                    return quote! {};
                }

                // Handle signal declarations
                if k.is_signal() {
                    // Signal declaration - create a signal property
                    quote! {
                        let prop_id = engine.add_property(Property::new(AbstractValue::Null));
                        engine.add_property_to_node(#temp_node, stringify!(#k_ident), prop_id);
                    }
                } else if k_string.starts_with("on_") && k_string.ends_with("_changed") {
                    let observed = k_string.trim_start_matches("on_").trim_end_matches("_changed");
                    if let Value::Block(oblock) = v {
                        let block_ts = resolve_block(oblock.clone(), parent_is_repeater, &id, parent_id, properties_mapping, node_hierarchy);
                        let binding = quote! { engine.bind_node_property_to_callback(#id, #observed, cb_id); };
                        let ctx = format!("on_{}_changed in node '{}'", observed, id);
                        gen_callback_binding(block_ts, binding, ancestor_is_repeater, &ctx)
                    } else {
                        quote! {}
                    }
                } else if k_string.starts_with("on_") {
                    let event_name = k_string.trim_start_matches("on_");
                    
                    // Check if this is a custom signal handler
                    let is_custom_signal = self.properties.iter().any(|(_, prop_key, _)| {
                        prop_key.is_signal() && prop_key.to_string() == event_name
                    });
                    
                    if is_custom_signal {
                        if let Value::Block(oblock) = v {
                            let block_ts = resolve_block(oblock.clone(), parent_is_repeater, &id, parent_id, properties_mapping, node_hierarchy);
                            let binding = quote! { engine.bind_node_property_to_callback(#id, #event_name, cb_id); };
                            let ctx = format!("on_{} in node '{}'", event_name, id);
                            gen_callback_binding(block_ts, binding, ancestor_is_repeater, &ctx)
                        } else {
                            quote! {}
                        }
                    } else {
                        // System event handlers
                        
                        // Check if this is a mouse event and if we're in a MouseArea
                        let is_mouse_event = matches!(event_name, 
                            "mouse_down" | "mouse_up" | "mouse_move" | "mouse_wheel" | 
                            "mouse_enter" | "mouse_leave" | "click"
                        );
                        
                        if event_name == "tick" {
                            if node_type != ItemTypeEnum::Timer {
                                panic!("on_tick can only be used in Timer nodes (node '{}' is a {})", id, node_type_str);
                            }
                            if let Value::Block(oblock) = v {
                                let block_ts = resolve_block(oblock.clone(), parent_is_repeater, &id, parent_id, properties_mapping, node_hierarchy);
                                let temp_node_copy = temp_node.clone();
                                let binding = quote! { engine.register_tick_callback(#temp_node_copy, cb_id); };
                                let ctx = format!("on_tick in node '{}'", id);
                                return gen_callback_binding(block_ts, binding, ancestor_is_repeater, &ctx);
                            } else {
                                return quote! {};
                            }
                        }

                        if is_mouse_event && node_type != ItemTypeEnum::MouseArea {
                            panic!("on_{} can only be used in MouseArea nodes (node '{}' is a {})", event_name, id, node_type_str);
                        }
                        let is_submit_event = event_name == "submit";
                        if is_submit_event && node_type != ItemTypeEnum::TextInput {
                            panic!("on_submit can only be used in TextInput nodes (node '{}' is a {})", id, node_type_str);
                        }

                        let event_type = match event_name {
                            "key_down" => quote! { EventType::KeyDown },
                            "key_up" => quote! { EventType::KeyUp },
                            "key_pressed" => quote! { EventType::KeyPressed },
                            "mouse_down" => quote! { EventType::MouseDown },
                            "mouse_up" => quote! { EventType::MouseUp },
                            "mouse_move" => quote! { EventType::MouseMove },
                            "mouse_wheel" => quote! { EventType::MouseWheel },
                            "mouse_enter" => quote! { EventType::MouseEnter },
                            "mouse_leave" => quote! { EventType::MouseLeave },
                            "click" => quote! { EventType::Click },
                            "window_resize" => quote! { EventType::WindowResize },
                            "window_focus" => quote! { EventType::WindowFocus },
                            "window_lost_focus" => quote! { EventType::WindowLostFocus },
                            "submit" => quote! { EventType::Submit },
                            "char_input" => quote! { EventType::CharInput },
                            // Generated by initializer_ready.
                            "ready" => return quote! {},
                            _ => {
                                // Unknown handler: a typo (`on_clik`) used to be silently ignored.
                                const KNOWN_EVENTS: &[&str] = &[
                                    "ready", "tick", "click", "mouse_down", "mouse_up", "mouse_move",
                                    "mouse_wheel", "mouse_enter", "mouse_leave", "key_down", "key_up",
                                    "key_pressed", "char_input", "submit", "window_resize",
                                    "window_focus", "window_lost_focus",
                                ];
                                let signals: Vec<String> = self.properties.iter()
                                    .filter(|(_, pk, _)| pk.is_signal())
                                    .map(|(_, pk, _)| pk.to_string())
                                    .collect();
                                let candidates = KNOWN_EVENTS.iter().copied().chain(signals.iter().map(String::as_str));
                                let hint = match closest_match(event_name, candidates) {
                                    Some(c) => format!(" — did you mean `on_{}`?", c),
                                    None => String::new(),
                                };
                                let msg = format!(
                                    "unknown handler `on_{}` on node '{}'{}\n\
                                     expected `on_<event>` ({}), `on_<signal>` for a `signal` declared on the node, \
                                     or `on_<property>_changed`",
                                    event_name, id, hint, KNOWN_EVENTS.join(", ")
                                );
                                return syn::Error::new(k.span(), msg).to_compile_error();
                            }
                        };
                        
                        if let Value::Block(oblock) = v {
                            let block_ts = resolve_block(oblock.clone(), parent_is_repeater, &id, parent_id, properties_mapping, node_hierarchy);
                            let binding = quote! { engine.add_event_handler(#event_type, #id, cb_id); };
                            let ctx = format!("on_{} in node '{}'", event_name, id);
                            gen_callback_binding(block_ts, binding, ancestor_is_repeater, &ctx)
                        } else {
                            quote! {}
                        }
                    }
                } else {
                    
                    match v {
                        Value::Block(_block) => {
                            quote! {
                                let prop_id = engine.add_property(Property::new( AbstractValue::Null ));
                                engine.add_property_to_node(#temp_node, stringify!(#k_ident), prop_id);
                                // we set the property to null for now, we will set it later in the initializer
                            }
                        }
                        _ => {
                            let value = value_to_abstract_value(v);
                            quote! {
                                let prop_id = engine.add_property(Property::new( #value ));
                                engine.add_property_to_node(#temp_node, stringify!(#k_ident), prop_id);
                            }   
                        }
                    }
                }
            }).collect();

        let common_props_code: Vec<proc_macro2::TokenStream> = node_common_props()
            .into_iter()
            .map(|(name, value)| {
                let value_tokens = match &value {
                    AbstractValue::Bool(b)   => quote! { AbstractValue::Bool(#b) },
                    AbstractValue::String(s) => quote! { AbstractValue::String(#s.to_string()) },
                    AbstractValue::Number(n) => quote! { AbstractValue::Number(#n) },
                    AbstractValue::Color(c)  => {
                        let (r, g, b, a) = (c.r, c.g, c.b, c.a);
                        quote! { AbstractValue::Color(Color::new(#r, #g, #b, #a)) }
                    },
                    _ => quote! { AbstractValue::Null },
                };
                quote! { engine.create_property(#temp_node, #name, #value_tokens); }
            })
            .collect();

        let type_specific_props_code: Vec<proc_macro2::TokenStream> = node_type_specific_props(&node_type_str)
            .into_iter()
            .map(|(name, value)| {
                // ToTokens for AbstractValue::Color emits Color::new(...) without the
                // AbstractValue wrapper, which doesn't match create_property's signature.
                // Build the full AbstractValue::Xxx(...) expression explicitly.
                let value_tokens = match &value {
                    AbstractValue::Bool(b)   => quote! { AbstractValue::Bool(#b) },
                    AbstractValue::String(s) => quote! { AbstractValue::String(#s.to_string()) },
                    AbstractValue::Number(n) => quote! { AbstractValue::Number(#n) },
                    AbstractValue::Color(c)  => {
                        let (r, g, b, a) = (c.r, c.g, c.b, c.a);
                        quote! { AbstractValue::Color(Color::new(#r, #g, #b, #a)) }
                    },
                    _ => quote! { AbstractValue::Null },
                };
                quote! { engine.create_property(#temp_node, #name, #value_tokens); }
            })
            .collect();

        let node_code = quote! {
            let #temp_node = engine.add_node(
                #id.to_string(),
                #node_type,
                Default::default(),
            ).unwrap();

            engine.create_property(#temp_node, "node_name", AbstractValue::String(#node_type_str.to_string()));
            engine.create_property(#temp_node, "node_id",   AbstractValue::String(#id.to_string()));
            // common default properties (from node_common_props)
            #(#common_props_code)*
            // type-specific default properties (from node_type_specific_props)
            #(#type_specific_props_code)*

            #(#properties)*

            #(
                #child_code;
                engine.add_child(#temp_node, #child_temp_nodes);
            )*
        };

        NodeCode { id, node: node_code, fns: functions_code, init: initializer_code }
    }

    fn generate_custom_component_with_counter(
        &mut self,
        parent_components: &HashMap<String, ComponentDefinition>,
        component_def: &ComponentDefinition,
        id_counter: &mut u32,
        properties_mapping: &HashMap<String, AbstractValue>,
        node_hierarchy: &Vec<(String, Vec<String>)>,
        parent_id: &str,
        parent_is_repeater: bool,
        ancestor_is_repeater: bool
    ) -> NodeCode {
        // Read and parse the component file
        let raw_file_content = fs::read_to_string(&component_def.path).unwrap();
        let (children_slot_id_raw, file_content, children_slot_replace) = extract_children_slot(&raw_file_content);

        // we need to perform the id diversification in advance
        // to be able to find it in the properties_mapping

        // find id: value in file_content with a regex (without quotes)
        let re = Regex::new(r#"id:\s*(\w+)"#).unwrap();
        let file = file_content.clone();
        let original_id = re.captures(&file)
            .and_then(|caps| caps.get(1))
            .map(|m| m.as_str())
            .unwrap_or("");

        // maybe there is id property in self.properties, so we need to use that instead
        let n_id = self.properties.iter().find_map(|(_t, k, v)| {
            if k.to_string() == "id" { 
                Some(v.to_string()) 
            } else { 
                None 
            }
        }).unwrap_or_else(|| {
            let n_id = format!("generated_id_{}", id_counter);
            *id_counter += 1;
            n_id
        });
        // add it to self.properties if not present
        if !self.properties.iter().any(|(_t, k, _v)| k.to_string() == "id") {
            self.properties.push((PropertyType::String, PropertyKey::Simple(Ident::new("id", Span::call_site())), Value::Lit(Lit::Str(syn::LitStr::new(&n_id, Span::call_site())))));
        }

        let file_content = if !original_id.is_empty() {
            file_content.replace(original_id, &n_id)
        } else {
            file_content
        };

        // Compute slot id after the main id replacement (e.g. flickable_root_children → grid_flick_children)
        let children_slot_id = if !children_slot_id_raw.is_empty() && !original_id.is_empty() {
            children_slot_id_raw.replace(original_id, &n_id)
        } else {
            children_slot_id_raw
        };

        let raw_tokens: proc_macro::TokenStream = file_content.parse().unwrap();
        let raw_ts2: proc_macro2::TokenStream = raw_tokens.into();
        let transformed_ts = transform_dollar_tokens(raw_ts2, &n_id, parent_id, properties_mapping, node_hierarchy);
        let tokens: proc_macro::TokenStream = transformed_ts.into();

        let res= syn::parse::Parser::parse(|input: ParseStream| {
          RmlParser::parse_with_path(input, component_def.path.clone(), false)
        }, tokens.clone()).unwrap();

        let (mut component_node, mut components) = (res.root_node, res.components);

        // Prefix component function names with the instance id so that multiple
        // instances of the same component don't collide.
        // e.g. `fn focus()` in `TextField { id: todo_input }` → `fn todo_input_focus()`
        for func in &mut component_node.functions {
            let name = func.sig.ident.to_string();
            if !name.starts_with(&n_id) {
                let new_name = format!("{}_{}", n_id, name);
                func.sig.ident = syn::Ident::new(&new_name, func.sig.ident.span());
            }
        }

        // Override the component's properties with the ones passed to this instance
        for (prop_type, prop_key, prop_value) in &self.properties {
            // Find if this property already exists in the component
            if let Some(existing_prop) = component_node.properties.iter_mut().find(|(_, k, _)| k.to_string() == prop_key.to_string()) {
                existing_prop.2 = prop_value.clone();
            } else {
                // Add new property
                component_node.properties.push((prop_type.clone(), prop_key.clone(), prop_value.clone()));
            }
        }

        // Add children from this instance to the component (into the Children slot if present).
        // With replace mode, the slot placeholder node is removed and user children take its place directly.
        if !children_slot_id.is_empty() && !self.children.is_empty() {
            let inserted = if children_slot_replace {
                replace_slot_node_with_children(&mut component_node, &children_slot_id, self.children.clone())
            } else {
                find_and_insert_into_slot(&mut component_node, &children_slot_id, self.children.clone())
            };
            if !inserted {
                component_node.children.extend(self.children.clone());
            }
        } else {
            component_node.children.extend(self.children.clone());
        }

        // Forward model.* role declarations from the caller to the internal Repeater,
        // so that auto_repeater_init registers the right roles and $.id.model.role transforms work.
        forward_model_props_to_first_repeater(&mut component_node, &self.properties);

        components.extend(parent_components.clone());

        // Generate the component with the applied properties
        let component_gen_res = component_node.generate_with_components_and_counter(
            &components, 
            id_counter,
            properties_mapping,
            node_hierarchy,
            parent_id,
            parent_is_repeater,
            ancestor_is_repeater
        );
        let new_id = component_gen_res.id.clone();

        // The component file was already text-replaced (original_id → n_id) before parsing,
        // and transform_dollar_tokens was applied to the component tokens at that stage.
        // Post-generation string replacement is NOT done here: it would mangle outer-node
        // references in caller-supplied bindings (e.g. `height: { $.root.computed_height }`)
        // causing circular dependencies when the outer root id happens to match original_id.
        let component_code = component_gen_res.node;
        let functions_code = component_gen_res.fns;
        let initializer_code = component_gen_res.init;

        NodeCode { id: new_id, node: component_code, fns: functions_code, init: initializer_code }
    }

    pub fn pre_generate_with_components_and_counter(&mut self, components: &HashMap<String, ComponentDefinition>, id_counter: &mut u32) ->
        PreGenerated
    {
        
        let node_type_str = self._ident.to_string();

        // Check if this is a custom component
        if let Some(component_def) = components.get(&node_type_str) {
            let cmp = self.pre_generate_custom_component_with_counter(components, component_def, id_counter);
            return cmp;
        }

        // search for the id property and generate a uuid if not found
        let id: String = self
            .properties
            .iter()
            .find_map(|(_t, k, v)| {
                if k.to_string() == "id" { 
                    Some(v.to_string()) 
                } else { 
                    None 
                }
            })
            .unwrap_or_else(|| {
                let n_id = format!("generated_id_{}", id_counter);
                *id_counter += 1;
                n_id
            });
        // add it to self.properties if not present
        if !self.properties.iter().any(|(_t, k, _v)| k.to_string() == "id") {
            self.properties.push((PropertyType::String, PropertyKey::Simple(Ident::new("id", Span::call_site())), Value::Lit(Lit::Str(syn::LitStr::new(&id, Span::call_site())))));
        }

        //println!("Pre-generating node of type: {} with id: {}", self._ident, id);

        let mut node_hierachy: Vec<(String, Vec<String>)> = Vec::new();
        let mut childs_hierachy: Vec<String> = Vec::new();
        // for each child, we need to merge the hashmap into a single one
        let mut merged_child_results: HashMap<String, AbstractValue> = HashMap::new();
        for i in 0..self.children.len() {
            
            let child_id: String = self.children[i]
                .properties
                .iter()
                .find_map(|(_t, k, v)| {
                    if k.to_string() == "id" { 
                        Some(v.to_string()) 
                    } else { 
                        None 
                    }
                })
                .unwrap_or_else(|| {
                    let n_id = format!("generated_id_{}", id_counter);
                    *id_counter += 1;
                    n_id
                });
                // add it to self.properties if not present
            if !self.children[i].properties.iter().any(|(_t, k, _v)| k.to_string() == "id") {
                self.children[i].properties.push((PropertyType::String, PropertyKey::Simple(Ident::new("id", Span::call_site())), Value::Lit(Lit::Str(syn::LitStr::new(&child_id.clone(), Span::call_site())))));
            }
            childs_hierachy.push(child_id.clone());

            let res = self.children[i].pre_generate_with_components_and_counter(components, id_counter);
            merged_child_results.extend(res.0);
            node_hierachy.extend(res.1);
        }

        let first_child_id = childs_hierachy.first().cloned().unwrap_or_default();
        node_hierachy.push((id.clone(), childs_hierachy));

        let mut properties: HashMap<String, AbstractValue> = self
            .properties
            .iter()
            .map(|(t, k, _v)| {
                let k_string = k.to_string();
                
                // Handle signal declarations
                // Signals, `on_<prop>_changed` watchers and `on_<event>` handlers.
                if k.is_signal() || k_string.starts_with("on_") {
                    (format!("{}.{}", id, k_string), AbstractValue::Null)
                } else {
                    let value_type= match t {
                        PropertyType::Number => AbstractValue::Number(0.0),
                        PropertyType::Bool => AbstractValue::Bool(false),
                        PropertyType::String => AbstractValue::String("".to_string()),
                        PropertyType::Color => AbstractValue::Color(RED),
                        _ => AbstractValue::Null,
                    };

                    (format!("{}.{}", id, k), value_type)
                }
            })
            // Don't insert Null entries for Unknown-typed (block) properties —
            // let the node-type defaults below fill in the correct type via or_insert.
            .filter(|(_, v)| !matches!(v, AbstractValue::Null))
            .collect();

        // Register this node's functions in the global fn registry so that
        // `$.any_node.fn_name()` can resolve the simple function name.
        // Because functions are hoisted to the root during parsing, only the
        // root node's functions list is non-empty; child entries remain empty.
        for func in &self.functions {
            let fn_name = func.sig.ident.to_string();
            // Bool(true) = impure (uses engine/$.), Bool(false) = pure utility
            properties.insert(
                format!("__fn.{}", fn_name),
                AbstractValue::Bool(fn_needs_engine(func)),
            );
        }

        properties.extend(merged_child_results);

        // For Repeater: inject model field types under the template root id so that
        // `$.todos.model.done` can resolve the type via pm["todo_row.done"].
        // Also inject `index` / `row` so that `$.todo_row.index` / `$.todo_row.row` can be resolved globally.
        if node_type_str == "Repeater" && !first_child_id.is_empty() {
            properties.entry(format!("{}.index", first_child_id)).or_insert(AbstractValue::Number(0.0));
            properties.entry(format!("{}.row", first_child_id)).or_insert(AbstractValue::Number(0.0));
            for (_, k, v) in &self.properties {
                if let PropertyKey::Composed { base, field } = k {
                    if base == "model" {
                        let type_av = match v.to_string().as_str() {
                            "string" => AbstractValue::String(String::new()),
                            "bool"   => AbstractValue::Bool(false),
                            "number" => AbstractValue::Number(0.0),
                            "color"  => AbstractValue::Color(RED),
                            _ => continue,
                        };
                        properties.insert(format!("{}.{}", first_child_id, field), type_av);
                    }
                }
            }
        }

        insert_default_props(&mut properties, &id, &node_type_str);

        (properties, node_hierachy)
    }
    
    fn pre_generate_custom_component_with_counter(&self, parent_components: &HashMap<String, ComponentDefinition>, component_def: &ComponentDefinition, id_counter: &mut u32) ->
        PreGenerated
    {
        // Read and parse the component file
        let raw_file_content = fs::read_to_string(&component_def.path).unwrap();
        let (children_slot_id_raw, file_content, children_slot_replace) = extract_children_slot(&raw_file_content);

        // Determine the new id for this component instance (same logic as generate)
        let re = Regex::new(r#"id:\s*(\w+)"#).unwrap();
        let original_id = re.captures(&file_content)
            .and_then(|caps| caps.get(1))
            .map(|m| m.as_str())
            .unwrap_or("")
            .to_string();
        let n_id = self.properties.iter().find_map(|(_t, k, v)| {
            if k.to_string() == "id" { Some(v.to_string()) } else { None }
        }).unwrap_or_else(|| {
            let n = format!("generated_id_{}", id_counter);
            *id_counter += 1;
            n
        });

        // Rename all occurrences so child IDs are consistent with the generate phase.
        let file_content = if !original_id.is_empty() {
            file_content.replace(&original_id, &n_id)
        } else {
            file_content
        };

        let children_slot_id = if !children_slot_id_raw.is_empty() && !original_id.is_empty() {
            children_slot_id_raw.replace(&original_id, &n_id)
        } else {
            children_slot_id_raw
        };

        let tokens: proc_macro::TokenStream = file_content.parse().unwrap();

        let mut res = RmlParser::empty();
        match syn::parse::Parser::parse(|input: ParseStream| {
            res = RmlParser::parse_with_path(input, component_def.path.clone(), true).unwrap();
            Ok(RmlParser::empty())
        }, tokens.clone()) {
            Ok(r) => r,
            Err(_) => {
                RmlParser::empty()
            }
        };

        let (mut component_node, mut components) = (res.root_node, res.components);

        // remove id property if exist
        component_node.properties.retain(|(_, k, _)| k.to_string() != "id");

        components.extend(parent_components.clone());

        // Override the component's properties with the ones passed to this instance
        for (prop_type, prop_key, prop_value) in &self.properties {
            // Find if this property already exists in the component
            if let Some(existing_prop) = component_node.properties.iter_mut().find(|(_, k, _)| k.to_string() == prop_key.to_string()) {
                existing_prop.2 = prop_value.clone();
                if !matches!(prop_type, PropertyType::Unknown) {
                    warn!("Property type defined in component cannot be overridden: {:#?} in {}", prop_key, component_def.name);
                }

            } else {
                // Add new property
                component_node.properties.push((prop_type.clone(), prop_key.clone(), prop_value.clone()));
            }
        }
        
        // Add children from this instance to the component (into the Children slot if present).
        if !children_slot_id.is_empty() && !self.children.is_empty() {
            let inserted = if children_slot_replace {
                replace_slot_node_with_children(&mut component_node, &children_slot_id, self.children.clone())
            } else {
                find_and_insert_into_slot(&mut component_node, &children_slot_id, self.children.clone())
            };
            if !inserted {
                component_node.children.extend(self.children.clone());
            }
        } else {
            component_node.children.extend(self.children.clone());
        }

        // Forward model.* role declarations to internal Repeater (pre_generate side).
        forward_model_props_to_first_repeater(&mut component_node, &self.properties);

        // Generate the component with the applied properties
        let (mut properties, mut node_hierarchy) = component_node.pre_generate_with_components_and_counter(&components, id_counter);

        // Remove global fn-registry entries that came from this component's functions.
        // Component functions are auto-prefixed with the instance id in
        // generate_custom_component_with_counter (e.g. `fn focus` → `fn todo_input_focus`),
        // so they must NOT be treated as simple-named global functions.
        for func in &component_node.functions {
            let fn_name = func.sig.ident.to_string();
            properties.remove(&format!("__fn.{}", fn_name));
        }

        // Fix C: if this component usage has model.* properties and user children,
        // inject role type info + add outer id as virtual Repeater alias so that
        // $.outer_id.model.role transforms work in the delegate.
        let has_model_props = self.properties.iter().any(|(_, k, _)| {
            if let PropertyKey::Composed { base, .. } = k { base == "model" } else { false }
        });
        if has_model_props && !self.children.is_empty() {
            if let Some(delegate_root_id) = self.children[0].properties.iter().find_map(|(_, k, v)| {
                if k.to_string() == "id" { Some(v.to_string()) } else { None }
            }) {
                for (_, k, v) in &self.properties {
                    if let PropertyKey::Composed { base, field } = k {
                        if base == "model" {
                            let type_av = match v.to_string().as_str() {
                                "string" => AbstractValue::String(String::new()),
                                "bool"   => AbstractValue::Bool(false),
                                "number" => AbstractValue::Number(0.0),
                                "color"  => AbstractValue::Color(RED),
                                _ => continue,
                            };
                            properties.insert(format!("{}.{}", delegate_root_id, field), type_av);
                        }
                    }
                }
                properties.entry(format!("{}.index", delegate_root_id)).or_insert(AbstractValue::Number(0.0));
                properties.entry(format!("{}.row",   delegate_root_id)).or_insert(AbstractValue::Number(0.0));
                // Ensure the transform finds delegate_root_id as children[0] for $.n_id.model.role.
                // Update (not push) so the existing entry — built by the component's pre_generate — has
                // the delegate root prepended, making `children[0]` point to `todo_row` not `todo_list_pool_rep`.
                if let Some(entry) = node_hierarchy.iter_mut().find(|(id, _)| id == &n_id) {
                    if !entry.1.contains(&delegate_root_id) {
                        entry.1.insert(0, delegate_root_id);
                    }
                } else {
                    node_hierarchy.push((n_id.clone(), vec![delegate_root_id]));
                }
            }
        }

        (properties, node_hierarchy)
    }
}

/// Recursively find the first Repeater node and push `model.*` properties to it.
/// This lets components that act as delegate containers (like ListView) forward
/// the caller's role type declarations to the internal Repeater so that
/// `auto_repeater_init` registers the right roles and `$.id.model.role` transforms work.
fn forward_model_props_to_first_repeater(node: &mut RmlNode, props: &[(PropertyType, PropertyKey, Value)]) -> bool {
    if node._ident == "Repeater" {
        for (pt, pk, pv) in props {
            if let PropertyKey::Composed { base, .. } = pk {
                if base == "model" {
                    node.properties.push((pt.clone(), pk.clone(), pv.clone()));
                }
            }
        }
        return true;
    }
    for child in &mut node.children {
        if forward_model_props_to_first_repeater(child, props) {
            return true;
        }
    }
    false
}

/// Extract the `Children { id: X }` slot id from a component file and replace
/// `Children {` with `Node {`.  Returns (slot_id, modified_content).
/// If no `Children` node is found the slot_id is empty and the content is unchanged.
/// If the `Children` block has `replace: true`, the slot node will be replaced by the
/// caller's children instead of having them inserted inside it.  Returns (slot_id, content, replace_mode).
fn extract_children_slot(file_content: &str) -> (String, String, bool) {
    let re = Regex::new(r"(?s)Children\s*\{[^}]*?id\s*:\s*(\w+)").unwrap();
    let slot_id = re.captures(file_content)
        .and_then(|c| c.get(1))
        .map(|m| m.as_str().to_string())
        .unwrap_or_default();
    let re_replace = Regex::new(r"(?s)Children\s*\{[^}]*?replace\s*:\s*true").unwrap();
    let replace_mode = re_replace.is_match(file_content);
    let new_content = file_content
        .replace("ChildrenReplace {", "Node {")
        .replace("Children {", "Node {");
    (slot_id, new_content, replace_mode)
}

/// Recursively find the node with the given `slot_id` and append `children` to it.
/// Returns true if the slot was found.
fn find_and_insert_into_slot(node: &mut RmlNode, slot_id: &str, children: Vec<RmlNode>) -> bool {
    let node_id = node.properties.iter().find_map(|(_, k, v)| {
        if k.to_string() == "id" { Some(v.to_string()) } else { None }
    }).unwrap_or_default();
    if node_id == slot_id {
        node.children.extend(children);
        return true;
    }
    for child in &mut node.children {
        if find_and_insert_into_slot(child, slot_id, children.clone()) {
            return true;
        }
    }
    false
}

/// Recursively find the node with the given `slot_id` and REPLACE it with the caller's children.
/// Used when `Children { id: X, replace: true }` is declared — the slot node is a placeholder
/// that gets removed and the user's children take its place directly.
fn replace_slot_node_with_children(node: &mut RmlNode, slot_id: &str, children: Vec<RmlNode>) -> bool {
    for i in 0..node.children.len() {
        let child_id = node.children[i].properties.iter().find_map(|(_, k, v)| {
            if k.to_string() == "id" { Some(v.to_string()) } else { None }
        }).unwrap_or_default();
        if child_id == slot_id {
            node.children.splice(i..=i, children);
            return true;
        }
        if replace_slot_node_with_children(&mut node.children[i], slot_id, children.clone()) {
            return true;
        }
    }
    false
}

/// Returns true if a function defined in an RML block needs `engine: &mut RmlEngine`
/// as its first parameter — i.e., its body uses `$.` syntax or references `engine` directly.
/// Pure utility functions (no `$.` or `engine`) don't need the parameter and should
/// not be listed in `functions_name` for call-site injection.
pub fn fn_needs_engine(func: &syn::ItemFn) -> bool {
    if IMPURE_FNS.with(|s| s.borrow().contains(&func.sig.ident.to_string())) {
        return true;
    }
    let block = &func.block;
    let body_str = quote! { #block }.to_string();
    body_str.contains('$') || body_str.contains("engine")
}

thread_local! {
    /// RML fns of the current `rml!` invocation that need `engine`, computed transitively
    /// by `compute_impure_fns` (a fn calling an impure fn by its bare name is impure).
    static IMPURE_FNS: RefCell<std::collections::HashSet<String>> = RefCell::new(Default::default());
}

/// Scan `fn name(...) ... { body }` definitions at any depth of the macro input and record,
/// for the current invocation, which ones need `engine`: those whose body uses `$` or
/// `engine`, plus — transitively — those calling one of them by its bare name.
pub fn compute_impure_fns(input: &proc_macro2::TokenStream) {
    use proc_macro2::{Delimiter, TokenTree};

    fn scan(ts: &proc_macro2::TokenStream, out: &mut Vec<(String, proc_macro2::TokenStream)>) {
        let tokens: Vec<TokenTree> = ts.clone().into_iter().collect();
        for (i, t) in tokens.iter().enumerate() {
            match t {
                TokenTree::Ident(kw) if kw == "fn" => {
                    if let Some(TokenTree::Ident(name)) = tokens.get(i + 1) {
                        let body = tokens[i + 2..].iter().find_map(|t| match t {
                            TokenTree::Group(g) if g.delimiter() == Delimiter::Brace => Some(g.stream()),
                            _ => None,
                        });
                        if let Some(body) = body {
                            out.push((name.to_string(), body));
                        }
                    }
                }
                TokenTree::Group(g) => scan(&g.stream(), out),
                _ => {}
            }
        }
    }
    fn uses_engine(ts: &proc_macro2::TokenStream) -> bool {
        ts.clone().into_iter().any(|t| match t {
            TokenTree::Punct(p) => p.as_char() == '$',
            TokenTree::Ident(i) => i == "engine",
            TokenTree::Group(g) => uses_engine(&g.stream()),
            TokenTree::Literal(_) => false,
        })
    }
    fn calls(ts: &proc_macro2::TokenStream, out: &mut Vec<String>) {
        let tokens: Vec<TokenTree> = ts.clone().into_iter().collect();
        for (i, t) in tokens.iter().enumerate() {
            match t {
                TokenTree::Ident(id) => {
                    let is_call = matches!(tokens.get(i + 1), Some(TokenTree::Group(g)) if g.delimiter() == Delimiter::Parenthesis);
                    if is_call && !is_method_or_path_call(&tokens, i) {
                        out.push(id.to_string());
                    }
                }
                TokenTree::Group(g) => calls(&g.stream(), out),
                _ => {}
            }
        }
    }

    let mut fns = Vec::new();
    scan(input, &mut fns);
    let mut impure: std::collections::HashSet<String> =
        fns.iter().filter(|(_, body)| uses_engine(body)).map(|(n, _)| n.clone()).collect();
    let callees: Vec<(String, Vec<String>)> = fns
        .iter()
        .map(|(n, body)| {
            let mut c = Vec::new();
            calls(body, &mut c);
            (n.clone(), c)
        })
        .collect();
    loop {
        let before = impure.len();
        for (name, called) in &callees {
            if !impure.contains(name) && called.iter().any(|c| impure.contains(c)) {
                impure.insert(name.clone());
            }
        }
        if impure.len() == before {
            break;
        }
    }
    IMPURE_FNS.with(|s| *s.borrow_mut() = impure);
}