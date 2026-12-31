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
    // A path of nodes (`$.p.header.title.text`): the nodes it goes through, then what failed.
    let (owner, prop, more) = {
        let (mut owner, mut at) = (owner, 1);
        while let (Some(segment), true) = (path.get(at), at + 1 < path.len()) {
            match path_step(&owner, segment, path.get(at + 1).map(String::as_str), pm, nh) {
                Step::Node(next) => (owner, at) = (next, at + 1),
                _ => break,
            }
        }
        let prop = if at == 1 { prop } else { path[at].clone() };
        (owner, prop, at + 1 < path.len())
    };
    if more && !path[1..].iter().any(|s| s == "[..]" || s == "model" || s == "childrens" || s == "flat_childrens") {
        // `prop` is followed by more: a node of the path, misspelled. The nodes under
        // `owner`, by the id they were written with, and those of its component.
        let prefix = format!("{owner}_");
        let mut under = Vec::new();
        let mut level: Vec<&String> = children_of(&owner, nh).iter().collect();
        while !level.is_empty() {
            under.extend(level.iter().map(|c| local_name(c, pm)));
            level = level.iter().flat_map(|c| children_of(c, nh)).collect();
        }
        let nodes = nh.iter().filter_map(|(id, _)| id.strip_prefix(&prefix)).chain(under);
        let hint = crate::structs::closest_match(&prop, nodes).map(|c| format!(" — did you mean `{}`?", c)).unwrap_or_default();
        return format!(
            "`{}` has no property `{}`, and no node `{}` under it (in `{}`){}",
            local_name(&owner, pm), prop, prop, shown, hint
        );
    }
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

/// The id a node was written with: its id, or the one it had before it got another
/// because it is written in several branches (`p_status` → `status`, see `qualify_ids`).
/// The Repeater whose delegate `id` is in (the nearest), if any: `id` is then one node per item.
fn delegate_of<'a>(id: &str, pm: &'a HashMap<String, AbstractValue>) -> Option<&'a str> {
    match pm.get(&format!("__in_delegate.{id}")) {
        Some(AbstractValue::String(r)) => Some(r),
        _ => None,
    }
}

/// Whether `id` is under `ancestor`.
fn is_under(id: &str, ancestor: &str, nh: &[(String, Vec<String>)]) -> bool {
    let mut at = parent_of(id, nh);
    while let Some(p) = at {
        if p == ancestor {
            return true;
        }
        at = parent_of(p, nh);
    }
    false
}

/// `$.node…` written where `node`, a node of a delegate, is not one per item: outside the
/// delegate (nothing says which item). The error, if so.
fn outside_delegate(node: &str, this_id: &str, pm: &HashMap<String, AbstractValue>, nh: &[(String, Vec<String>)], span: Span) -> Option<TokenStream> {
    let repeater = delegate_of(node, pm)?;
    if this_id == node || is_under(this_id, repeater, nh) {
        return None;
    }
    let (name, rep) = (local_name(node, pm), local_name(repeater, pm));
    let msg = format!(
        "`{name}` is in the delegate of the Repeater `{rep}` (or of a ListView, a TableView): there is one per \
         item, and this code is outside it. Read an item with `$.{rep}.childrens[i].prop`, or the model \
         with `$.model_name.get(i, \"role\")`"
    );
    Some(quote_spanned! { span => compile_error!(#msg) })
}

fn local_name<'a>(id: &'a str, pm: &'a HashMap<String, AbstractValue>) -> &'a str {
    path_name(id, pm, true)
}

/// The name a path finds node `id` by: the id it was written with (`p_status` → `status`,
/// see `qualify_ids`); with `components`, the name of a node of a component instance in
/// its component too (`b1_icon` → `icon`).
fn path_name<'a>(id: &'a str, pm: &'a HashMap<String, AbstractValue>, components: bool) -> &'a str {
    match pm.get(&format!("__local.{id}")) {
        Some(AbstractValue::String(local)) => local,
        _ => match pm.get(&format!("__clocal.{id}")) {
            Some(AbstractValue::String(local)) if components => local,
            _ => id,
        },
    }
}

fn children_of<'a>(id: &str, nh: &'a [(String, Vec<String>)]) -> &'a [String] {
    nh.iter().find(|(node, _)| node == id).map_or(&[], |(_, children)| children.as_slice())
}

fn parent_of<'a>(id: &str, nh: &'a [(String, Vec<String>)]) -> Option<&'a str> {
    nh.iter().find(|(_, children)| children.iter().any(|c| c == id)).map(|(node, _)| node.as_str())
}

/// The nodes under `id` named `name` (see `path_name`), at any depth, but not those under
/// one of them: `a { Column { b } Row { Column { b } } }` gives both `b`, `a { b { b } }` the
/// outer one. More than one is ambiguous.
fn descendants_named(id: &str, name: &str, components: bool, pm: &HashMap<String, AbstractValue>, nh: &[(String, Vec<String>)]) -> Vec<String> {
    let mut found = Vec::new();
    let mut stack: Vec<&String> = children_of(id, nh).iter().rev().collect();
    while let Some(node) = stack.pop() {
        if path_name(node, pm, components) == name {
            found.push(node.clone());
        } else {
            stack.extend(children_of(node, nh).iter().rev());
        }
    }
    found
}

/// One step of a path of nodes, from node `from` to its part `segment`.
enum Step {
    Node(String),
    /// Several nodes, under the node given.
    Ambiguous(String, Vec<String>),
    /// A step that names nothing: the message.
    Invalid(String),
    None,
}

