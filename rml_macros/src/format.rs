use std::collections::HashMap;

use proc_macro2::{Delimiter, Group, Span, TokenStream, TokenTree};
use quote::{format_ident, quote, quote_spanned};
use rml_core::AbstractValue;

// ---------------------------------------------------------------------------
// Token-stream walker: resolves `$.node.prop` sugar
// ---------------------------------------------------------------------------

/// Transform all `$.node.prop` occurrences in `input` into engine API calls.
///
/// * `this_id`  — the id of the current node (alias for `$.this`)
/// * `parent_id` — the id of the parent node (alias for `$.parent`)
/// * `properties_mapping` — `"node.prop"` → `AbstractValue` (for type info)
/// * `node_hierarchy` — `(parent_id, [child_ids…])` pairs (for `childrens[i]`)
pub fn transform_dollar_tokens(
    input: TokenStream,
    this_id: &str,
    parent_id: &str,
    properties_mapping: &HashMap<String, AbstractValue>,
    node_hierarchy: &[(String, Vec<String>)],
) -> TokenStream {
    let tokens: Vec<TokenTree> = input.into_iter().collect();
    transform_slice(&tokens, this_id, parent_id, properties_mapping, node_hierarchy)
}

fn transform_slice(
    tokens: &[TokenTree],
    this_id: &str,
    parent_id: &str,
    pm: &HashMap<String, AbstractValue>,
    nh: &[(String, Vec<String>)],
) -> TokenStream {
    let mut result: Vec<TokenTree> = Vec::new();
    let mut i = 0;

    while i < tokens.len() {
        if let Some((ts, consumed)) = try_dollar(tokens, i, this_id, parent_id, pm, nh) {
            result.extend(ts.into_iter());
            i += consumed;
            continue;
        }

        if let TokenTree::Group(ref g) = tokens[i] {
            let inner_toks: Vec<TokenTree> = g.stream().into_iter().collect();
            let inner = transform_slice(&inner_toks, this_id, parent_id, pm, nh);
            let mut new_group = Group::new(g.delimiter(), inner);
            new_group.set_span(g.span());
            result.push(TokenTree::Group(new_group));
            i += 1;
            continue;
        }

        result.push(tokens[i].clone());
        i += 1;
    }

    result.into_iter().collect()
}

