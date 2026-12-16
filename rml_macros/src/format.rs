use std::collections::HashMap;

use proc_macro2::{Delimiter, Group, Punct, Spacing, Span, TokenStream, TokenTree};
use quote::{format_ident, quote, quote_spanned};
use crate::structs::AbstractValue;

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

/// Placed after the `$` of an assignment by [`mark_keep_binding`].
pub(crate) const KEEP_BINDING: &str = "__rml_keep_binding";

/// Mark the assignments of a component file (`$.node.prop = v`, `+=`, `-=`, `*=`, `/=`,
/// `$.node.childrens[i].prop = v`, `$.repeater.model.role = v`): they keep the binding of
/// the property they write. A component updates its own state the way Qt Quick's C++
/// controls do: a Slider that moves doesn't remove the binding its user put on `value`.
/// An assignment written by the user removes the binding, as in QML.
pub fn mark_keep_binding(input: TokenStream) -> TokenStream {
    let tokens: Vec<TokenTree> = input.into_iter().collect();
    let mut out: Vec<TokenTree> = Vec::with_capacity(tokens.len());
    for (i, token) in tokens.iter().enumerate() {
        match token {
            TokenTree::Group(g) => {
                let mut group = Group::new(g.delimiter(), mark_keep_binding(g.stream()));
                group.set_span(g.span());
                out.push(TokenTree::Group(group));
            }
            TokenTree::Punct(p) if p.as_char() == '$' && starts_assignment(&tokens, i + 1) => {
                out.push(token.clone());
                out.push(TokenTree::Ident(proc_macro2::Ident::new(KEEP_BINDING, p.span())));
            }
            _ => out.push(token.clone()),
        }
    }
    out.into_iter().collect()
}

/// Whether the `.name` segments (and `[index]` groups) starting at `i` are followed by `=`
/// or by a compound assignment (`+=`, `-=`, `*=`, `/=`).
fn starts_assignment(t: &[TokenTree], mut i: usize) -> bool {
    let mut segments = 0;
    loop {
        match (t.get(i), t.get(i + 1)) {
            (Some(TokenTree::Punct(p)), Some(TokenTree::Ident(_))) if p.as_char() == '.' => {
                segments += 1;
                i += 2;
            }
            (Some(TokenTree::Group(g)), _) if g.delimiter() == Delimiter::Bracket && segments > 0 => i += 1,
            _ => break,
        }
    }
    let punct_at = |k: usize, chars: &[char]| {
        matches!(t.get(k), Some(TokenTree::Punct(p)) if chars.contains(&p.as_char()))
    };
    match t.get(i) {
        _ if segments < 2 => false,
        Some(TokenTree::Punct(p)) if p.as_char() == '=' => !punct_at(i + 1, &['=', '>']),
        Some(TokenTree::Punct(p)) if matches!(p.as_char(), '+' | '-' | '*' | '/') && p.spacing() == Spacing::Joint => {
            punct_at(i + 1, &['='])
        }
        _ => false,
    }
}

pub(crate) fn is_keep_marker(token: Option<&TokenTree>) -> bool {
    matches!(token, Some(TokenTree::Ident(id)) if id == KEEP_BINDING)
}

/// Whether `$` at `i` starts the RML syntax (`$.`, or `$` + marker): not `$x` of a `macro_rules!`.
fn starts_rml_dollar(tokens: &[TokenTree], i: usize) -> bool {
    let next = if is_keep_marker(tokens.get(i + 1)) { i + 2 } else { i + 1 };
    is_punct(&tokens[i], '$').is_some() && matches!(tokens.get(next), Some(TokenTree::Punct(p)) if p.as_char() == '.')
}

/// Whether `ts` still contains a `$.` expression at any depth.
pub fn contains_unresolved_dollar(ts: &TokenStream) -> bool {
    let tokens: Vec<TokenTree> = ts.clone().into_iter().collect();
    (0..tokens.len()).any(|i| match &tokens[i] {
        TokenTree::Group(g) => contains_unresolved_dollar(&g.stream()),
        _ => starts_rml_dollar(&tokens, i),
    })
}

/// An error for each `$.node.prop` expression left in the generated code: its node is
/// unknown, or its property unknown or declared without a type.
/// `declared`: every declared property, as `"node.prop"`, typed or not.
pub fn unresolved_dollars(
    ts: &TokenStream,
    pm: &HashMap<String, AbstractValue>,
    nh: &[(String, Vec<String>)],
    declared: &std::collections::HashSet<String>,
    errors: &mut Vec<syn::Error>,
) {
    let tokens: Vec<TokenTree> = ts.clone().into_iter().collect();
    for (i, token) in tokens.iter().enumerate() {
        if let TokenTree::Group(g) = token {
            unresolved_dollars(&g.stream(), pm, nh, declared, errors);
        } else if starts_rml_dollar(&tokens, i) {
            let start = if is_keep_marker(tokens.get(i + 1)) { i + 2 } else { i + 1 };
            // `.name` segments and `[index]` groups.
            let mut path: Vec<String> = Vec::new();
            let mut k = start;
            loop {
                match (tokens.get(k), tokens.get(k + 1)) {
                    (Some(TokenTree::Punct(p)), Some(TokenTree::Ident(name))) if p.as_char() == '.' => {
                        path.push(name.to_string());
                        k += 2;
                    }
                    (Some(TokenTree::Group(g)), _) if g.delimiter() == Delimiter::Bracket && !path.is_empty() => {
                        path.push("[..]".to_string());
                        k += 1;
                    }
                    _ => break,
                }
            }
            errors.push(syn::Error::new(token.span(), diagnose_dollar(&path, pm, nh, declared)));
        }
    }
}