/// `segment` after node `from` in a path: a property of `from` comes first; then the node
/// under `from` named `segment`, written so or so named in its component (an error when
/// there are two, see `descendants_named`); then the node `{from}_{segment}` under `from`.
/// `next`: the segment after `segment`, if any.
fn path_step(from: &str, segment: &str, next: Option<&str>, pm: &HashMap<String, AbstractValue>, nh: &[(String, Vec<String>)]) -> Step {
    // `parent` goes up one node; `this` stays (`$.this` is the node the code is written in).
    match segment {
        "parent" => {
            return match parent_of(from, nh) {
                Some(parent) => Step::Node(parent.to_string()),
                None => Step::Invalid(format!("`{}` has no parent: it is the root", local_name(from, pm))),
            }
        }
        "this" => return Step::Invalid("`this` only starts a path: `$.this.…`".to_string()),
        _ => {}
    }
    if matches!(segment, "model" | "childrens" | "flat_childrens") {
        return Step::None;
    }
    let node = || {
        match descendants_named(from, segment, true, pm, nh).as_slice() {
            [] => {}
            [one] => return Step::Node(one.clone()),
            many => return Step::Ambiguous(from.to_string(), many.to_vec()),
        }
        let joined = format!("{from}_{segment}");
        let mut above = parent_of(&joined, nh);
        while let Some(node) = above {
            if node == from {
                return Step::Node(joined);
            }
            above = parent_of(node, nh);
        }
        Step::None
    };
    // A property of the same name as the node: the property (`$.b1.color.r`, a field of the
    // color), unless what follows is a property or a node of the node, not of the value
    // (`$.b1.icon.size`: the node `icon` of a Button, which has a property `icon` too).
    if pm.contains_key(&format!("{from}.{segment}")) {
        let of_node = |n: &str, next: &str| pm.contains_key(&format!("{n}.{next}")) || descendants_named(n, next, true, pm, nh).len() == 1;
        return match (node(), next) {
            (Step::Node(n), Some(next)) if of_node(&n, next) => Step::Node(n),
            // Several nodes of that name, and what follows is of one of them.
            (Step::Ambiguous(under, many), Some(next)) if many.iter().any(|n| of_node(n, next)) => Step::Ambiguous(under, many),
            _ => Step::None,
        };
    }
    node()
}

/// The node `name` stands for in code written in node `scope` ("" for the root), when no
/// node has that id but nodes were written with it in several branches: the one in `scope`
/// or under it, else under its parent, and so on; two at the same step are ambiguous.
fn nearest_named(name: &str, scope: &str, pm: &HashMap<String, AbstractValue>, nh: &[(String, Vec<String>)]) -> Step {
    let root = nh.last().map(|(id, _)| id.as_str()).unwrap_or("");
    let mut at = if scope.is_empty() || !is_node(scope, pm, nh) { root } else { scope };
    loop {
        if path_name(at, pm, false) == name && at != name {
            return Step::Node(at.to_string());
        }
        // Not into the component instances: `$.icon` alone is no node of a Button.
        match descendants_named(at, name, false, pm, nh).as_slice() {
            [] => {}
            [one] => return Step::Node(one.clone()),
            many => return Step::Ambiguous(at.to_string(), many.to_vec()),
        }
        match parent_of(at, nh) {
            Some(parent) => at = parent,
            None => return Step::None,
        }
    }
}

fn ambiguous_error(what: &str, under: &str, nodes: &[String], pm: &HashMap<String, AbstractValue>, nh: &[(String, Vec<String>)], span: Span) -> syn::Error {
    // A way to name each one: through its nearest ancestor with an id written in the file
    // (not `generated_id_N`), below `under` where they were found; else by its own id, unless
    // it got another one (`a_b_2`, see `qualify_ids`).
    let way = |n: &str| {
        let mut at = parent_of(n, nh);
        while let Some(p) = at.filter(|p| p.starts_with("generated_id_")) {
            at = parent_of(p, nh);
        }
        match at {
            Some(a) if a != under => Some(format!("`$.{}.{}`", local_name(a, pm), local_name(n, pm))),
            _ if !pm.contains_key(&format!("__local.{n}")) => Some(format!("`$.{n}`")),
            _ => None,
        }
    };
    let ways: Vec<Option<String>> = nodes.iter().map(|n| way(n)).collect();
    let distinct = ways.iter().flatten().collect::<std::collections::HashSet<_>>().len() == nodes.len();
    let name = local_name(&nodes[0], pm);
    let msg = if distinct {
        let ways: Vec<String> = ways.into_iter().flatten().collect();
        format!("`{what}` names several nodes: write the path of the one you mean ({})", ways.join(", "))
    } else {
        format!(
            "`{what}` names several nodes `{name}`, which no path tells apart: give an id to a node \
             between each one and the start of the path (the Column, Row… around it), then write \
             `$.that_id.{name}`"
        )
    };
    syn::Error::new(span, msg)
}