/// Returns `Some((replacement_ts, tokens_consumed))` when a `$.` pattern starts at `i`.
fn try_dollar(
    t: &[TokenTree],
    i: usize,
    this_id: &str,
    parent_id: &str,
    pm: &HashMap<String, AbstractValue>,
    nh: &[(String, Vec<String>)],
) -> Option<(TokenStream, usize)> {
    is_punct(t.get(i)?, '$')?;
    let dollar_span = t[i].span();
    is_punct(t.get(i + 1)?, '.')?;
    let raw_node = as_ident(t.get(i + 2)?)?;

    // --- palette helpers: $.palette_color("name", fallback) / $.palette_number(...) / $.palette_string(...) ---
    // These 4-token patterns ($  .  fn_name  (args)) bypass the normal $.node.prop flow.
    if matches!(raw_node.as_str(), "palette_color" | "palette_number" | "palette_string") {
        if let Some(TokenTree::Group(args)) = t.get(i + 3) {
            if args.delimiter() == Delimiter::Parenthesis {
                let fn_name_ident = proc_macro2::Ident::new(&raw_node, dollar_span);
                let args_ts = args.stream();
                let transformed_args = transform_dollar_tokens(args_ts, this_id, parent_id, pm, nh);
                let ts = quote! { engine.#fn_name_ident(#transformed_args) };
                return Some((ts, 4));
            }
        }
    }

    let node_id = match raw_node.as_str() {
        "this" => this_id.to_string(),
        "parent" => parent_id.to_string(),
        other => other.to_string(),
    };
    is_punct(t.get(i + 3)?, '.')?;
    let prop = as_ident(t.get(i + 4)?)?;

    // --- model method calls: $.model.append(item) / .remove(key) / .edit(key, item) ---
    if matches!(prop.as_str(), "append" | "remove" | "edit") {
        if let Some(TokenTree::Group(args)) = t.get(i + 5) {
            if args.delimiter() == Delimiter::Parenthesis {
                let args_ts = args.stream();
                let ts = match prop.as_str() {
                    "append" => quote! { engine.model_push(#node_id, #args_ts) },
                    "remove" => quote! { engine.model_remove(#node_id, #args_ts) },
                    "edit"   => quote! { engine.model_edit(#node_id, #args_ts) },
                    _ => unreachable!(),
                };
                return Some((ts, 6));
            }
        }
    }

    // --- 7-token model field: $.{repeater_id}.model.{field} ---
    if prop == "model" {
        let field_opt = (|| -> Option<String> {
            is_punct(t.get(i + 5)?, '.')?;
            as_ident(t.get(i + 6)?)
        })();
        if let Some(field) = field_opt {
            let template_root = nh
                .iter()
                .find(|(rid, _)| rid == &node_id)
                .and_then(|(_, children)| children.first())
                .map(|s| s.as_str())
                .unwrap_or("");
            if !template_root.is_empty() {
                let key = format!("{}.{}", template_root, field);
                let after7 = i + 7;
                if let Some((setter_ts, consumed)) =
                    try_assign(t, after7, template_root, &field, &key, pm, this_id, parent_id, nh)
                {
                    return Some((setter_ts, 7 + consumed));
                }
                if let Some(getter) = make_getter(template_root, &field, &key, pm, dollar_span) {
                    return Some((getter, 7));
                }
            }
        }
    }

    // --- special built-in virtual properties ---
    // Skip when node_id is empty (unresolved $.this / $.parent in the global pre-pass);
    // they'll be handled later by the per-node transform with the actual ids.
    if node_id.is_empty() {
        return None;
    }

    if prop == "children_count" {
        let ts = quote! { engine.get_children_count_by_id(#node_id) };
        return Some((ts, 5));
    }

    // flat_children_count / flat_childrens: same as children_count / childrens but
    // Repeater children are expanded in-place (shows instances, not the Repeater container).
    if prop == "flat_children_count" {
        let ts = quote! { engine.get_flat_children_count_by_id(#node_id) };
        return Some((ts, 5));
    }

    if prop == "id" {
        let ts = quote! { #node_id };
        return Some((ts, 5));
    }

    // --- $.node.childrens[idx].prop ---
    if prop == "childrens" {
        return try_childrens(t, i, &node_id, this_id, parent_id, pm, nh, false);
    }

    // --- $.node.flat_childrens[idx].prop ---
    if prop == "flat_childrens" {
        return try_childrens(t, i, &node_id, this_id, parent_id, pm, nh, true);
    }

    let key = format!("{}.{}", node_id, prop);
    let after = i + 5;

    // --- function call: $.node.fn_name(args) ---
    // If prop is a known global function (`__fn.{prop}` in pm), call it by its
    // simple name.  Otherwise (component function, auto-prefixed), fall back to
    // the conventional `{node_id}_{prop}` prefixed name.
    if let Some(TokenTree::Group(args_group)) = t.get(i + 5) {
        if args_group.delimiter() == Delimiter::Parenthesis {
            let maybe_fn_name: Option<String> = if pm.contains_key(&format!("__fn.{}", prop)) {
                // Global (main-file) function: call by simple name.
                Some(prop.clone())
            } else if !pm.contains_key(&key) {
                // Not a known property → assume component function with prefixed name.
                Some(format!("{}_{}", node_id, prop))
            } else {
                None
            };
            if let Some(fn_name_str) = maybe_fn_name {
                let fn_name_ident =
                    proc_macro2::Ident::new(&fn_name_str, dollar_span);
                let args_ts: proc_macro2::TokenStream = args_group.stream();
                let transformed_args =
                    transform_dollar_tokens(args_ts, this_id, parent_id, pm, nh);
                // Bool(true) = impure (needs engine), Bool(false) = pure utility
                let needs_engine = pm
                    .get(&format!("__fn.{}", prop))
                    .and_then(|v| v.to_bool())
                    .unwrap_or(true);
                let ts = if needs_engine {
                    if transformed_args.is_empty() {
                        quote! { #fn_name_ident(engine) }
                    } else {
                        quote! { #fn_name_ident(engine, #transformed_args) }
                    }
                } else {
                    if transformed_args.is_empty() {
                        quote! { #fn_name_ident() }
                    } else {
                        quote! { #fn_name_ident(#transformed_args) }
                    }
                };
                return Some((ts, 6));
            }
        }
    }

    // --- write / compound-write ---
    if let Some((setter_ts, setter_consumed)) =
        try_assign(t, after, &node_id, &prop, &key, pm, this_id, parent_id, nh)
    {
        return Some((setter_ts, 5 + setter_consumed));
    }

    // --- read ---
    let getter = make_getter(&node_id, &prop, &key, pm, dollar_span)?;
    Some((getter, 5))
}

// ---------------------------------------------------------------------------
// childrens[idx].prop
// ---------------------------------------------------------------------------

fn try_childrens(
    t: &[TokenTree],
    i: usize,
    node_id: &str,
    this_id: &str,
    parent_id: &str,
    pm: &HashMap<String, AbstractValue>,
    nh: &[(String, Vec<String>)],
    flat: bool,
) -> Option<(TokenStream, usize)> {
    // tokens: i=$ i+1=. i+2=node i+3=. i+4=childrens i+5=[idx] i+6=. i+7=prop
    let idx_group = match t.get(i + 5)? {
        TokenTree::Group(g) if g.delimiter() == Delimiter::Bracket => g,
        _ => return None,
    };
    is_punct(t.get(i + 6)?, '.')?;
    let prop = as_ident(t.get(i + 7)?)?;

    let idx_ts = idx_group.stream();
    let after = i + 8;

    let children: &[String] = nh
        .iter()
        .find(|(id, _)| id == node_id)
        .map(|(_, v)| v.as_slice())
        .unwrap_or(&[]);

    // --- write ---
    let first_key = children.first().map(|c| format!("{}.{}", c, prop));
    let abs_val = first_key.as_ref().and_then(|k| pm.get(k)).cloned();

    if let Some(ref av) = abs_val {
        if let Some((assign_ts, assign_consumed)) =
            try_childrens_assign(t, after, node_id, &prop, av, &idx_ts, this_id, parent_id, pm, nh, flat)
        {
            return Some((assign_ts, 8 + assign_consumed));
        }
    }

    // --- read: use runtime child ID lookup ---
    // For flat=true, Repeater children are expanded in-place via get_nth_flat_child_str_id.
    if prop == "id" {
        let ts = if flat {
            quote! { engine.get_nth_flat_child_str_id(#node_id, (#idx_ts) as usize) }
        } else {
            quote! { engine.get_nth_child_str_id(#node_id, (#idx_ts) as usize) }
        };
        return Some((ts, 8));
    }

    let first_child = children.first()?;
    let key = format!("{}.{}", first_child, prop);
    let getter = if flat {
        match pm.get(&key)? {
            AbstractValue::Number(_) => quote! {{
                let _rml_cid = engine.get_nth_flat_child_str_id(#node_id, (#idx_ts) as usize);
                engine.get_number_property_of_node(&_rml_cid, #prop, 0.0)
            }},
            AbstractValue::String(_) => quote! {{
                let _rml_cid = engine.get_nth_flat_child_str_id(#node_id, (#idx_ts) as usize);
                engine.get_string_property_of_node(&_rml_cid, #prop, "".to_string())
            }},
            AbstractValue::Bool(_) => quote! {{
                let _rml_cid = engine.get_nth_flat_child_str_id(#node_id, (#idx_ts) as usize);
                engine.get_bool_property_of_node(&_rml_cid, #prop, false)
            }},
            AbstractValue::Color(_) => quote! {{
                let _rml_cid = engine.get_nth_flat_child_str_id(#node_id, (#idx_ts) as usize);
                engine.get_color_property_of_node(&_rml_cid, #prop, RED)
            }},
            _ => return None,
        }
    } else {
        match pm.get(&key)? {
            AbstractValue::Number(_) => quote! {{
                let _rml_cid = engine.get_nth_child_str_id(#node_id, (#idx_ts) as usize);
                engine.get_number_property_of_node(&_rml_cid, #prop, 0.0)
            }},
            AbstractValue::String(_) => quote! {{
                let _rml_cid = engine.get_nth_child_str_id(#node_id, (#idx_ts) as usize);
                engine.get_string_property_of_node(&_rml_cid, #prop, "".to_string())
            }},
            AbstractValue::Bool(_) => quote! {{
                let _rml_cid = engine.get_nth_child_str_id(#node_id, (#idx_ts) as usize);
                engine.get_bool_property_of_node(&_rml_cid, #prop, false)
            }},
            AbstractValue::Color(_) => quote! {{
                let _rml_cid = engine.get_nth_child_str_id(#node_id, (#idx_ts) as usize);
                engine.get_color_property_of_node(&_rml_cid, #prop, RED)
            }},
            _ => return None,
        }
    };
    Some((getter, 8))
}

fn try_childrens_assign(
    t: &[TokenTree],
    after: usize,
    node_id: &str,
    prop: &str,
    av: &AbstractValue,
    idx_ts: &TokenStream,
    this_id: &str,
    parent_id: &str,
    pm: &HashMap<String, AbstractValue>,
    nh: &[(String, Vec<String>)],
    flat: bool,
) -> Option<(TokenStream, usize)> {
    let nth_fn: TokenStream = if flat {
        quote! { get_nth_flat_child_str_id }
    } else {
        quote! { get_nth_child_str_id }
    };

    match t.get(after)? {
        TokenTree::Punct(p) if p.as_char() == '=' => {
            if matches!(t.get(after + 1), Some(TokenTree::Punct(p2)) if p2.as_char() == '=') {
                return None; // `==`
            }
            let (val_toks, val_len) = collect_until_semi(t, after + 1);
            let val_ts = transform_slice(
                &val_toks.into_iter().collect::<Vec<_>>(),
                this_id, parent_id, pm, nh,
            );
            let ts = match av {
                AbstractValue::Number(_) => quote! {{
                    let _rml_tmp = #val_ts;
                    let _rml_cid = engine.#nth_fn(#node_id, (#idx_ts) as usize);
                    engine.set_property_of_node(&_rml_cid, #prop, AbstractValue::Number(_rml_tmp));
                }},
                AbstractValue::String(_) => quote! {{
                    let _rml_tmp = (#val_ts).to_string();
                    let _rml_cid = engine.#nth_fn(#node_id, (#idx_ts) as usize);
                    engine.set_property_of_node(&_rml_cid, #prop, AbstractValue::String(_rml_tmp));
                }},
                AbstractValue::Bool(_) => quote! {{
                    let _rml_tmp = #val_ts;
                    let _rml_cid = engine.#nth_fn(#node_id, (#idx_ts) as usize);
                    engine.set_property_of_node(&_rml_cid, #prop, AbstractValue::Bool(_rml_tmp));
                }},
                AbstractValue::Color(_) => quote! {{
                    let _rml_tmp = #val_ts;
                    let _rml_cid = engine.#nth_fn(#node_id, (#idx_ts) as usize);
                    engine.set_property_of_node(&_rml_cid, #prop, AbstractValue::Color(_rml_tmp));
                }},
                _ => quote! { compile_error!("Cannot set property: unsupported type") },
            };
            Some((ts, 1 + val_len + 1))
        }
        TokenTree::Punct(p) if matches!(p.as_char(), '+' | '-' | '*' | '/') => {
            if matches!(t.get(after + 1), Some(TokenTree::Punct(p2)) if p2.as_char() == '=') {
                let op = p.as_char();
                let (val_toks, val_len) = collect_until_semi(t, after + 2);
                let val_ts = transform_slice(
                    &val_toks.into_iter().collect::<Vec<_>>(),
                    this_id, parent_id, pm, nh,
                );
                let op_ts: TokenStream = op.to_string().parse().unwrap();
                let ts = match av {
                    AbstractValue::Number(_) => quote! {{
                        let _rml_cid = engine.#nth_fn(#node_id, (#idx_ts) as usize);
                        engine.set_property_of_node(&_rml_cid, #prop, AbstractValue::Number(
                            engine.get_number_property_of_node(&_rml_cid, #prop, 0.0) #op_ts (#val_ts)
                        ));
                    }},
                    AbstractValue::String(_) if op == '+' => quote! {{
                        let _rml_cid = engine.#nth_fn(#node_id, (#idx_ts) as usize);
                        engine.set_property_of_node(&_rml_cid, #prop, AbstractValue::String(
                            format!("{}{}", engine.get_string_property_of_node(&_rml_cid, #prop, "".to_string()), #val_ts)
                        ));
                    }},
                    _ => quote! { compile_error!("Compound assignment not supported for this type") },
                };
                Some((ts, 2 + val_len + 1))
            } else {
                None
            }
        }
        _ => None,
    }
}

// ---------------------------------------------------------------------------
// Simple / compound assignment
// ---------------------------------------------------------------------------

fn try_assign(
    t: &[TokenTree],
    after: usize,
    node_id: &str,
    prop: &str,
    key: &str,
    pm: &HashMap<String, AbstractValue>,
    this_id: &str,
    parent_id: &str,
    nh: &[(String, Vec<String>)],
) -> Option<(TokenStream, usize)> {
    let av = pm.get(key)?;

    match t.get(after)? {
        TokenTree::Punct(p) if p.as_char() == '=' => {
            if matches!(t.get(after + 1), Some(TokenTree::Punct(p2)) if p2.as_char() == '=') {
                return None; // `==`
            }
            let (val_toks, val_len) = collect_until_semi(t, after + 1);
            let val_ts = transform_slice(
                &val_toks.into_iter().collect::<Vec<_>>(),
                this_id, parent_id, pm, nh,
            );
            Some((make_setter(node_id, prop, av, val_ts), 1 + val_len + 1))
        }
        TokenTree::Punct(p) if matches!(p.as_char(), '+' | '-' | '*' | '/') => {
            if matches!(t.get(after + 1), Some(TokenTree::Punct(p2)) if p2.as_char() == '=') {
                let op = p.as_char();
                let (val_toks, val_len) = collect_until_semi(t, after + 2);
                let val_ts = transform_slice(
                    &val_toks.into_iter().collect::<Vec<_>>(),
                    this_id, parent_id, pm, nh,
                );
                Some((make_compound_setter(node_id, prop, av, op, val_ts), 2 + val_len + 1))
            } else {
                None
            }
        }
        _ => None,
    }
}

// ---------------------------------------------------------------------------
// Getters / setters
// ---------------------------------------------------------------------------

fn make_getter(
    node_id: &str,
    prop: &str,
    key: &str,
    pm: &HashMap<String, AbstractValue>,
    span: Span,
) -> Option<TokenStream> {
    match pm.get(key)? {
        AbstractValue::Number(_) => {
            Some(quote_spanned! { span => engine.get_number_property_of_node(#node_id, #prop, 0.0) })
        }
        AbstractValue::String(_) => {
            Some(quote_spanned! { span => engine.get_string_property_of_node(#node_id, #prop, "".to_string()) })
        }
        AbstractValue::Bool(_) => {
            Some(quote_spanned! { span => engine.get_bool_property_of_node(#node_id, #prop, false) })
        }
        AbstractValue::Color(_) => {
            Some(quote_spanned! { span => engine.get_color_property_of_node(#node_id, #prop, RED) })
        }
        _ => Some(quote_spanned! { span => }),
    }
}

fn make_setter(node_id: &str, prop: &str, av: &AbstractValue, value: TokenStream) -> TokenStream {
    match av {
        AbstractValue::Number(_) => quote! {{
            let _rml_tmp = #value;
            engine.set_property_of_node(#node_id, #prop, AbstractValue::Number(_rml_tmp));
        }},
        AbstractValue::String(_) => quote! {{
            let _rml_tmp = (#value).to_string();
            engine.set_property_of_node(#node_id, #prop, AbstractValue::String(_rml_tmp));
        }},
        AbstractValue::Bool(_) => quote! {{
            let _rml_tmp = #value;
            engine.set_property_of_node(#node_id, #prop, AbstractValue::Bool(_rml_tmp));
        }},
        AbstractValue::Color(_) => quote! {{
            let _rml_tmp = #value;
            engine.set_property_of_node(#node_id, #prop, AbstractValue::Color(_rml_tmp));
        }},
        _ => quote! { compile_error!(concat!("Cannot set property '", #node_id, ".", #prop, "': unsupported type")) },
    }
}

fn make_compound_setter(
    node_id: &str,
    prop: &str,
    av: &AbstractValue,
    op: char,
    value: TokenStream,
) -> TokenStream {
    let op_ts: TokenStream = op.to_string().parse().unwrap();
    match av {
        AbstractValue::Number(_) => quote! {
            engine.set_property_of_node(
                #node_id, #prop,
                AbstractValue::Number(
                    engine.get_number_property_of_node(#node_id, #prop, 0.0) #op_ts (#value)
                )
            );
        },
        AbstractValue::String(_) if op == '+' => quote! {
            engine.set_property_of_node(
                #node_id, #prop,
                AbstractValue::String(format!("{}{}", engine.get_string_property_of_node(#node_id, #prop, "".to_string()), #value))
            );
        },
        _ => quote! { compile_error!("Compound assignment not supported for this type") },
    }
}

// ---------------------------------------------------------------------------
// Utilities
// ---------------------------------------------------------------------------

/// Collect tokens up to (but not including) the first `;` at the current depth.
/// Groups are opaque, so `;` inside a group is never reached.
/// Returns `(tokens_before_semi, number_of_tokens_consumed_before_semi)`.
fn collect_until_semi(t: &[TokenTree], start: usize) -> (Vec<TokenTree>, usize) {
    let mut result = Vec::new();
    for (i, tok) in t[start..].iter().enumerate() {
        if let TokenTree::Punct(p) = tok {
            if p.as_char() == ';' {
                return (result, i);
            }
        }
        result.push(tok.clone());
    }
    (result, t.len() - start)
}

fn is_punct(tt: &TokenTree, ch: char) -> Option<()> {
    if let TokenTree::Punct(p) = tt {
        if p.as_char() == ch {
            return Some(());
        }
    }
    None
}

fn as_ident(tt: &TokenTree) -> Option<String> {
    if let TokenTree::Ident(i) = tt {
        Some(i.to_string())
    } else {
        None
    }
}

// ---------------------------------------------------------------------------
// collect_children (used by repeater logic)
// ---------------------------------------------------------------------------

pub fn collect_children<'a>(
    node_hierarchy: &'a [(String, Vec<String>)],
    id: &'a str,
    out: &mut Vec<&'a str>,
) {
    let Some(children) = node_hierarchy
        .iter()
        .find(|(curr_id, _)| curr_id == id)
        .map(|(_, v)| v)
    else {
        return;
    };

    for child in children {
        out.push(child.as_str());
        collect_children(node_hierarchy, child, out);
    }
}

// ---------------------------------------------------------------------------
// inject_engine_calls_ts — token-stream replacement for the old text-based
// engine-argument injector.  Walks the stream recursively, prepends `engine`
// or `&mut engine` to every direct call of a user-defined function, and
// tracks `move |engine|` closures so inner calls stay un-ref'd.
// ---------------------------------------------------------------------------

pub fn inject_engine_calls_ts(
    ts: TokenStream,
    functions: &[String],
    mutable: bool,
) -> TokenStream {
    if functions.is_empty() {
        return ts;
    }
    let tokens: Vec<TokenTree> = ts.into_iter().collect();
    inject_in_slice(&tokens, functions, mutable)
}

fn inject_in_slice(tokens: &[TokenTree], functions: &[String], mutable: bool) -> TokenStream {
    let mut result: Vec<TokenTree> = Vec::new();
    let mut i = 0;

    while i < tokens.len() {
        // Skip function definitions: `fn ident (params)` — emit header unchanged,
        // then process the body (brace group) with mutable=false so that calls to
        // other RML functions inside the body use `engine` (re-borrow) not `&mut engine`.
        if let TokenTree::Ident(kw) = &tokens[i] {
            if kw.to_string() == "fn" {
                result.push(tokens[i].clone()); // fn
                i += 1;
                if i < tokens.len() {
                    result.push(tokens[i].clone()); // name
                    i += 1;
                }
                // params group — pass through without injection
                if let Some(TokenTree::Group(g)) = tokens.get(i) {
                    if g.delimiter() == Delimiter::Parenthesis {
                        result.push(tokens[i].clone());
                        i += 1;
                    }
                }
                // return type tokens (e.g. `-> String`) + body brace group
                while i < tokens.len() {
                    if let TokenTree::Group(g) = &tokens[i] {
                        if g.delimiter() == Delimiter::Brace {
                            // fn body — inject with mutable=false (re-borrow, not &mut)
                            let inner_toks: Vec<TokenTree> = g.stream().into_iter().collect();
                            let new_body = inject_in_slice(&inner_toks, functions, false);
                            let mut new_g = Group::new(g.delimiter(), new_body);
                            new_g.set_span(g.span());
                            result.push(TokenTree::Group(new_g));
                            i += 1;
                            break;
                        }
                    }
                    result.push(tokens[i].clone());
                    i += 1;
                }
                continue;
            }
        }

        // Detect `move |param|` → body runs in callback context (mutable = false).
        if let TokenTree::Ident(kw) = &tokens[i] {
            if kw.to_string() == "move" {
                if let (
                    Some(TokenTree::Punct(p1)),
                    Some(TokenTree::Ident(_param)),
                    Some(TokenTree::Punct(p2)),
                ) = (tokens.get(i + 1), tokens.get(i + 2), tokens.get(i + 3))
                {
                    if p1.as_char() == '|' && p2.as_char() == '|' {
                        result.push(tokens[i].clone());     // move
                        result.push(tokens[i + 1].clone()); // |
                        result.push(tokens[i + 2].clone()); // param
                        result.push(tokens[i + 3].clone()); // |
                        i += 4;
                        // The body (Brace group) follows — process in callback ctx.
                        if let Some(TokenTree::Group(body)) = tokens.get(i) {
                            let inner_toks: Vec<TokenTree> = body.stream().into_iter().collect();
                            let new_body = inject_in_slice(&inner_toks, functions, false);
                            let mut new_body_g = Group::new(body.delimiter(), new_body);
                            new_body_g.set_span(body.span());
                            result.push(TokenTree::Group(new_body_g));
                            i += 1;
                        }
                        continue;
                    }
                }
            }
        }

        // Detect direct function call: `fn_name ( ... )` where fn_name is in functions.
        if let TokenTree::Ident(ident) = &tokens[i] {
            let name = ident.to_string();
            if functions.contains(&name) {
                if let Some(TokenTree::Group(args)) = tokens.get(i + 1) {
                    if args.delimiter() == Delimiter::Parenthesis {
                        let inner_toks: Vec<TokenTree> = args.stream().into_iter().collect();

                        if first_arg_is_engine(&inner_toks) {
                            // engine already injected — just recurse into existing args
                            let new_args = inject_in_slice(&inner_toks, functions, mutable);
                            result.push(tokens[i].clone());
                            result.push(TokenTree::Group(Group::new(Delimiter::Parenthesis, new_args)));
                        } else {
                            let engine_arg: TokenStream = if mutable {
                                quote! { &mut engine }
                            } else {
                                quote! { engine }
                            };
                            let arg_groups = split_comma_args(&inner_toks);
                            if arg_groups.is_empty() {
                                // No args: simple engine-only call
                                result.push(tokens[i].clone());
                                result.push(TokenTree::Group(Group::new(
                                    Delimiter::Parenthesis,
                                    engine_arg,
                                )));
                            } else {
                                // Extract each arg to a temp let binding so nested
                                // engine borrows are sequential, not simultaneous.
                                let fn_tok = tokens[i].clone();
                                let mut preamble = TokenStream::new();
                                let mut tmp_names: Vec<proc_macro2::Ident> = Vec::new();
                                for (idx, arg_toks) in arg_groups.iter().enumerate() {
                                    let processed =
                                        inject_in_slice(arg_toks, functions, mutable);
                                    let tmp = format_ident!("_rml_arg_{}", idx);
                                    preamble.extend(quote! { let #tmp = #processed; });
                                    tmp_names.push(tmp);
                                }
                                let block_ts: TokenStream = quote! {
                                    { #preamble #fn_tok(#engine_arg, #(#tmp_names),*) }
                                };
                                result.extend(block_ts.into_iter());
                            }
                        }

                        i += 2;
                        continue;
                    }
                }
            }
        }

        // Recurse into any other group.
        if let TokenTree::Group(g) = &tokens[i] {
            let inner_toks: Vec<TokenTree> = g.stream().into_iter().collect();
            let new_inner = inject_in_slice(&inner_toks, functions, mutable);
            let mut new_g = Group::new(g.delimiter(), new_inner);
            new_g.set_span(g.span());
            result.push(TokenTree::Group(new_g));
            i += 1;
            continue;
        }

        result.push(tokens[i].clone());
        i += 1;
    }

    result.into_iter().collect()
}

/// Split a flat token slice by top-level commas.
/// Groups (parentheses, brackets, braces) are opaque single tokens, so commas
/// inside them are hidden and don't affect the split.
fn split_comma_args(tokens: &[TokenTree]) -> Vec<Vec<TokenTree>> {
    let mut groups: Vec<Vec<TokenTree>> = vec![Vec::new()];
    for tok in tokens {
        if let TokenTree::Punct(p) = tok {
            if p.as_char() == ',' {
                groups.push(Vec::new());
                continue;
            }
        }
        groups.last_mut().unwrap().push(tok.clone());
    }
    groups.into_iter().filter(|g| !g.is_empty()).collect()
}

fn first_arg_is_engine(tokens: &[TokenTree]) -> bool {
    let mut iter = tokens.iter();
    match iter.next() {
        Some(TokenTree::Ident(i)) if i.to_string() == "engine" => true,
        Some(TokenTree::Punct(p)) if p.as_char() == '&' => {
            matches!(iter.next(), Some(TokenTree::Ident(i)) if i.to_string() == "mut")
                && matches!(iter.next(), Some(TokenTree::Ident(i)) if i.to_string() == "engine")
        }
        _ => false,
    }
}

// ---------------------------------------------------------------------------
// inject_engine_in_block — used for syn::ItemFn bodies
// ---------------------------------------------------------------------------

pub fn inject_engine_in_block(mut block: syn::Block, initializer: bool) -> syn::Block {
    use syn::{Expr, Stmt};

    block.stmts = block
        .stmts
        .into_iter()
        .map(|stmt| match stmt {
            Stmt::Expr(expr, semi_opt) => {
                let expr = match expr {
                    Expr::Call(mut call) => {
                        let has_engine = call
                            .args
                            .iter()
                            .any(|arg| matches!(arg, Expr::Path(p) if p.path.is_ident("engine")));

                        if !has_engine {
                            if initializer {
                                let engine_expr: Expr = syn::parse_quote!(&mut engine);
                                call.args.insert(0, engine_expr);
                            } else {
                                let engine_expr: Expr = syn::parse_quote!(engine);
                                call.args.insert(0, engine_expr);
                            }
                        }

                        Expr::Call(call)
                    }
                    other => other,
                };
                Stmt::Expr(expr, semi_opt)
            }
            other => other,
        })
        .collect();

    block
}

// ---------------------------------------------------------------------------
// find_related_property_for_binding — analyses the TRANSFORMED block string
// to find which properties a binding expression depends on.
// ---------------------------------------------------------------------------

pub fn format_code_for_binding_extraction(code: &str) -> String {
    let mut code = code.replace('\n', "").replace('\r', "");
    let macros = [
        "get_value!",
        "get_number!",
        "get_string!",
        "get_bool!",
        "get_color!",
        "get_computed_x!",
        "get_computed_y!",
        "get_computed_width!",
        "get_computed_height!",
        "get_number_property_of_node",
        "get_string_property_of_node",
        "get_bool_property_of_node",
        "get_color_property_of_node",
        "get_property_of_node",
    ];
    for m in macros {
        code = code.replace(m, &format!("\n{}", m));
    }
    code
}

pub fn find_related_property_for_binding(
    id: String,
    property: String,
    block_string: String,
) -> Vec<(String, String)> {
    let block_string = format_code_for_binding_extraction(&block_string);
    let mut related_properties = Vec::new();

    for line in block_string.lines() {
        let line = line.trim();

        // Palette helpers are scanned unconditionally — a line can contain both
        // get_xxx_property_of_node(...) and palette_color(...), and the else-if
        // chain would have silently dropped the palette dependencies.
        if line.contains("palette_color(")
            || line.contains("palette_number(")
            || line.contains("palette_string(")
        {
            for fn_sig in &["palette_color(", "palette_number(", "palette_string("] {
                let mut offset = 0;
                while let Some(pos) = line[offset..].find(fn_sig) {
                    let after_paren = offset + pos + fn_sig.len();
                    let rest = &line[after_paren..];
                    if let Some(q1) = rest.find('"') {
                        let content = &rest[q1 + 1..];
                        if let Some(q2) = content.find('"') {
                            let prop_name = &content[..q2];
                            if !prop_name.is_empty() {
                                related_properties.push(("palette".to_string(), prop_name.to_string()));
                            }
                        }
                    }
                    offset = after_paren;
                }
            }
        }

        if line.contains("get_value!")
            || line.contains("get_number!")
            || line.contains("get_string!")
            || line.contains("get_bool!")
            || line.contains("get_color!")
            || line.contains("get_computed_x!")
            || line.contains("get_computed_y!")
            || line.contains("get_computed_width!")
            || line.contains("get_computed_height!")
        {
            if let (Some(start), Some(end)) = (line.find('('), line.find(')')) {
                let params = &line[start + 1..end];
                let parts: Vec<&str> = params.split(',').map(|s| s.trim()).collect();
                if parts.len() >= 3 {
                    let node_name = parts[1];
                    let prop_name = parts[2].trim_matches('"');
                    if node_name == id && prop_name == property {
                        continue;
                    }
                    related_properties.push((node_name.to_string(), prop_name.to_string()));
                }
            }
        } else if line.contains("get_number_property_of_node")
            || line.contains("get_string_property_of_node")
            || line.contains("get_bool_property_of_node")
            || line.contains("get_color_property_of_node")
            || line.contains("get_property_of_node")
        {
            if let (Some(start), Some(end)) = (line.find('('), line.rfind(')')) {
                let params = &line[start + 1..end];
                let parts: Vec<&str> = params.split(',').map(|s| s.trim()).collect();
                if parts.len() >= 2 {
                    let node_name = parts[0].trim_matches('"');
                    let prop_name = parts[1].trim_matches('"');
                    if node_name == id && prop_name == property {
                        continue;
                    }
                    related_properties.push((node_name.to_string(), prop_name.to_string()));
                }
            }
        }
    }

    let mut seen = std::collections::HashSet::new();
    related_properties.retain(|item| seen.insert(item.clone()));

    related_properties
}