fn diagnose_dollar(
    path: &[String],
    pm: &HashMap<String, AbstractValue>,
    nh: &[(String, Vec<String>)],
    declared: &std::collections::HashSet<String>,
) -> String {
    let shown = format!("$.{}", path.join(".").replace(".[..]", "[..]"));
    let Some(node) = path.first() else {
        return "expected `$.node.property`".to_string();
    };
    if node == "this" || node == "parent" {
        return format!(
            "cannot resolve `{}`: unknown property, or `$.{}` used in a fn (it names the node where it \
             is written; in a fn, name the node: `$.my_node.prop`)",
            shown, node
        );
    }
    if !nh.iter().any(|(id, _)| id == node) {
        let ids = nh.iter().map(|(id, _)| id.as_str()).filter(|id| !id.starts_with("generated_id_"));
        let hint = crate::structs::closest_match(node, ids).map(|c| format!(" — did you mean `{}`?", c)).unwrap_or_default();
        return format!("unknown node `{}` in `{}`{}", node, shown, hint);
    }
    let (owner, prop) = match path.get(1).map(String::as_str) {
        None => return format!("`{}`: expected a property after the node: `$.{}.prop`", shown, node),
        Some("model") => {
            return format!(
                "cannot resolve `{}`: `$.{}.model.role` reads a role that the Repeater `{}` declares \
                 (`model.role: type`, with type number, bool, string or color)",
                shown, node, node
            )
        }
        Some("childrens") | Some("flat_childrens") => match (path.get(2).map(String::as_str), path.get(3)) {
            (Some("[..]"), Some(prop)) => {
                let first_child = nh.iter().find(|(id, _)| id == node).and_then(|(_, c)| c.first());
                match first_child {
                    Some(child) => (child.clone(), prop.clone()),
                    None => return format!("cannot resolve `{}`: `{}` has no children", shown, node),
                }
            }
            _ => return format!("`{}`: expected `$.{}.childrens[index].prop`", shown, node),
        },
        Some(prop) => (node.clone(), prop.to_string()),
    };
    let key = format!("{}.{}", owner, prop);
    if declared.contains(&key) {
        return format!(
            "`{}` reads or writes `{}.{}`, which is declared without a type: the `$` syntax needs one \
             (`number {}: ...`, or bool, string, color)",
            shown, owner, prop, prop
        );
    }
    let prefix = format!("{}.", owner);
    let candidates = pm.keys().chain(declared.iter()).filter_map(|k| k.strip_prefix(&prefix));
    let hint = crate::structs::closest_match(&prop, candidates).map(|c| format!(" — did you mean `{}`?", c)).unwrap_or_default();
    format!("`{}` has no property `{}` (in `{}`){}", owner, prop, shown, hint)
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
        // `$` + marker: an assignment of a component file, which keeps the binding.
        if is_punct(&tokens[i], '$').is_some() && is_keep_marker(tokens.get(i + 1)) {
            let unmarked: Vec<TokenTree> =
                std::iter::once(tokens[i].clone()).chain(tokens[i + 2..].iter().cloned()).collect();
            if let Some((ts, consumed)) = try_dollar(&unmarked, 0, this_id, parent_id, pm, nh, true) {
                result.extend(ts);
                i += consumed + 1;
            } else {
                // Resolved by a later pass (per node, per Repeater item): keep the marker.
                result.extend(tokens[i..i + 2].iter().cloned());
                i += 2;
            }
            continue;
        }
        if let Some((ts, consumed)) = try_dollar(tokens, i, this_id, parent_id, pm, nh, false) {
            result.extend(ts);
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
/// `keep`: an assignment keeps the binding of the property it writes (component files).
fn try_dollar(
    t: &[TokenTree],
    i: usize,
    this_id: &str,
    parent_id: &str,
    pm: &HashMap<String, AbstractValue>,
    nh: &[(String, Vec<String>)],
    keep: bool,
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
                    try_assign(t, after7, template_root, &field, &key, pm, this_id, parent_id, nh, keep)
                {
                    return Some((setter_ts, 7 + consumed));
                }
                if let Some(getter) = make_getter(template_root, &field, &key, pm, dollar_span) {
                    return Some((getter, 7));
                }
            }
        }
    }

    let id_tok = NodeId(&node_id);

    // --- special built-in virtual properties ---
    // Skip when node_id is empty (unresolved $.this / $.parent in the global pre-pass);
    // they'll be handled later by the per-node transform with the actual ids.
    if node_id.is_empty() {
        return None;
    }

    // --- a model: $.model.add(…), get, set, notify, remove, row_count ---
    // `model` names a table model (`engine.attach_table_model`) when no node has that id.
    if let Some(TokenTree::Group(args)) = t.get(i + 5) {
        if args.delimiter() == Delimiter::Parenthesis
            && MODEL_METHODS.contains(&prop.as_str())
            && !is_node(&node_id, pm, nh)
        {
            let raw: Vec<TokenTree> = args.stream().into_iter().collect();
            let args: Vec<TokenStream> =
                split_comma_args(&raw).iter().map(|arg| transform_slice(arg, this_id, parent_id, pm, nh)).collect();
            return Some((model_call(&node_id, &prop, &args, pm, dollar_span), 6));
        }
    }

    if prop == "children_count" {
        let ts = quote! { engine.get_children_count_by_id(#id_tok) };
        return Some((ts, 5));
    }

    // Note: `pool_size` is a regular property of ListView (the requested size).
    // Use `engine.virtual_pool_size(id)` explicitly to read the live pool size.

    // flat_children_count / flat_childrens: same as children_count / childrens but
    // Repeater children are expanded in-place (shows instances, not the Repeater container).
    if prop == "flat_children_count" {
        let ts = quote! { engine.get_flat_children_count_by_id(#id_tok) };
        return Some((ts, 5));
    }

    if prop == "id" {
        let ts = quote! { #id_tok };
        return Some((ts, 5));
    }

    // --- $.node.childrens[idx].prop ---
    if prop == "childrens" {
        return try_childrens(t, i, &node_id, this_id, parent_id, pm, nh, false, keep);
    }

    // --- $.node.flat_childrens[idx].prop ---
    if prop == "flat_childrens" {
        return try_childrens(t, i, &node_id, this_id, parent_id, pm, nh, true, keep);
    }

    let key = format!("{}.{}", node_id, prop);
    let after = i + 5;

    // --- function call: $.node.fn_name(args) ---
    // A function of the component `node` is an instance of (`__component_fn.{node_id}_{prop}`
    // in pm) comes first, then a global function (`__fn.{prop}`), called by its simple name.
    // Otherwise, fall back to the conventional `{node_id}_{prop}` prefixed name.
    if let Some(TokenTree::Group(args_group)) = t.get(i + 5) {
        if args_group.delimiter() == Delimiter::Parenthesis {
            let own_fn = format!("{}_{}", node_id, prop);
            let is_own = pm.contains_key(&format!("__component_fn.{own_fn}"));
            let maybe_fn_name: Option<String> = if is_own {
                Some(own_fn)
            } else if pm.contains_key(&format!("__fn.{}", prop)) {
                // Global (main-file) function: call by simple name.
                Some(prop.clone())
            } else if !pm.contains_key(&key) {
                // Not a known property → assume component function with prefixed name.
                Some(own_fn)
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
                let needs_engine = is_own || !matches!(pm.get(&format!("__fn.{}", prop)), Some(AbstractValue::Bool(false)));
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
        try_assign(t, after, &node_id, &prop, &key, pm, this_id, parent_id, nh, keep)
    {
        return Some((setter_ts, 5 + setter_consumed));
    }

    // --- read ---
    let getter = make_getter(&node_id, &prop, &key, pm, dollar_span)?;
    Some((getter, 5))
}

// ---------------------------------------------------------------------------
// $.model.method(args)
// ---------------------------------------------------------------------------

/// The methods of `$.model.method(…)`.
const MODEL_METHODS: [&str; 6] = ["add", "get", "set", "notify", "remove", "row_count"];

/// Whether `id` is the id of a node: `$.id.…` is then that node, not a model.
fn is_node(id: &str, pm: &HashMap<String, AbstractValue>, nh: &[(String, Vec<String>)]) -> bool {
    pm.contains_key(&format!("{id}.node_name"))
        || nh.iter().any(|(node, children)| node == id || children.iter().any(|child| child == id))
}

/// `$.model.method(args)`: a call to the 1-D table model named `model`, `args` resolved.
/// A row is a number of RML: a negative one (the `-1` of "no row") is no row, and the
/// engine leaves a row outside the model alone. `get` reads a role with the type a view of
/// the model declares for it (`model.role: type` on its ListView or Repeater).
fn model_call(model: &str, method: &str, args: &[TokenStream], pm: &HashMap<String, AbstractValue>, span: Span) -> TokenStream {
    let row = |arg: &TokenStream| {
        quote! {{
            let _rml_row = (#arg) as f64;
            if _rml_row >= 0.0 { _rml_row as usize } else { usize::MAX }
        }}
    };
    let error = |message: String| quote_spanned! { span => compile_error!(#message) };
    match (method, args) {
        ("row_count", []) => quote! { engine.model_row_count(#model) },
        ("add", pairs) if !pairs.is_empty() && pairs.len() % 2 == 0 => {
            let roles = pairs.chunks(2).map(|pair| {
                let (role, value) = (&pair[0], &pair[1]);
                quote! { (#role, AbstractValue::from(#value)) }
            });
            quote! {{
                let _rml_roles = [#(#roles),*];
                engine.model_insert_row(#model, &_rml_roles)
            }}
        }
        ("get", [r, role]) => {
            let name = syn::parse2::<syn::LitStr>(role.clone()).ok().map(|lit| lit.value());
            let (value, default) = match name.and_then(|name| pm.get(&format!("__model.{model}.{name}"))) {
                Some(AbstractValue::String(_)) => (quote! { AbstractValue::String(_rml_v) }, quote! { String::new() }),
                Some(AbstractValue::Number(_)) => (quote! { AbstractValue::Number(_rml_v) }, quote! { 0.0 }),
                Some(AbstractValue::Bool(_)) => (quote! { AbstractValue::Bool(_rml_v) }, quote! { false }),
                Some(AbstractValue::Color(_)) => (quote! { AbstractValue::Color(_rml_v) }, quote! { RED }),
                _ => {
                    return error(format!(
                        "`$.{model}.get(row, role)` reads a role with the type a view of `{model}` declares for it \
                         (`model.role: string` on its ListView or Repeater), the role written as a string: `\"role\"`. \
                         Without one, read it with `engine.model_get_cell(\"{model}\", row, 0, role)`"
                    ))
                }
            };
            let r = row(r);
            quote! {{
                let _rml_row = #r;
                match engine.model_get_cell(#model, _rml_row, 0, #role) { #value => _rml_v, _ => #default }
            }}
        }
        ("set", [r, role, value]) => {
            let r = row(r);
            quote! {{
                let _rml_row = #r;
                let _rml_value = AbstractValue::from(#value);
                engine.model_set_cell(#model, _rml_row, 0, #role, _rml_value)
            }}
        }
        ("notify", [r]) => {
            let r = row(r);
            quote! {{
                let _rml_row = #r;
                engine.model_notify_cell(#model, _rml_row, 0)
            }}
        }
        ("remove", [r]) => {
            let r = row(r);
            quote! {{
                let _rml_row = #r;
                engine.model_remove_row(#model, _rml_row)
            }}
        }
        _ => {
            let usage = match method {
                "add" => "add(\"role\", value, …)",
                "get" => "get(row, \"role\")",
                "set" => "set(row, \"role\", value)",
                "notify" => "notify(row)",
                "remove" => "remove(row)",
                _ => "row_count()",
            };
            error(format!("`$.{model}.{method}(…)`: expected `$.{model}.{usage}`"))
        }
    }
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
    keep: bool,
) -> Option<(TokenStream, usize)> {
    // tokens: i=$ i+1=. i+2=node i+3=. i+4=childrens i+5=[idx] i+6=. i+7=prop
    let idx_group = match t.get(i + 5)? {
        TokenTree::Group(g) if g.delimiter() == Delimiter::Bracket => g,
        _ => return None,
    };
    is_punct(t.get(i + 6)?, '.')?;
    let prop = as_ident(t.get(i + 7)?)?;

    let idx_ts = idx_group.stream();
    let id_tok = NodeId(node_id);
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
            try_childrens_assign(t, after, node_id, &prop, av, &idx_ts, this_id, parent_id, pm, nh, flat, keep)
        {
            return Some((assign_ts, 8 + assign_consumed));
        }
    }

    // --- read: use runtime child ID lookup ---
    // For flat=true, Repeater children are expanded in-place via get_nth_flat_child_str_id.
    if prop == "id" {
        let ts = if flat {
            quote! { engine.get_nth_flat_child_str_id(#id_tok, (#idx_ts) as usize) }
        } else {
            quote! { engine.get_nth_child_str_id(#id_tok, (#idx_ts) as usize) }
        };
        return Some((ts, 8));
    }

    let first_child = children.first()?;
    let key = format!("{}.{}", first_child, prop);
    let getter = if flat {
        match pm.get(&key)? {
            AbstractValue::Number(_) => quote! {{
                let _rml_cid = engine.get_nth_flat_child_str_id(#id_tok, (#idx_ts) as usize);
                engine.get_number_property_of_node(&_rml_cid, #prop, 0.0)
            }},
            AbstractValue::String(_) => quote! {{
                let _rml_cid = engine.get_nth_flat_child_str_id(#id_tok, (#idx_ts) as usize);
                engine.get_string_property_of_node(&_rml_cid, #prop, "".to_string())
            }},
            AbstractValue::Bool(_) => quote! {{
                let _rml_cid = engine.get_nth_flat_child_str_id(#id_tok, (#idx_ts) as usize);
                engine.get_bool_property_of_node(&_rml_cid, #prop, false)
            }},
            AbstractValue::Color(_) => quote! {{
                let _rml_cid = engine.get_nth_flat_child_str_id(#id_tok, (#idx_ts) as usize);
                engine.get_color_property_of_node(&_rml_cid, #prop, RED)
            }},
            _ => return None,
        }
    } else {
        match pm.get(&key)? {
            AbstractValue::Number(_) => quote! {{
                let _rml_cid = engine.get_nth_child_str_id(#id_tok, (#idx_ts) as usize);
                engine.get_number_property_of_node(&_rml_cid, #prop, 0.0)
            }},
            AbstractValue::String(_) => quote! {{
                let _rml_cid = engine.get_nth_child_str_id(#id_tok, (#idx_ts) as usize);
                engine.get_string_property_of_node(&_rml_cid, #prop, "".to_string())
            }},
            AbstractValue::Bool(_) => quote! {{
                let _rml_cid = engine.get_nth_child_str_id(#id_tok, (#idx_ts) as usize);
                engine.get_bool_property_of_node(&_rml_cid, #prop, false)
            }},
            AbstractValue::Color(_) => quote! {{
                let _rml_cid = engine.get_nth_child_str_id(#id_tok, (#idx_ts) as usize);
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
    keep: bool,
) -> Option<(TokenStream, usize)> {
    let setter = setter_method(keep);
    let id_tok = NodeId(node_id);
    let nth_fn: TokenStream = if flat {
        quote! { get_nth_flat_child_str_id }
    } else {
        quote! { get_nth_child_str_id }
    };

    match t.get(after)? {
        TokenTree::Punct(p) if p.as_char() == '=' && !matches!(t.get(after + 1), Some(TokenTree::Punct(p2)) if p2.as_char() == '>') => {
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
                    let _rml_cid = engine.#nth_fn(#id_tok, (#idx_ts) as usize);
                    engine.#setter(&_rml_cid, #prop, AbstractValue::Number(_rml_tmp));
                }},
                AbstractValue::String(_) => quote! {{
                    let _rml_tmp = (#val_ts).to_string();
                    let _rml_cid = engine.#nth_fn(#id_tok, (#idx_ts) as usize);
                    engine.#setter(&_rml_cid, #prop, AbstractValue::String(_rml_tmp));
                }},
                AbstractValue::Bool(_) => quote! {{
                    let _rml_tmp = #val_ts;
                    let _rml_cid = engine.#nth_fn(#id_tok, (#idx_ts) as usize);
                    engine.#setter(&_rml_cid, #prop, AbstractValue::Bool(_rml_tmp));
                }},
                AbstractValue::Color(_) => quote! {{
                    let _rml_tmp = #val_ts;
                    let _rml_cid = engine.#nth_fn(#id_tok, (#idx_ts) as usize);
                    engine.#setter(&_rml_cid, #prop, AbstractValue::Color(_rml_tmp));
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
                let op_ts = Punct::new(op, Spacing::Alone);
                let ts = match av {
                    AbstractValue::Number(_) => quote! {{
                        let _rml_cid = engine.#nth_fn(#id_tok, (#idx_ts) as usize);
                        engine.#setter(&_rml_cid, #prop, AbstractValue::Number(
                            engine.get_number_property_of_node(&_rml_cid, #prop, 0.0) #op_ts (#val_ts)
                        ));
                    }},
                    AbstractValue::String(_) if op == '+' => quote! {{
                        let _rml_cid = engine.#nth_fn(#id_tok, (#idx_ts) as usize);
                        engine.#setter(&_rml_cid, #prop, AbstractValue::String(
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
    keep: bool,
) -> Option<(TokenStream, usize)> {
    let av = pm.get(key)?;

    match t.get(after)? {
        TokenTree::Punct(p) if p.as_char() == '=' && !matches!(t.get(after + 1), Some(TokenTree::Punct(p2)) if p2.as_char() == '>') => {
            if matches!(t.get(after + 1), Some(TokenTree::Punct(p2)) if p2.as_char() == '=') {
                return None; // `==`
            }
            let (val_toks, val_len) = collect_until_semi(t, after + 1);
            let val_ts = transform_slice(
                &val_toks.into_iter().collect::<Vec<_>>(),
                this_id, parent_id, pm, nh,
            );
            Some((make_setter(node_id, prop, av, val_ts, keep), 1 + val_len + 1))
        }
        TokenTree::Punct(p) if matches!(p.as_char(), '+' | '-' | '*' | '/') => {
            if matches!(t.get(after + 1), Some(TokenTree::Punct(p2)) if p2.as_char() == '=') {
                let op = p.as_char();
                let (val_toks, val_len) = collect_until_semi(t, after + 2);
                let val_ts = transform_slice(
                    &val_toks.into_iter().collect::<Vec<_>>(),
                    this_id, parent_id, pm, nh,
                );
                Some((make_compound_setter(node_id, prop, av, op, val_ts, keep), 2 + val_len + 1))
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
    let id_tok = NodeId(node_id);
    match pm.get(key)? {
        AbstractValue::Number(_) => {
            Some(quote_spanned! { span => engine.get_number_property_of_node(#id_tok, #prop, 0.0) })
        }
        AbstractValue::String(_) => {
            Some(quote_spanned! { span => engine.get_string_property_of_node(#id_tok, #prop, "".to_string()) })
        }
        AbstractValue::Bool(_) => {
            Some(quote_spanned! { span => engine.get_bool_property_of_node(#id_tok, #prop, false) })
        }
        AbstractValue::Color(_) => {
            Some(quote_spanned! { span => engine.get_color_property_of_node(#id_tok, #prop, RED) })
        }
        _ => Some(quote_spanned! { span => }),
    }
}

/// The engine method an assignment calls: `assign_property_of_node` removes the binding of
/// the property (QML), `set_property_of_node` keeps it (assignments of component files).
fn setter_method(keep: bool) -> TokenStream {
    if keep {
        quote! { set_property_of_node }
    } else {
        quote! { assign_property_of_node }
    }
}

fn make_setter(node_id: &str, prop: &str, av: &AbstractValue, value: TokenStream, keep: bool) -> TokenStream {
    let setter = setter_method(keep);
    let id_tok = NodeId(node_id);
    match av {
        AbstractValue::Number(_) => quote! {{
            let _rml_tmp = #value;
            engine.#setter(#id_tok, #prop, AbstractValue::Number(_rml_tmp));
        }},
        AbstractValue::String(_) => quote! {{
            let _rml_tmp = (#value).to_string();
            engine.#setter(#id_tok, #prop, AbstractValue::String(_rml_tmp));
        }},
        AbstractValue::Bool(_) => quote! {{
            let _rml_tmp = #value;
            engine.#setter(#id_tok, #prop, AbstractValue::Bool(_rml_tmp));
        }},
        AbstractValue::Color(_) => quote! {{
            let _rml_tmp = #value;
            engine.#setter(#id_tok, #prop, AbstractValue::Color(_rml_tmp));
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
    keep: bool,
) -> TokenStream {
    let setter = setter_method(keep);
    let id_tok = NodeId(node_id);
    let op_ts = Punct::new(op, Spacing::Alone);
    match av {
        AbstractValue::Number(_) => quote! {
            engine.#setter(
                #id_tok, #prop,
                AbstractValue::Number(
                    engine.get_number_property_of_node(#id_tok, #prop, 0.0) #op_ts (#value)
                )
            );
        },
        AbstractValue::String(_) if op == '+' => quote! {
            engine.#setter(
                #id_tok, #prop,
                AbstractValue::String(format!("{}{}", engine.get_string_property_of_node(#id_tok, #prop, "".to_string()), #value))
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
// Node ids in the generated code
// ---------------------------------------------------------------------------

/// Placed before each node id literal of the generated code: the ids of the nodes of a
/// Repeater's delegate are made per item (`{id}_{index}`), and only these literals are
/// node ids (a string of the user's that happens to equal an id is not one).
const ID_MARKER: &str = "__rml_id";

/// A node id in the generated code: a marked string literal (see [`ID_MARKER`]).
pub struct NodeId<'a>(pub &'a str);

impl quote::ToTokens for NodeId<'_> {
    fn to_tokens(&self, tokens: &mut TokenStream) {
        tokens.extend([
            TokenTree::Ident(proc_macro2::Ident::new(ID_MARKER, Span::call_site())),
            TokenTree::Literal(proc_macro2::Literal::string(self.0)),
        ]);
    }
}

/// The node id marked at `i`, if any.
fn marked_id(tokens: &[TokenTree], i: usize) -> Option<String> {
    match (tokens.get(i), tokens.get(i + 1)) {
        (Some(TokenTree::Ident(m)), Some(TokenTree::Literal(lit))) if m == ID_MARKER => {
            syn::parse2::<syn::LitStr>(TokenTree::Literal(lit.clone()).into()).ok().map(|s| s.value())
        }
        _ => None,
    }
}

/// In the code of a Repeater's delegate, the ids `per_item` become the item's:
/// `format!("{id}_{}", new_id)`.
pub fn diversify_ids(ts: TokenStream, per_item: &[&str]) -> TokenStream {
    let tokens: Vec<TokenTree> = ts.into_iter().collect();
    let mut out: Vec<TokenTree> = Vec::with_capacity(tokens.len());
    let mut i = 0;
    while i < tokens.len() {
        if let Some(id) = marked_id(&tokens, i).filter(|id| per_item.contains(&id.as_str())) {
            let span = tokens[i + 1].span();
            let pattern = format!("{}_{{}}", id);
            let item_id = quote_spanned! { span => format!(#pattern, &*new_id) };
            // `"id".to_string()` → the String; `"id"` → a `&String`.
            let to_string = matches!(tokens.get(i + 2), Some(TokenTree::Punct(p)) if p.as_char() == '.')
                && matches!(tokens.get(i + 3), Some(TokenTree::Ident(m)) if m == "to_string")
                && matches!(tokens.get(i + 4), Some(TokenTree::Group(g)) if g.delimiter() == Delimiter::Parenthesis && g.stream().is_empty());
            if to_string {
                out.extend(item_id);
                i += 5;
            } else {
                out.extend(quote_spanned! { span => (&#item_id) });
                i += 2;
            }
            continue;
        }
        match &tokens[i] {
            TokenTree::Group(g) => {
                let mut group = Group::new(g.delimiter(), diversify_ids(g.stream(), per_item));
                group.set_span(g.span());
                out.push(TokenTree::Group(group));
            }
            other => out.push(other.clone()),
        }
        i += 1;
    }
    out.into_iter().collect()
}

/// The generated code with plain node id literals: the markers removed.
pub fn strip_id_markers(ts: TokenStream) -> TokenStream {
    let tokens: Vec<TokenTree> = ts.into_iter().collect();
    let mut out: Vec<TokenTree> = Vec::with_capacity(tokens.len());
    for (i, t) in tokens.iter().enumerate() {
        match t {
            // A marker is followed by its literal (a user's ident of that name is kept).
            TokenTree::Ident(m) if m == ID_MARKER && matches!(tokens.get(i + 1), Some(TokenTree::Literal(_))) => {}
            TokenTree::Group(g) => {
                let mut group = Group::new(g.delimiter(), strip_id_markers(g.stream()));
                group.set_span(g.span());
                out.push(TokenTree::Group(group));
            }
            other => out.push(other.clone()),
        }
    }
    out.into_iter().collect()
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
// engine-argument injector.  Walks the stream recursively and prepends `engine`
// (a `&mut RmlEngine` in every context of the generated code) to every direct
// call of a user-defined function that needs it.
// ---------------------------------------------------------------------------

pub fn inject_engine_calls_ts(ts: TokenStream, functions: &[String]) -> TokenStream {
    if functions.is_empty() {
        return ts;
    }
    let tokens: Vec<TokenTree> = ts.into_iter().collect();
    inject_in_slice(&tokens, functions)
}

fn inject_in_slice(tokens: &[TokenTree], functions: &[String]) -> TokenStream {
    let mut result: Vec<TokenTree> = Vec::new();
    let mut i = 0;

    while i < tokens.len() {
        // Function definitions: `fn ident (params)` — emit the header unchanged (the
        // name followed by its parameter list must not be taken for a call), then
        // process the body.
        if let TokenTree::Ident(kw) = &tokens[i] {
            if kw == "fn" {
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
                            let inner_toks: Vec<TokenTree> = g.stream().into_iter().collect();
                            let new_body = inject_in_slice(&inner_toks, functions);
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

        // Detect direct function call: `fn_name ( ... )` where fn_name is in functions.
        if let TokenTree::Ident(ident) = &tokens[i] {
            let name = ident.to_string();
            if functions.contains(&name) && !is_method_or_path_call(tokens, i) {
                if let Some(TokenTree::Group(args)) = tokens.get(i + 1) {
                    if args.delimiter() == Delimiter::Parenthesis {
                        let inner_toks: Vec<TokenTree> = args.stream().into_iter().collect();

                        if first_arg_is_engine(&inner_toks) {
                            // engine already injected — just recurse into existing args
                            let new_args = inject_in_slice(&inner_toks, functions);
                            result.push(tokens[i].clone());
                            result.push(TokenTree::Group(Group::new(Delimiter::Parenthesis, new_args)));
                        } else {
                            let arg_groups = split_comma_args(&inner_toks);
                            if arg_groups.is_empty() {
                                // No args: simple engine-only call
                                result.push(tokens[i].clone());
                                result.push(TokenTree::Group(Group::new(
                                    Delimiter::Parenthesis,
                                    quote! { engine },
                                )));
                            } else {
                                // Extract each arg to a temp let binding so nested
                                // engine borrows are sequential, not simultaneous.
                                let fn_tok = tokens[i].clone();
                                let mut preamble = TokenStream::new();
                                let mut tmp_names: Vec<proc_macro2::Ident> = Vec::new();
                                for (idx, arg_toks) in arg_groups.iter().enumerate() {
                                    let processed = inject_in_slice(arg_toks, functions);
                                    let tmp = format_ident!("_rml_arg_{}", idx);
                                    preamble.extend(quote! { let #tmp = #processed; });
                                    tmp_names.push(tmp);
                                }
                                let block_ts: TokenStream = quote! {
                                    { #preamble #fn_tok(engine, #(#tmp_names),*) }
                                };
                                result.extend(block_ts);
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
            let new_inner = inject_in_slice(&inner_toks, functions);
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

/// True when the identifier at `i` is a method (`list.clear(..)`) or a path segment
/// (`Vec::clear(..)`) rather than a direct call to an RML fn of the same name.
pub(crate) fn is_method_or_path_call(tokens: &[TokenTree], i: usize) -> bool {
    let punct = |k: usize| match tokens.get(k) {
        Some(TokenTree::Punct(p)) => Some((p.as_char(), p.spacing())),
        _ => None,
    };
    if i == 0 {
        return false;
    }
    match punct(i - 1) {
        // `x.name(` — but not the end of a range `a..name(`
        Some(('.', _)) => !(i >= 2 && matches!(punct(i - 2), Some(('.', Spacing::Joint)))),
        // `Type::name(` — but not `field: name(`
        Some((':', _)) => i >= 2 && matches!(punct(i - 2), Some((':', Spacing::Joint))),
        _ => false,
    }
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
        if let Some(group) = groups.last_mut() {
            group.push(tok.clone());
        }
    }
    groups.into_iter().filter(|g| !g.is_empty()).collect()
}

/// True when the call already passes `engine`: its first argument is `engine` or
/// `&mut engine`. An argument that only starts with it is not: `$.node.prop` becomes
/// `engine.get_…(…)`, and `f($.node.prop)` still needs `engine`.
fn first_arg_is_engine(tokens: &[TokenTree]) -> bool {
    let first = split_comma_args(tokens).into_iter().next().unwrap_or_default();
    let is = |tok: &TokenTree, name: &str| matches!(tok, TokenTree::Ident(i) if i == name);
    match first.as_slice() {
        [engine] => is(engine, "engine"),
        [TokenTree::Punct(amp), mutable, engine] => amp.as_char() == '&' && is(mutable, "mut") && is(engine, "engine"),
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn marked(src: &str) -> String {
        mark_keep_binding(src.parse().unwrap()).to_string()
    }

    #[test]
    fn marks_the_assignments_only() {
        for src in [
            "$.a.b = 1;",
            "$.a.b += 1;",
            "$.a.b -= $.c.d;",
            "$.a.childrens[0].b = 1;",
            "$.r.model.f = 1;",
            "{ if x { $.this.b *= 2.0 } }",
        ] {
            assert_eq!(marked(src).matches(KEEP_BINDING).count(), 1, "{src}");
        }
        for src in [
            "$.a.b == 1",
            "let x = $.a.b;",
            "$.a.b.clone()",
            "$.a.f(1)",
            "$.palette_color(\"x\", c)",
            "$.a.b <= 1",
            "$.a.b - 1",
            "$.a = 1",
        ] {
            assert!(!marked(src).contains(KEEP_BINDING), "{src}");
        }
    }

    #[test]
    fn the_arrow_of_a_match_arm_is_not_an_assignment() {
        let pm = HashMap::from([("a.b".to_string(), AbstractValue::Bool(false))]);
        let out = transform_dollar_tokens("match x { _ if !$.a.b => 1, _ if $.a.b == true => 2 }".parse().unwrap(), "", "", &pm, &[]).to_string();
        assert!(!out.contains("assign_property_of_node"), "{out}");
        assert_eq!(out.matches("get_bool_property_of_node").count(), 2, "{out}");
    }

    #[test]
    fn an_assignment_removes_the_binding_unless_marked() {
        let pm = HashMap::from([("a.b".to_string(), AbstractValue::Number(0.0))]);
        let out = |src: &str| transform_dollar_tokens(src.parse().unwrap(), "", "", &pm, &[]).to_string();
        assert!(out("$.a.b = 1.0;").contains("assign_property_of_node"));
        assert!(out("$.a.b += 1.0;").contains("assign_property_of_node"));
        let kept = out(&marked("$.a.b = 1.0; $.a.b += 1.0;"));
        assert_eq!(kept.matches("set_property_of_node").count(), 2, "{kept}");
        assert!(!kept.contains("assign_property_of_node") && !kept.contains(KEEP_BINDING), "{kept}");
        // Not resolvable yet (`$.this` before the per-node pass): the marker stays for later.
        assert!(out(&marked("$.this.b = 1.0;")).contains(KEEP_BINDING));
    }
}

#[cfg(test)]
mod id_tests {
    use super::*;

    fn squash(ts: TokenStream) -> String {
        ts.to_string().chars().filter(|c| !c.is_whitespace()).collect()
    }

    #[test]
    fn only_marked_ids_are_made_per_item() {
        let (row, other) = (NodeId("row"), NodeId("other"));
        let code = quote! {
            engine.add_node(#row.to_string());
            engine.get_number_property_of_node(#row, "x", 0.0);
            engine.get_number_property_of_node(#other, "x", 0.0);
            emit(engine, "row", "click");
        };
        let code = strip_id_markers(diversify_ids(code, &["row"]));
        assert_eq!(
            squash(code),
            squash(quote! {
                engine.add_node(format!("row_{}", &*new_id));
                engine.get_number_property_of_node((&format!("row_{}", &*new_id)), "x", 0.0);
                engine.get_number_property_of_node("other", "x", 0.0);
                emit(engine, "row", "click");
            })
        );
    }

    #[test]
    fn engine_is_passed_unless_the_call_passes_it() {
        let functions = ["f".to_string()];
        // A first argument starting with `engine`, what `$.node.prop` becomes.
        let call = quote! { f(engine.get_number_property_of_node("row", "row", 0.0)) };
        assert_eq!(
            squash(inject_engine_calls_ts(call, &functions)),
            squash(quote! {
                { let _rml_arg_0 = engine.get_number_property_of_node("row", "row", 0.0); f(engine, _rml_arg_0) }
            })
        );
        for call in [quote! { f(engine, 1.0) }, quote! { f(&mut engine, 1.0) }] {
            assert_eq!(squash(inject_engine_calls_ts(call.clone(), &functions)), squash(call));
        }
    }

    #[test]
    fn a_user_ident_named_like_the_marker_is_kept() {
        let code = quote! { let __rml_id = 1; f(__rml_id) };
        assert_eq!(squash(strip_id_markers(code.clone())), squash(code));
    }
}

#[cfg(test)]
mod model_tests {
    use super::*;

    fn squash(ts: TokenStream) -> String {
        ts.to_string().chars().filter(|c| !c.is_whitespace()).collect()
    }

    /// `src` resolved, with a model `tasks` shown by a view (roles `activity`, `done`) and
    /// a node `row`.
    fn out(src: &str) -> String {
        let pm = HashMap::from([
            ("__model.tasks.activity".to_string(), AbstractValue::String(String::new())),
            ("__model.tasks.done".to_string(), AbstractValue::Bool(false)),
            ("row.node_name".to_string(), AbstractValue::String(String::new())),
        ]);
        squash(transform_dollar_tokens(src.parse().unwrap(), "", "", &pm, &[]))
    }

    #[test]
    fn a_name_that_is_no_node_is_a_model() {
        let row = quote! {{
            let _rml_row = (r) as f64;
            if _rml_row >= 0.0 { _rml_row as usize } else { usize::MAX }
        }};
        assert_eq!(out("$.tasks.row_count()"), squash(quote! { engine.model_row_count("tasks") }));
        assert_eq!(
            out("$.tasks.remove(r)"),
            squash(quote! {{ let _rml_row = #row; engine.model_remove_row("tasks", _rml_row) }})
        );
        assert_eq!(
            out("$.tasks.notify(r)"),
            squash(quote! {{ let _rml_row = #row; engine.model_notify_cell("tasks", _rml_row, 0) }})
        );
        assert_eq!(
            out(r#"$.tasks.set(r, "activity", a)"#),
            squash(quote! {{
                let _rml_row = #row;
                let _rml_value = AbstractValue::from(a);
                engine.model_set_cell("tasks", _rml_row, 0, "activity", _rml_value)
            }})
        );
        // Pairs of a role and its value; a trailing comma is allowed.
        assert_eq!(
            out(r#"$.tasks.add("activity", a, "done", true,)"#),
            squash(quote! {{
                let _rml_roles = [("activity", AbstractValue::from(a)), ("done", AbstractValue::from(true))];
                engine.model_insert_row("tasks", &_rml_roles)
            }})
        );
    }

    #[test]
    fn get_reads_a_role_with_the_type_its_view_declares() {
        let get = |role: &str, value: TokenStream, default: TokenStream| {
            squash(quote! { match engine.model_get_cell("tasks", _rml_row, 0, #role) { #value => _rml_v, _ => #default } })
        };
        let text = out(r#"$.tasks.get(r, "activity")"#);
        assert!(text.contains(&get("activity", quote! { AbstractValue::String(_rml_v) }, quote! { String::new() })), "{text}");
        let done = out(r#"$.tasks.get(r, "done")"#);
        assert!(done.contains(&get("done", quote! { AbstractValue::Bool(_rml_v) }, quote! { false })), "{done}");
        // A role no view declares, or not written as a string: its type is unknown.
        for src in [r#"$.tasks.get(r, "tag")"#, "$.tasks.get(r, role)", r#"$.sessions.get(r, "activity")"#] {
            let error = out(src);
            assert!(error.starts_with("compile_error!") && error.contains("declares"), "{src}: {error}");
        }
    }

    #[test]
    fn a_wrong_call_says_how_to_write_it() {
        for (src, usage) in [
            (r#"$.tasks.add("activity")"#, r#"expected`$.tasks.add(\"role\",value,"#),
            (r#"$.tasks.remove(r, "activity")"#, "expected`$.tasks.remove(row)`"),
            (r#"$.tasks.notify("tasks", r, 0)"#, "expected`$.tasks.notify(row)`"),
            ("$.tasks.row_count(1)", "expected`$.tasks.row_count()`"),
        ] {
            let error = out(src);
            assert!(error.starts_with("compile_error!") && error.contains(usage), "{src}: {error}");
        }
    }

    #[test]
    fn a_node_is_not_a_model() {
        // `row` is a node: `$.row.add(1)` calls its function `add`, as before.
        let call = out("$.row.add(1)");
        assert_eq!(call, squash(quote! { row_add(engine, 1) }));
    }
}