/// A path of nodes at `i`, `node` being its first segment (`this` and `parent` resolved):
/// `$.p.status.value` (`status` the nearest node under `p` written with that id), `$.status`
/// written in several branches (the nearest one to the code, written in node `scope`),
/// `$.list.vsb.value` (the node `root_vsb` of the component `list` is an instance of). The
/// tokens with the path made one node id (`$.p_status.value`), and the number of tokens
/// they no longer have; None without a path; an error for a path that names several nodes.
fn fold_node_path(
    t: &[TokenTree],
    i: usize,
    node: &str,
    scope: &str,
    pm: &HashMap<String, AbstractValue>,
    nh: &[(String, Vec<String>)],
) -> Option<Result<(Vec<TokenTree>, usize), syn::Error>> {
    if node.is_empty() {
        return None;
    }
    let span = t[i].span();
    let mut joined = node.to_string();
    let mut changed = false;
    if !is_node(node, pm, nh) {
        match nearest_named(node, scope, pm, nh) {
            Step::Node(found) => (joined, changed) = (found, true),
            Step::Ambiguous(under, many) => return Some(Err(ambiguous_error(node, &under, &many, pm, nh, span))),
            Step::Invalid(msg) => return Some(Err(syn::Error::new(span, msg))),
            Step::None => return None,
        }
    }
    let mut j = i + 3;
    while let (Some(()), Some(segment), Some(())) = (
        t.get(j).and_then(|tt| is_punct(tt, '.')),
        t.get(j + 1).and_then(as_ident),
        t.get(j + 2).and_then(|tt| is_punct(tt, '.')),
    ) {
        let next = t.get(j + 3).and_then(as_ident);
        match path_step(&joined, &segment, next.as_deref(), pm, nh) {
            Step::Node(next) => (joined, j) = (next, j + 2),
            Step::Ambiguous(under, many) => return Some(Err(ambiguous_error(&format!("{}.{segment}", local_name(&joined, pm)), &under, &many, pm, nh, span))),
            Step::Invalid(msg) => return Some(Err(syn::Error::new(span, msg))),
            Step::None => break,
        }
    }
    (changed || j > i + 3).then(|| {
        let mut folded = vec![t[i].clone(), t[i + 1].clone(), TokenTree::Ident(proc_macro2::Ident::new(&joined, t[i + 2].span()))];
        folded.extend_from_slice(&t[j..]);
        Ok((folded, j - (i + 3)))
    })
}

/// The number of tokens of `$.a.b.c` at `i` (a path of identifiers), for an error that
/// replaces all of it.
fn dollar_path_len(t: &[TokenTree], i: usize) -> usize {
    let mut j = i + 3;
    while t.get(j).and_then(|tt| is_punct(tt, '.')).is_some() && t.get(j + 1).and_then(as_ident).is_some() {
        j += 2;
    }
    j - i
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

    // --- palette helpers: $.palette_color("name", fallback) / $.palette_number(...) / $.palette_string(...) / $.palette_bool(...) ---
    // These 4-token patterns ($  .  fn_name  (args)) bypass the normal $.node.prop flow.
    if matches!(raw_node.as_str(), "palette_color" | "palette_number" | "palette_string" | "palette_bool") {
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

    // --- a path of nodes: `$.list.vsb.value` is `$.list_vsb.value` (see `fold_node_path`).
    match fold_node_path(t, i, &node_id, this_id, pm, nh) {
        Some(Ok((folded, skipped))) => {
            let (ts, consumed) = try_dollar(&folded, 0, this_id, parent_id, pm, nh, keep)?;
            return Some((ts, consumed + skipped));
        }
        Some(Err(e)) => return Some((e.to_compile_error(), dollar_path_len(t, i))),
        None => {}
    }

    is_punct(t.get(i + 3)?, '.')?;
    let prop = as_ident(t.get(i + 4)?)?;

    // --- the row a ProxyModel tests: only in its `filter` and `sort` ---
    if prop == "model" && pm.contains_key(&format!("__proxy.{node_id}")) {
        let view = local_name(&node_id, pm);
        let msg = format!(
            "`$.{view}.model.role` is the row the ProxyModel `{view}` tests, in its `filter` and its `sort`: \
             elsewhere, read its rows with `$.{view}.get(i, \"role\")`"
        );
        return Some((quote_spanned! { dollar_span => compile_error!(#msg) }, dollar_path_len(t, i)));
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
            // The role of the item the code is in: outside the delegate, no item says which.
            let is_role = pm.contains_key(&format!("{template_root}.{field}"));
            if let Some(repeater) = delegate_of(template_root, pm).filter(|_| is_role) {
                if this_id != template_root && !is_under(this_id, repeater, nh) {
                    let view = local_name(&node_id, pm);
                    // The items of a Repeater are its children; a ListView recycles them.
                    let or_item = if repeater == node_id {
                        format!(", or what item i shows with `$.{view}.childrens[i].{field}`")
                    } else {
                        String::new()
                    };
                    let msg = format!(
                        "`$.{view}.model.{field}` is the role of the item the code is in, and this code is outside \
                         the delegate of `{view}`: read a row of the model with `$.model_name.get(i, \"{field}\")`{or_item}"
                    );
                    return Some((quote_spanned! { dollar_span => compile_error!(#msg) }, 7));
                }
            }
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
    if let Some(error) = outside_delegate(&node_id, this_id, pm, nh, dollar_span) {
        return Some((error, dollar_path_len(t, i)));
    }

    // --- a shared model: $.model.lock::<M>(), $.model.replace(m) ---
    if matches!(prop.as_str(), "lock" | "replace") && !is_node(&node_id, pm, nh) {
        let mut at = i + 5;
        let mut turbofish = TokenStream::new();
        while prop == "lock" && at < t.len() && !matches!(&t[at], TokenTree::Group(g) if g.delimiter() == Delimiter::Parenthesis) {
            turbofish.extend([t[at].clone()]);
            at += 1;
        }
        if let Some(TokenTree::Group(args)) = t.get(at) {
            let raw: Vec<TokenTree> = args.stream().into_iter().collect();
            let args: Vec<TokenStream> =
                split_comma_args(&raw).iter().map(|arg| transform_slice(arg, this_id, parent_id, pm, nh)).collect();
            let receiver = quote! { engine.shared_model(#node_id) };
            let code = match shared_model_call(receiver, &node_id, &prop, turbofish, &args, pm, dollar_span) {
                Some(Ok(code)) => code,
                Some(Err(e)) => e.to_compile_error(),
                None => return None,
            };
            return Some((code, at + 1 - i));
        }
    }

    // --- a model: $.model.add(…), get, set, notify, remove, row_count ---
    // `model` names a table model (`engine.attach_table_model`) when no node has that id.
    if let Some(TokenTree::Group(args)) = t.get(i + 5) {
        let proxy = pm.contains_key(&format!("__proxy.{node_id}"));
        if args.delimiter() == Delimiter::Parenthesis
            && (MODEL_METHODS.contains(&prop.as_str()) || proxy && matches!(prop.as_str(), "source_row" | "row_of"))
            && (proxy || !is_node(&node_id, pm, nh))
        {
            let raw: Vec<TokenTree> = args.stream().into_iter().collect();
            let args: Vec<TokenStream> =
                split_comma_args(&raw).iter().map(|arg| transform_slice(arg, this_id, parent_id, pm, nh)).collect();
            // In parentheses: a block first in a statement would end it (`{ $.m.row_count() > 0 }`).
            let call = model_call(&node_id, &prop, &args, pm, dollar_span);
            return Some((quote! { (#call) }, 6));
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

    // --- signal: $.node.signal() emits it ---
    if pm.contains_key(&format!("__signal.{node_id}.{prop}")) {
        if let Some(TokenTree::Group(args)) = t.get(i + 5) {
            if args.delimiter() == Delimiter::Parenthesis && args.stream().is_empty() {
                return Some((quote_spanned! { dollar_span => emit(engine, #id_tok, #prop) }, 6));
            }
        }
    }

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
                // Global (main-file) function: call by simple name, through the root of the
                // input, where it is declared: `$.other.helper()` would hide that `other`
                // plays no part.
                if let Some(AbstractValue::String(owner)) = pm.get(&format!("__fn_node.{prop}")) {
                    if *owner != node_id && owner != local_name(&node_id, pm) {
                        let msg = format!(
                            "`{prop}` is not a fn of `{}`: it is written in `{owner}`, call it `$.{owner}.{prop}(…)` or `{prop}(…)`",
                            local_name(&node_id, pm),
                        );
                        return Some((quote_spanned! { dollar_span => compile_error!(#msg) }, 6));
                    }
                }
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
                // A component in a delegate: its functions take the id of the item (`new_id`,
                // in the code of the delegate), to act on the nodes of that item.
                let ts = if is_own && delegate_of(&node_id, pm).is_some() {
                    if transformed_args.is_empty() {
                        quote! { #fn_name_ident(engine, &new_id) }
                    } else {
                        quote! { #fn_name_ident(engine, &new_id, #transformed_args) }
                    }
                } else if needs_engine {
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
        ("row_count", []) => quote! {{ engine.model_track(#model); engine.model_row_count(#model) }},
        // The row of its source a row of a proxy shows: -1 for none.
        ("source_row", [r]) => {
            let r = row(r);
            quote! {{
                let _rml_row = #r;
                engine.model_track(#model);
                engine.proxy_source_row(#model, _rml_row).map_or(-1.0, |r| r as f32)
            }}
        }
        // The row of a proxy that shows a row of its source: -1 for none.
        ("row_of", [r]) => {
            let r = row(r);
            quote! {{
                let _rml_row = #r;
                engine.model_track(#model);
                engine.proxy_row_of(#model, _rml_row).map_or(-1.0, |r| r as f32)
            }}
        }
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
                engine.model_track(#model);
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
                "source_row" => "source_row(row)",
                "row_of" => "row_of(source_row)",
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
                    let _rml_tmp = ::rml_core::IntoNumber::into_number(#val_ts);
                    let _rml_cid = engine.#nth_fn(#id_tok, (#idx_ts) as usize);
                    engine.#setter(&_rml_cid, #prop, AbstractValue::Number(_rml_tmp));
                }},
                AbstractValue::String(_) => quote! {{
                    let _rml_tmp = ::rml_core::IntoText::into_text(#val_ts);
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
                            engine.get_number_property_of_node(&_rml_cid, #prop, 0.0) #op_ts ::rml_core::IntoNumber::into_number(#val_ts)
                        ));
                    }},
                    AbstractValue::String(_) if op == '+' => quote! {{
                        let _rml_cid = engine.#nth_fn(#id_tok, (#idx_ts) as usize);
                        engine.#setter(&_rml_cid, #prop, AbstractValue::String(
                            engine.get_string_property_of_node(&_rml_cid, #prop, "".to_string()) + &::rml_core::IntoText::into_text(#val_ts)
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
            let _rml_tmp = ::rml_core::IntoNumber::into_number(#value);
            engine.#setter(#id_tok, #prop, AbstractValue::Number(_rml_tmp));
        }},
        AbstractValue::String(_) => quote! {{
            let _rml_tmp = ::rml_core::IntoText::into_text(#value);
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
                    engine.get_number_property_of_node(#id_tok, #prop, 0.0) #op_ts ::rml_core::IntoNumber::into_number(#value)
                )
            );
        },
        AbstractValue::String(_) if op == '+' => quote! {
            engine.#setter(
                #id_tok, #prop,
                AbstractValue::String(engine.get_string_property_of_node(#id_tok, #prop, "".to_string()) + &::rml_core::IntoText::into_text(#value))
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
// The `run` block of a ThreadRunner
// ---------------------------------------------------------------------------

/// The variable holding the shared value of `$.node.prop` in a thread.
pub fn shared_var(node: &str, prop: &str) -> proc_macro2::Ident {
    format_ident!("__rml_shared_{}_{}", node, prop)
}

/// The Rust type of a `mutex` property, for its guard and its reads.
fn shared_type(av: &AbstractValue) -> TokenStream {
    match av {
        AbstractValue::Number(_) => quote! { f32 },
        AbstractValue::Bool(_) => quote! { bool },
        AbstractValue::Color(_) => quote! { Color },
        _ => quote! { String },
    }
}

/// The value of a `mutex` property from the code assigned to it.
fn shared_value(av: &AbstractValue, value: TokenStream) -> TokenStream {
    match av {
        AbstractValue::Number(_) => quote! { AbstractValue::Number(::rml_core::IntoNumber::into_number(#value)) },
        AbstractValue::Bool(_) => quote! { AbstractValue::Bool(#value) },
        AbstractValue::Color(_) => quote! { AbstractValue::Color(#value) },
        _ => quote! { AbstractValue::String(::rml_core::IntoText::into_text(#value)) },
    }
}

/// The `run` block of ThreadRunner `this_id`, for a thread: neither `engine` nor the
/// properties of the engine there. `$.node.prop` of a `mutex` property reads and writes its
/// shared value (`$.node.prop.lock()` takes its lock), `$.node.signal()` emits a signal,
/// `$.this.cancelled()`, `wait()` and `wait_timeout(ms)` ask the job. Returns the code and
/// the `mutex` properties it uses, as `(node, prop)`: their shared values are taken by
/// `start()` and moved into the thread.
pub fn transform_thread_tokens(
    input: TokenStream,
    this_id: &str,
    parent_id: &str,
    pm: &HashMap<String, AbstractValue>,
    nh: &[(String, Vec<String>)],
) -> syn::Result<ThreadCode> {
    let tokens: Vec<TokenTree> = input.into_iter().collect();
    let (mut used, mut models) = (Vec::new(), Vec::new());
    let code = thread_slice(&tokens, this_id, parent_id, pm, nh, &mut used, &mut models)?;
    Ok(ThreadCode { code, props: used, models })
}

/// The code of a `run` block, the `mutex` properties it uses, as `(node, prop)`, and the
/// shared models.
pub struct ThreadCode {
    pub code: TokenStream,
    pub props: Vec<(String, String)>,
    pub models: Vec<String>,
}

fn thread_slice(
    t: &[TokenTree],
    this_id: &str,
    parent_id: &str,
    pm: &HashMap<String, AbstractValue>,
    nh: &[(String, Vec<String>)],
    used: &mut Vec<(String, String)>,
    models: &mut Vec<String>,
) -> syn::Result<TokenStream> {
    let mut out = TokenStream::new();
    let mut i = 0;
    while i < t.len() {
        match &t[i] {
            TokenTree::Ident(ident) if ident == "engine" => {
                let msg = format!(
                    "`engine` in `run`: the code of the ThreadRunner '{this_id}' runs in another thread, without the \
                     engine; it reads and writes `mutex` properties (`$.node.prop`) and emits signals (`$.node.signal()`)"
                );
                return Err(syn::Error::new(ident.span(), msg));
            }
            // A function of the `rml!` input that uses the engine: not in a thread.
            TokenTree::Ident(ident)
                if matches!(pm.get(&format!("__fn.{ident}")), Some(AbstractValue::Bool(true)))
                    && matches!(t.get(i + 1), Some(TokenTree::Group(g)) if g.delimiter() == Delimiter::Parenthesis)
                    && !is_method_or_path_call(t, i) =>
            {
                let msg = format!(
                    "`{ident}()` in `run`: this RML function uses the engine (`$` or `engine`), which the code of the \
                     ThreadRunner '{this_id}' doesn't have: it runs in another thread. Call it from a handler \
                     (`on_<signal>` emitted by the thread), or make it a plain Rust function"
                );
                return Err(syn::Error::new(ident.span(), msg));
            }
            TokenTree::Group(g) => {
                let inner: Vec<TokenTree> = g.stream().into_iter().collect();
                let mut group = Group::new(g.delimiter(), thread_slice(&inner, this_id, parent_id, pm, nh, used, models)?);
                group.set_span(g.span());
                out.extend([TokenTree::Group(group)]);
                i += 1;
            }
            // An assignment of a component file is marked to keep its binding: no binding in
            // a thread, the mark is dropped.
            TokenTree::Punct(p) if p.as_char() == '$' && is_keep_marker(t.get(i + 1)) => {
                let unmarked: Vec<TokenTree> =
                    std::iter::once(t[i].clone()).chain(t[i + 2..].iter().cloned()).collect();
                let (code, consumed) = thread_dollar(&unmarked, 0, this_id, parent_id, pm, nh, used, models)?;
                out.extend(code);
                i += consumed + 1;
            }
            TokenTree::Punct(p) if p.as_char() == '$' && matches!(t.get(i + 1), Some(tt) if is_punct(tt, '.').is_some()) => {
                let (code, consumed) = thread_dollar(t, i, this_id, parent_id, pm, nh, used, models)?;
                out.extend(code);
                i += consumed;
            }
            other => {
                out.extend([other.clone()]);
                i += 1;
            }
        }
    }
    Ok(out)
}

/// `$.node.prop…` at `i` in `run`: the code and the number of tokens it replaces.
fn thread_dollar(
    t: &[TokenTree],
    i: usize,
    this_id: &str,
    parent_id: &str,
    pm: &HashMap<String, AbstractValue>,
    nh: &[(String, Vec<String>)],
    used: &mut Vec<(String, String)>,
    models: &mut Vec<String>,
) -> syn::Result<(TokenStream, usize)> {
    let span = t[i].span();
    let path_error = || syn::Error::new(span, "expected `$.node.property` in `run`");
    let raw_node = t.get(i + 2).and_then(as_ident).ok_or_else(path_error)?;
    let node = match raw_node.as_str() {
        "this" => this_id.to_string(),
        "parent" => parent_id.to_string(),
        other => other.to_string(),
    };
    if let Some(folded) = fold_node_path(t, i, &node, this_id, pm, nh) {
        let (folded, skipped) = folded?;
        let (code, consumed) = thread_dollar(&folded, 0, this_id, parent_id, pm, nh, used, models)?;
        return Ok((code, consumed + skipped));
    }
    t.get(i + 3).and_then(|tt| is_punct(tt, '.')).ok_or_else(path_error)?;
    let prop = t.get(i + 4).and_then(as_ident).ok_or_else(path_error)?;
    let call_args = |at: usize| match t.get(at) {
        Some(TokenTree::Group(g)) if g.delimiter() == Delimiter::Parenthesis => Some(g.stream()),
        _ => None,
    };

    if prop == "id" {
        let id = NodeId(&node);
        return Ok((quote! { #id }, 5));
    }
    // The job of the ThreadRunner.
    if node == this_id && matches!(prop.as_str(), "cancelled" | "wait" | "wait_timeout") {
        if let Some(args) = call_args(i + 5) {
            let args: Vec<TokenTree> = args.into_iter().collect();
            let args = thread_slice(&args, this_id, parent_id, pm, nh, used, models)?;
            let method = proc_macro2::Ident::new(&prop, span);
            return Ok((quote_spanned! { span => __rml_job.#method(#args) }, 6));
        }
    }
    // A shared model: `$.model.add(…)`, `get`, `set`, `remove`, `notify`, `row_count`,
    // `lock::<M>()`, `replace(m)`.
    if !is_node(&node, pm, nh) {
        let mut at = i + 5;
        let mut turbofish = TokenStream::new();
        while at < t.len() && !matches!(&t[at], TokenTree::Group(g) if g.delimiter() == Delimiter::Parenthesis) {
            if prop != "lock" {
                break;
            }
            turbofish.extend([t[at].clone()]);
            at += 1;
        }
        if let Some(args) = call_args(at) {
            let raw: Vec<TokenTree> = args.into_iter().collect();
            let mut resolved = Vec::new();
            for arg in split_comma_args(&raw) {
                resolved.push(thread_slice(&arg, this_id, parent_id, pm, nh, used, models)?);
            }
            if !models.contains(&node) {
                models.push(node.clone());
            }
            let receiver = shared_model_var(&node);
            let code = shared_model_call(quote! { #receiver }, &node, &prop, turbofish, &resolved, pm, span)
                .ok_or_else(|| {
                    syn::Error::new(
                        span,
                        format!(
                            "`$.{node}.{prop}(…)` in `run`: '{node}' is no node, so a shared model \
                             (`engine.attach_shared_model`), whose methods are `add(\"role\", value, …)`, \
                             `get(row, \"role\")`, `set(row, \"role\", value)`, `remove(row)`, `notify(row)`, \
                             `row_count()`, `lock::<Model>()` and `replace(model)`"
                        ),
                    )
                })??;
            return Ok((code, at + 1 - i));
        }
    }
    // A signal, emitted on the thread of the interface.
    if pm.contains_key(&format!("__signal.{node}.{prop}")) && call_args(i + 5).is_some_and(|a| a.is_empty()) {
        let node_tok = NodeId(&node);
        return Ok((quote_spanned! { span => __rml_job.signal(#node_tok, #prop) }, 6));
    }
    let key = format!("{node}.{prop}");
    let av = match pm.get(&key) {
        Some(av) if pm.contains_key(&format!("__mutex.{key}")) => av.clone(),
        _ => {
            let what = if pm.contains_key(&key) {
                format!("`{prop}` of '{node}' is not a `mutex` property: declare it `mutex <type> {prop}` to share it with threads")
            } else {
                format!("'{node}' has no `mutex` property `{prop}`")
            };
            let msg = format!(
                "`$.{raw_node}.{prop}` in `run`: {what}. The code of the ThreadRunner '{this_id}' runs in another \
                 thread: it reads and writes `mutex` properties, emits signals (`$.node.signal()`) and asks \
                 `$.{this_id}.cancelled()`, `wait()`, `wait_timeout(ms)`"
            );
            return Err(syn::Error::new(span, msg));
        }
    };
    if !used.contains(&(node.clone(), prop.clone())) {
        used.push((node.clone(), prop.clone()));
    }
    let var = shared_var(&node, &prop);
    let ty = shared_type(&av);

    // `$.node.prop.lock()`: the guard.
    if t.get(i + 5).is_some_and(|tt| is_punct(tt, '.').is_some())
        && t.get(i + 6).and_then(as_ident).as_deref() == Some("lock")
        && call_args(i + 7).is_some_and(|a| a.is_empty())
    {
        return Ok((quote_spanned! { span => #var.lock::<#ty>() }, 8));
    }

    let after = i + 5;
    let is = |at: usize, c: char| t.get(at).is_some_and(|tt| is_punct(tt, c).is_some());
    // `$.node.prop = value;`
    if is(after, '=') && !is(after + 1, '=') && !is(after + 1, '>') {
        let (value, len) = collect_until_semi(t, after + 1);
        let value = thread_slice(&value, this_id, parent_id, pm, nh, used, models)?;
        let semi = usize::from(is(after + 1 + len, ';'));
        let value = shared_value(&av, value);
        return Ok((quote_spanned! { span => #var.set(#value); }, 5 + 1 + len + semi));
    }
    // `$.node.prop += value;`…
    if let Some(TokenTree::Punct(op)) = t.get(after) {
        if matches!(op.as_char(), '+' | '-' | '*' | '/') && is(after + 1, '=') {
            let (value, len) = collect_until_semi(t, after + 2);
            let value = thread_slice(&value, this_id, parent_id, pm, nh, used, models)?;
            let semi = usize::from(is(after + 2 + len, ';'));
            let op = Punct::new(op.as_char(), Spacing::Alone);
            let update = match av {
                AbstractValue::Number(_) => quote! { #var.update::<f32>(|__v| __v #op ::rml_core::IntoNumber::into_number(#value)); },
                AbstractValue::String(_) if op.as_char() == '+' => {
                    quote! { #var.update::<String>(|__v| __v + &::rml_core::IntoText::into_text(#value)); }
                }
                _ => return Err(syn::Error::new(span, format!("`{}=` on `$.{raw_node}.{prop}`: not for this type", op.as_char()))),
            };
            return Ok((update, 5 + 2 + len + semi));
        }
    }
    // A read.
    Ok((quote_spanned! { span => #var.get_as::<#ty>() }, 5))
}

/// The `filter` or the `sort` of ProxyModel `id`, whose source is `source`: each
/// `$.id.model.role` (or `$.this.model.role`) reads role `role` of the row being tested,
/// `__rml_proxy_row`, with the type `model.role: type` gives it on the ProxyModel.
pub fn proxy_rows(ts: TokenStream, id: &str, source: &str, pm: &HashMap<String, AbstractValue>) -> TokenStream {
    let t: Vec<TokenTree> = ts.into_iter().collect();
    let names = [id, local_name(id, pm), "this"];
    let mut out = TokenStream::new();
    let mut i = 0;
    while i < t.len() {
        let role_read = (|| {
            is_punct(&t[i], '$')?;
            is_punct(t.get(i + 1)?, '.')?;
            let node = as_ident(t.get(i + 2)?)?;
            is_punct(t.get(i + 3)?, '.')?;
            (as_ident(t.get(i + 4)?)? == "model" && names.contains(&node.as_str())).then_some(())?;
            is_punct(t.get(i + 5)?, '.')?;
            as_ident(t.get(i + 6)?)
        })();
        if let Some(role) = role_read {
            let span = t[i].span();
            let read = match pm.get(&format!("__proxy_role.{id}.{role}")) {
                // The row of the source, unless a role has this name.
                None if role == "index" => quote_spanned! { span => (__rml_proxy_row as f32) },
                Some(value) => {
                    let (pattern, default) = typed_read(value);
                    quote_spanned! { span =>
                        (match engine.model_get_cell(#source, __rml_proxy_row, 0, #role) { #pattern => _rml_v, _ => #default })
                    }
                }
                None => {
                    let msg = format!(
                        "`$.{}.model.{role}`: the ProxyModel `{}` declares the roles it reads, with their type: `model.{role}: string`",
                        names[1], names[1]
                    );
                    quote_spanned! { span => compile_error!(#msg) }
                }
            };
            out.extend(read);
            i += 7;
            continue;
        }
        match &t[i] {
            TokenTree::Group(g) => {
                let mut group = Group::new(g.delimiter(), proxy_rows(g.stream(), id, source, pm));
                group.set_span(g.span());
                out.extend([TokenTree::Group(group)]);
            }
            other => out.extend([other.clone()]),
        }
        i += 1;
    }
    out
}

/// The pattern that takes a value of the type of `value` (`_rml_v`), and the default.
fn typed_read(value: &AbstractValue) -> (TokenStream, TokenStream) {
    match value {
        AbstractValue::Number(_) => (quote! { AbstractValue::Number(_rml_v) }, quote! { 0.0 }),
        AbstractValue::Bool(_) => (quote! { AbstractValue::Bool(_rml_v) }, quote! { false }),
        AbstractValue::Color(_) => (quote! { AbstractValue::Color(_rml_v) }, quote! { RED }),
        _ => (quote! { AbstractValue::String(_rml_v) }, quote! { String::new() }),
    }
}

/// The variable holding shared model `model` in a thread.
pub fn shared_model_var(model: &str) -> proc_macro2::Ident {
    format_ident!("__rml_model_{}", model)
}

/// A row of RML (a number; a negative one is no row) as an index.
fn row_index(arg: &TokenStream) -> TokenStream {
    quote! {{
        let _rml_row = (#arg) as f64;
        if _rml_row >= 0.0 { _rml_row as usize } else { usize::MAX }
    }}
}

/// A call to a shared model through `receiver` (a `SharedModel`): `None` for no method of it,
/// an error for wrong arguments.
fn shared_model_call(
    receiver: TokenStream,
    model: &str,
    method: &str,
    turbofish: TokenStream,
    args: &[TokenStream],
    pm: &HashMap<String, AbstractValue>,
    span: Span,
) -> Option<syn::Result<TokenStream>> {
    let usage = |usage: &str| Some(Err(syn::Error::new(span, format!("`$.{model}.{method}(…)`: expected `$.{model}.{usage}`"))));
    Some(Ok(match (method, args) {
        ("row_count", []) => quote! { #receiver.row_count() },
        ("row_count", _) => return usage("row_count()"),
        ("add", pairs) if !pairs.is_empty() && pairs.len() % 2 == 0 => {
            let roles = pairs.chunks(2).map(|pair| {
                let (role, value) = (&pair[0], &pair[1]);
                quote! { (#role, AbstractValue::from(#value)) }
            });
            quote! { #receiver.add(&[#(#roles),*]) }
        }
        ("add", _) => return usage("add(\"role\", value, …)"),
        ("get", [r, role]) => {
            let name = syn::parse2::<syn::LitStr>(role.clone()).ok().map(|lit| lit.value());
            let (value, default) = match name.and_then(|name| pm.get(&format!("__model.{model}.{name}"))) {
                Some(AbstractValue::String(_)) => (quote! { AbstractValue::String(_rml_v) }, quote! { String::new() }),
                Some(AbstractValue::Number(_)) => (quote! { AbstractValue::Number(_rml_v) }, quote! { 0.0 }),
                Some(AbstractValue::Bool(_)) => (quote! { AbstractValue::Bool(_rml_v) }, quote! { false }),
                Some(AbstractValue::Color(_)) => (quote! { AbstractValue::Color(_rml_v) }, quote! { RED }),
                _ => {
                    let msg = format!(
                        "`$.{model}.get(row, role)` reads a role with the type a view of `{model}` declares for it \
                         (`model.role: string` on its ListView or Repeater), the role written as a string: `\"role\"`"
                    );
                    return Some(Err(syn::Error::new(span, msg)));
                }
            };
            let r = row_index(r);
            quote! { match #receiver.get(#r, #role) { #value => _rml_v, _ => #default } }
        }
        ("get", _) => return usage("get(row, \"role\")"),
        ("set", [r, role, value]) => {
            let r = row_index(r);
            quote! { #receiver.set(#r, #role, AbstractValue::from(#value)) }
        }
        ("set", _) => return usage("set(row, \"role\", value)"),
        ("remove", [r]) => {
            let r = row_index(r);
            quote! { #receiver.remove(#r) }
        }
        ("remove", _) => return usage("remove(row)"),
        ("notify", [_]) | ("notify", []) => quote! { #receiver.changed() },
        ("lock", []) => quote! { #receiver.lock #turbofish () },
        ("lock", _) => return usage("lock::<Model>()"),
        ("replace", [m]) => quote! { #receiver.replace(#m) },
        ("replace", _) => return usage("replace(model)"),
        _ => return None,
    }))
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
/// `format!("{id}_{}", …)` with the suffix of the item. `depth` is the Repeater's depth (1: in
/// no other Repeater): in the code of a Repeater nested in the delegate, `new_id` is the
/// suffix of an item further in (`0_2`), and the ids of this delegate take its first `depth`
/// parts (`0`).
pub fn diversify_ids(ts: TokenStream, per_item: &[&str], depth: usize) -> TokenStream {
    let tokens: Vec<TokenTree> = ts.into_iter().collect();
    let mut out: Vec<TokenTree> = Vec::with_capacity(tokens.len());
    let mut i = 0;
    while i < tokens.len() {
        if let Some(id) = marked_id(&tokens, i).filter(|id| per_item.contains(&id.as_str())) {
            let span = tokens[i + 1].span();
            let pattern = format!("{}_{{}}", id);
            let item_id = quote_spanned! { span => format!(#pattern, ::rml_core::item_suffix(&new_id, #depth)) };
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
                let mut group = Group::new(g.delimiter(), diversify_ids(g.stream(), per_item, depth));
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
        let code = strip_id_markers(diversify_ids(code, &["row"], 1usize));
        assert_eq!(
            squash(code),
            squash(quote! {
                engine.add_node(format!("row_{}", ::rml_core::item_suffix(&new_id, 1usize)));
                engine.get_number_property_of_node((&format!("row_{}", ::rml_core::item_suffix(&new_id, 1usize))), "x", 0.0);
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
        let text = squash(transform_dollar_tokens(src.parse().unwrap(), "", "", &pm, &[]));
        // A model call is in parentheses (see below): compared without them.
        match text.strip_prefix('(').and_then(|t| t.strip_suffix(')')) {
            Some(inner) if src.starts_with("$.tasks.") || src.starts_with("$.sessions.") => inner.to_string(),
            _ => text,
        }
    }

    #[test]
    fn a_model_call_first_in_a_block_is_an_expression() {
        // `{ {…} > 0 }` would end the statement at the block: `> 0` expected an expression.
        let pm = HashMap::new();
        let code = transform_dollar_tokens("{ $.tasks.row_count() > 0 }".parse().unwrap(), "", "", &pm, &[]);
        assert!(syn::parse2::<syn::Expr>(code.clone()).is_ok(), "{code}");
    }

    #[test]
    fn a_name_that_is_no_node_is_a_model() {
        let row = quote! {{
            let _rml_row = (r) as f64;
            if _rml_row >= 0.0 { _rml_row as usize } else { usize::MAX }
        }};
        assert_eq!(out("$.tasks.row_count()"), squash(quote! {{ engine.model_track("tasks"); engine.model_row_count("tasks") }}));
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
