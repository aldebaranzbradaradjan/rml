//! Expansion of the components, once, on the syntax tree: the parsed tree becomes a tree
//! of built-in nodes with their final ids ([`ENode`]), from which the types of the
//! properties are computed for the `$` syntax ([`type_map`]).

use proc_macro2::{Group, Span, TokenStream, TokenTree};
use rml_types::{ItemTypeEnum, COMMON_PROPS};
use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::rc::Rc;
use syn::parse::ParseStream;
use syn::{Ident, Lit, LitStr};

use crate::format::{is_method_or_path_call, mark_keep_binding};
use crate::i18n::translate_calls;
use crate::parse::load_components_from_path;
use crate::structs::*;

/// A component file, read and checked once per expansion.
struct Template {
    tokens: TokenStream,
    /// The id of its root node, which each instance replaces with its own ("" if none).
    root_id: String,
    /// The components it can use without its user: those of its imports, then those of its
    /// own directory.
    components: Components,
}

#[derive(Default)]
pub struct Expander {
    /// For the ids of the nodes that have none: `generated_id_N`, in tree order.
    counter: u32,
    templates: HashMap<String, Rc<Template>>,
    /// The ids given to the nodes whose id is written more than once in the `rml!` input
    /// (in different branches), with the id written: `p_status` → `status`.
    pub locals: HashMap<String, String>,
    /// The nodes of the component instances, with their id in the instance without its
    /// prefix: `b1_icon` → `icon` (the component's `root_icon`), for `$.b1.icon`.
    pub component_locals: HashMap<String, String>,
}

impl Expander {
    fn next_id(&mut self) -> String {
        let id = format!("generated_id_{}", self.counter);
        self.counter += 1;
        id
    }

    /// Expand the `rml!` input.
    pub fn expand_root(&mut self, mut parsed: RmlParser) -> syn::Result<ENode> {
        qualify_ids(&mut parsed.root_node, &mut self.locals)?;
        self.expand(parsed.root_node, &Rc::new(parsed.components), "")
    }

    fn expand(
        &mut self,
        node: RmlNode,
        components: &Rc<Components>,
        parent_id: &str,
    ) -> syn::Result<ENode> {
        let scope = node.scope.clone();
        let components = scope.as_ref().unwrap_or(components);
        if let Some(def) = components.get(&node._ident) {
            return self.expand_instance(node, def, components, parent_id);
        }
        let Some(kind) = ItemTypeEnum::from_name(&node._ident) else {
            let names: Vec<&str> = ItemTypeEnum::ALL.iter().map(|t| t.name()).collect();
            let msg = format!("Unknown RML node type '{}'. Valid built-in types: {}", node._ident, names.join(", "));
            return Err(syn::Error::new(node._span, msg));
        };
        let (id, generated_id) = match node.explicit_id() {
            Some(id) => (id, false),
            None => (self.next_id(), true),
        };
        if kind == ItemTypeEnum::Repeater && node.children.len() != 1 {
            let msg = format!(
                "the Repeater '{}' must have exactly one child, the delegate created for each item (found {})",
                id,
                node.children.len()
            );
            return Err(syn::Error::new(node._span, msg));
        }
        if kind == ItemTypeEnum::Loader && node.children.len() != 1 {
            let msg = format!(
                "the Loader '{}' must have exactly one child, the page it loads (found {})",
                id,
                node.children.len()
            );
            return Err(syn::Error::new(node._span, msg));
        }
        let mut children = Vec::with_capacity(node.children.len());
        for child in node.children {
            children.push(self.expand(child, components, &id)?);
        }
        // Functions are hoisted to the root of their file: here, the `rml!` input's.
        let functions = node
            .functions
            .into_iter()
            .map(|f| ScopedFn { f, this_id: String::new(), parent_id: String::new(), global: true, in_loader: false })
            .collect();
        Ok(ENode {
            kind,
            type_name: node._ident,
            span: node._span,
            id,
            generated_id,
            properties: node.properties,
            children,
            functions,
            delegate: None,
        })
    }

    /// A component instance: the component's file, its ids renamed for the instance, with the
    /// instance's properties and children.
    fn expand_instance(
        &mut self,
        node: RmlNode,
        def: &ComponentDefinition,
        parent_components: &Rc<Components>,
        parent_id: &str,
    ) -> syn::Result<ENode> {
        let template = self.template(def, node._span)?;
        let (n_id, generated_id) = match node.explicit_id() {
            Some(id) => (id, false),
            None => (self.next_id(), true),
        };
        let RmlNode { _span: span, properties: mut props, children: mut user_children, functions: own_functions, .. } = node;
        // Written in the user's file: their components are the user's, wherever they go.
        for child in &mut user_children {
            child.scope.get_or_insert_with(|| parent_components.clone());
        }
        if !props.iter().any(|(_, k, _)| k.to_string() == "id") {
            let id = Value::Lit(Lit::Str(LitStr::new(&n_id, Span::call_site())));
            props.push((PropertyType::Unknown, PropertyKey::Simple(Ident::new("id", Span::call_site())), id));
        }

        // The component's ids, renamed for this instance. Its own `$` assignments keep the
        // bindings they write; those of its user (properties, children) remove them.
        let tokens = if template.root_id.is_empty() {
            template.tokens.clone()
        } else {
            if !is_identifier(&n_id) {
                let msg = format!("the id of a `{}` must be an identifier (found {:?})", def.name, n_id);
                return Err(syn::Error::new(span, msg));
            }
            rename_ids(template.tokens.clone(), &template.root_id, &n_id)
        };
        let parsed = parse_component(mark_keep_binding(tokens), def, span)?;
        let mut root = parsed.root_node;
        // Its own nodes (not its user's children, not yet in it): `{n_id}_{name}` → `name`.
        fn own_ids(node: &RmlNode, prefix: &str, out: &mut HashMap<String, String>) {
            if let Some(rest) = node.explicit_id().as_deref().and_then(|id| id.strip_prefix(prefix)) {
                out.insert(format!("{prefix}{rest}"), rest.to_string());
            }
            node.children.iter().for_each(|child| own_ids(child, prefix, out));
        }
        if !template.root_id.is_empty() {
            own_ids(&root, &format!("{n_id}_"), &mut self.component_locals);
        }
        let slot = take_children_slot(&mut root);

        // Functions are prefixed with the instance id so that instances don't collide:
        // `fn focus()` in `TextField { id: todo_input }` → `fn todo_input_focus()`.
        let mut functions = std::mem::take(&mut root.functions);
        for f in &mut functions {
            let name = f.name.to_string();
            if !name.starts_with(&format!("{n_id}_")) {
                f.name = Ident::new(&format!("{}_{}", n_id, name), f.name.span());
            }
        }

        // The instance's properties override the component's; but both `on_ready` run, the
        // component's first (it becomes `on_ready__<n>`), and so do both handlers of the same
        // event, signal or change (`on_click`, `on_theme_changed`…), joined (see
        // `chained_handlers`).
        for (prop_type, prop_key, prop_value) in &props {
            if prop_key.to_string() == "on_ready" {
                let count = root.properties.iter().filter(|(_, k, _)| k.to_string().starts_with("on_ready")).count();
                if let Some(existing) = root.properties.iter_mut().find(|(_, k, _)| k.to_string() == "on_ready") {
                    existing.1 = PropertyKey::Simple(Ident::new(&format!("on_ready__{count}"), prop_key.span()));
                }
                root.properties.push((prop_type.clone(), prop_key.clone(), prop_value.clone()));
                continue;
            }
            match root.properties.iter_mut().find(|(_, k, _)| k.to_string() == prop_key.to_string()) {
                Some(existing) => {
                    // The component has it already: the instance gives it a value, not a type.
                    if prop_type.keyword().is_some() {
                        let what = match existing.0.keyword() {
                            Some(declared) => format!("declared `{declared}`"),
                            None => "given".to_string(),
                        };
                        let msg = format!(
                            "`{prop_key}` is {what} by the component `{}`: give it no type here, `{prop_key}: …`",
                            def.name
                        );
                        return Err(syn::Error::new(prop_key.span(), msg));
                    }
                    existing.2 = match (&existing.2, prop_value) {
                        (Value::Block(own), Value::Block(given)) if prop_key.to_string().starts_with("on_") => {
                            Value::Block(chained_handlers(own, given))
                        }
                        _ => prop_value.clone(),
                    };
                }
                None => root.properties.push((prop_type.clone(), prop_key.clone(), prop_value.clone())),
            }
        }

        // Forward model.* role declarations from the caller to the internal Repeater,
        // so that it registers the right roles and $.id.model.role transforms work: the
        // Repeater of the slot, where the instance's children go, else the first one.
        let slot_id = slot.as_ref().map(|(id, _)| id.as_str());
        forward_model_props_to_repeater(&mut root, &props, slot_id);

        // The instance's children go into the component's `Children` slot, or after its own.
        let delegate = delegate_of(&props, &user_children);
        match slot {
            Some((slot_id, replace)) if !user_children.is_empty() => {
                let inserted = if replace {
                    replace_slot_node_with_children(&mut root, &slot_id, user_children.clone())
                } else {
                    find_and_insert_into_slot(&mut root, &slot_id, user_children.clone())
                };
                if !inserted {
                    root.children.extend(user_children);
                }
            }
            _ => root.children.extend(user_children),
        }

        // The component's own components first: its user's only complete them.
        let mut components = Components::clone(parent_components);
        components.extend(template.components.clone());
        let mut enode = self.expand(root, &Rc::new(components), parent_id)?;
        enode.span = span; // errors about the instance point at its use
        enode.generated_id = generated_id;
        enode.functions.extend(functions.into_iter().map(|f| ScopedFn {
            f,
            this_id: n_id.clone(),
            parent_id: parent_id.to_string(),
            global: false,
            in_loader: false,
        }));
        // Functions declared in the instance (when the `rml!` root is a component).
        enode.functions.extend(own_functions.into_iter().map(|f| ScopedFn {
            f,
            this_id: String::new(),
            parent_id: String::new(),
            global: true,
            in_loader: false,
        }));
        enode.delegate = delegate;
        Ok(enode)
    }

    fn template(&mut self, def: &ComponentDefinition, use_span: Span) -> syn::Result<Rc<Template>> {
        if let Some(t) = self.templates.get(&def.path) {
            return Ok(t.clone());
        }
        let err = |msg: String| syn::Error::new(use_span, format!("component `{}` ({}): {}", def.name, def.path, msg));
        let text = std::fs::read_to_string(&def.path).map_err(|e| err(e.to_string()))?;
        let tokens: TokenStream = text.parse().map_err(|e: proc_macro2::LexError| err(e.to_string()))?;
        let tokens = translate_calls(tokens).map_err(|e| err(e.to_string()))?;
        let RmlParser { root_node: root, components: imported } = parse_component(tokens.clone(), def, use_span)?;
        let root_id = root.explicit_id().unwrap_or_default();
        check_component_ids(&root, &root_id, true).map_err(err)?;
        let directory = Path::new(&def.path).parent().unwrap_or(Path::new(""));
        let siblings = load_components_from_path(directory).map_err(|e| err(e.to_string()))?;
        let mut components: Components = siblings.into_iter().map(|c| (c.name.clone(), c)).collect();
        components.extend(imported);
        let t = Rc::new(Template { tokens, root_id, components });
        self.templates.insert(def.path.clone(), t.clone());
        Ok(t)
    }
}

/// An id may be written in several branches of the `rml!` input (`p { status }` and
/// `q { status }`), not twice among siblings. The engine names each node by one id: those
/// written more than once get the id of their nearest ancestor with an id before theirs
/// (`p_status`, `q_status`; `_2`… if that is taken), before the components are expanded, so
/// that an instance's nodes and functions follow. `locals` gets each new id with the id
/// written, for the `$` syntax, which finds the nodes by their path (`$.p.status`).
fn qualify_ids(root: &mut RmlNode, locals: &mut HashMap<String, String>) -> syn::Result<()> {
    fn count(node: &RmlNode, counts: &mut HashMap<String, usize>) -> syn::Result<()> {
        let mut seen = HashSet::new();
        for child in &node.children {
            if let Some(id) = child.explicit_id() {
                if !seen.insert(id.clone()) {
                    let msg = format!(
                        "the id `{id}` is used by two siblings: nodes in different branches may have the same id \
                         (`$.parent.{id}` tells them apart), siblings may not"
                    );
                    return Err(syn::Error::new(child._span, msg));
                }
            }
        }
        if let Some(id) = node.explicit_id() {
            *counts.entry(id).or_default() += 1;
        }
        node.children.iter().try_for_each(|child| count(child, counts))
    }
    fn rename(node: &mut RmlNode, ancestor: &str, counts: &HashMap<String, usize>, taken: &mut HashSet<String>, locals: &mut HashMap<String, String>) {
        let mut here = ancestor.to_string();
        if let Some(id) = node.explicit_id() {
            here = id.clone();
            if counts.get(&id).copied().unwrap_or(0) > 1 {
                let base = if ancestor.is_empty() { id.clone() } else { format!("{ancestor}_{id}") };
                let (mut new, mut n) = (base.clone(), 2);
                while taken.contains(&new) || counts.contains_key(&new) {
                    new = format!("{base}_{n}");
                    n += 1;
                }
                taken.insert(new.clone());
                for (_, k, v) in &mut node.properties {
                    if k.to_string() == "id" {
                        let span = match v {
                            Value::Ident(i) => i.span(),
                            Value::Lit(l) => l.span(),
                            Value::Block(_) => Span::call_site(),
                        };
                        *v = Value::Ident(Ident::new(&new, span));
                    }
                }
                locals.insert(new.clone(), id);
                here = new;
            }
        }
        for child in &mut node.children {
            rename(child, &here, counts, taken, locals);
        }
    }
    let mut counts = HashMap::new();
    count(root, &mut counts)?;
    if counts.values().any(|&n| n > 1) {
        rename(root, "", &counts, &mut HashSet::new(), locals);
    }
    Ok(())
}

fn parse_component(tokens: TokenStream, def: &ComponentDefinition, use_span: Span) -> syn::Result<RmlParser> {
    syn::parse::Parser::parse2(|input: ParseStream| RmlParser::parse_with_path(input, &def.path), tokens)
        .map_err(|e| syn::Error::new(use_span, format!("in component `{}` ({}): {}", def.name, def.path, e)))
}

fn is_identifier(s: &str) -> bool {
    let mut chars = s.chars();
    matches!(chars.next(), Some(c) if c.is_alphabetic() || c == '_') && chars.all(|c| c.is_alphanumeric() || c == '_')
}

/// `name` with its `from` prefix replaced by `to`: `from` itself, or `from_...`.
fn renamed(name: &str, from: &str, to: &str) -> Option<String> {
    let rest = name.strip_prefix(from)?;
    (rest.is_empty() || rest.starts_with('_')).then(|| format!("{}{}", to, rest))
}

/// The ids of a component start with its root id, which each instance replaces with its
/// own: another id would be shared by all the instances.
fn check_component_ids(node: &RmlNode, root_id: &str, is_root: bool) -> Result<(), String> {
    if !is_root {
        if let Some(id) = node.explicit_id() {
            if root_id.is_empty() {
                return Err(format!(
                    "the node `{}` has an id but the root node has none: the ids of a component start \
                     with its root id, which each instance replaces with its own",
                    id
                ));
            }
            if renamed(&id, root_id, root_id).is_none() {
                return Err(format!(
                    "the id `{}` must start with `{}_`: the ids of a component start with its root id \
                     `{}`, which each instance replaces with its own; another id would be shared by all \
                     the instances",
                    id, root_id, root_id
                ));
            }
        }
    }
    node.children.iter().try_for_each(|c| check_component_ids(c, root_id, false))
}

/// Rename a component's ids for one instance: the root id `from` becomes `to`, and so does
/// the `from` prefix of the names built on it. Identifiers (`$.from_input.text`, Repeater
/// model names) and strings (`emit(engine, "from", "click")`) are renamed; only them.
fn rename_ids(ts: TokenStream, from: &str, to: &str) -> TokenStream {
    ts.into_iter()
        .map(|t| match t {
            TokenTree::Group(g) => {
                let mut group = Group::new(g.delimiter(), rename_ids(g.stream(), from, to));
                group.set_span(g.span());
                TokenTree::Group(group)
            }
            TokenTree::Ident(ref ident) => match renamed(&ident.to_string(), from, to) {
                Some(name) => TokenTree::Ident(Ident::new(&name, ident.span())),
                None => t,
            },
            TokenTree::Literal(ref lit) if lit.to_string().contains(from) => {
                match syn::parse2::<LitStr>(TokenTree::Literal(lit.clone()).into()) {
                    Ok(s) => match renamed(&s.value(), from, to) {
                        Some(value) => {
                            let mut renamed_lit = proc_macro2::Literal::string(&value);
                            renamed_lit.set_span(lit.span());
                            TokenTree::Literal(renamed_lit)
                        }
                        None => t,
                    },
                    Err(_) => t,
                }
            }
            other => other,
        })
        .collect()
}

/// The component's `Children { id: x }` node marks where the instance's children go; with
/// `replace: true`, they replace it. Every `Children` node becomes a plain `Node`.
fn take_children_slot(node: &mut RmlNode) -> Option<(String, bool)> {
    fn visit(node: &mut RmlNode, slot: &mut Option<(String, bool)>) {
        if node._ident == "Children" || node._ident == "ChildrenReplace" {
            if slot.is_none() && node._ident == "Children" {
                if let Some(id) = node.explicit_id() {
                    let replace = node.properties.iter().any(|(_, k, v)| {
                        k.to_string() == "replace" && matches!(v, Value::Lit(Lit::Bool(b)) if b.value)
                    });
                    *slot = Some((id, replace));
                }
            }
            node._ident = "Node".to_string();
        }
        for child in &mut node.children {
            visit(child, slot);
        }
    }
    let mut slot = None;
    visit(node, &mut slot);
    slot
}

/// Recursively find the node with the given `slot_id` and append `children` to it.
/// Returns true if the slot was found.
fn find_and_insert_into_slot(node: &mut RmlNode, slot_id: &str, children: Vec<RmlNode>) -> bool {
    if node.explicit_id().as_deref() == Some(slot_id) {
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
        if node.children[i].explicit_id().as_deref() == Some(slot_id) {
            node.children.splice(i..=i, children);
            return true;
        }
        if replace_slot_node_with_children(&mut node.children[i], slot_id, children.clone()) {
            return true;
        }
    }
    false
}

/// Push the `model.*` properties of an instance to a Repeater of its component: the one
/// holding the node `slot_id` (the `Children` slot) when there is one, else the first one.
/// This lets components that act as delegate containers (like ListView, which has other
/// Repeaters) forward the caller's role type declarations to the Repeater of the delegates
/// so that `auto_repeater_init` registers the right roles and `$.id.model.role` transforms
/// work.
fn forward_model_props_to_repeater(node: &mut RmlNode, props: &[(PropertyType, PropertyKey, Value)], slot_id: Option<&str>) {
    fn holds(node: &RmlNode, id: &str) -> bool {
        node.explicit_id().as_deref() == Some(id) || node.children.iter().any(|child| holds(child, id))
    }
    fn slot_repeater<'a>(node: &'a mut RmlNode, id: &str) -> Option<&'a mut RmlNode> {
        if node._ident == "Repeater" && holds(node, id) {
            return Some(node);
        }
        node.children.iter_mut().find_map(|child| slot_repeater(child, id))
    }
    match slot_id.and_then(|id| slot_repeater(node, id)) {
        Some(repeater) => {
            forward_model_props_to_first_repeater(repeater, props);
        }
        None => {
            forward_model_props_to_first_repeater(node, props);
        }
    }
}

/// Recursively find the first Repeater node and push `model.*` properties to it.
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

/// The `model.role: type` declarations of a node, with a known type.
fn model_roles(props: &[(PropertyType, PropertyKey, Value)]) -> Vec<(String, AbstractValue)> {
    props
        .iter()
        .filter_map(|(_, k, v)| match k {
            PropertyKey::Composed { base, field } if base == "model" => {
                let t = match v.to_string().as_str() {
                    "string" => AbstractValue::String(String::new()),
                    "bool" => AbstractValue::Bool(false),
                    "number" => AbstractValue::Number(0.0),
                    "color" => AbstractValue::Color(RED),
                    _ => return None,
                };
                Some((field.to_string(), t))
            }
            _ => None,
        })
        .collect()
}

/// The model a view shows: its `model: name` (or `model: "name"`).
fn model_name(props: &[(PropertyType, PropertyKey, Value)]) -> Option<String> {
    props.iter().rev().find_map(|(_, k, v)| match (k, v) {
        (PropertyKey::Simple(key), Value::Ident(name)) if key == "model" => Some(name.to_string()),
        (PropertyKey::Simple(key), Value::Lit(Lit::Str(name))) if key == "model" && !name.value().is_empty() => {
            Some(name.value())
        }
        _ => None,
    })
}

/// The model a ProxyModel shows: its `source: name` (or `source: "name"`).
pub fn proxy_source(props: &[(PropertyType, PropertyKey, Value)]) -> Option<String> {
    props.iter().rev().find_map(|(_, k, v)| match (k, v) {
        (PropertyKey::Simple(key), Value::Ident(name)) if key == "source" => Some(name.to_string()),
        // A word is parsed as an expression of one token (`source` of a Texture is one).
        (PropertyKey::Simple(key), Value::Block(ts)) if key == "source" => {
            let tokens: Vec<TokenTree> = ts.clone().into_iter().collect();
            match tokens.as_slice() {
                [TokenTree::Ident(name)] => Some(name.to_string()),
                _ => None,
            }
        }
        (PropertyKey::Simple(key), Value::Lit(Lit::Str(name))) if key == "source" && !name.value().is_empty() => {
            Some(name.value())
        }
        _ => None,
    })
}

/// A component instance declaring model roles, whose first child (with an id) is the
/// delegate of an inner Repeater: `$.instance.model.role` reads that delegate's roles.
fn delegate_of(props: &[(PropertyType, PropertyKey, Value)], user_children: &[RmlNode]) -> Option<Delegate> {
    let has_model_props = props
        .iter()
        .any(|(_, k, _)| matches!(k, PropertyKey::Composed { base, .. } if base == "model"));
    if !has_model_props {
        return None;
    }
    let root_id = user_children.first()?.explicit_id()?;
    Some(Delegate { root_id, roles: model_roles(props) })
}

/// The types of the properties every node of type `kind` has (see `RmlEngine::create_node`).
fn insert_default_props(properties: &mut HashMap<String, AbstractValue>, id: &str, kind: ItemTypeEnum) {
    let mut n = |prop: &str, v: AbstractValue| {
        properties.entry(format!("{}.{}", id, prop)).or_insert(v);
    };
    n("node_name", AbstractValue::String(String::new()));
    n("node_id", AbstractValue::String(id.to_string()));
    for &(prop, value) in COMMON_PROPS.iter().chain(kind.default_props()) {
        n(prop, value.into());
    }
}

/// The types of the properties (`"node.prop"` → a value of that type) and the node
/// hierarchy, for the `$` syntax. Untyped properties take their default's type.
pub fn type_map(node: &ENode, impure: &HashSet<String>) -> PreGenerated {
    let mut hierarchy: Vec<(String, Vec<String>)> = Vec::new();
    let mut child_ids: Vec<String> = Vec::new();
    let mut children_types: HashMap<String, AbstractValue> = HashMap::new();
    for child in &node.children {
        child_ids.push(child.id.clone());
        let (types, h) = type_map(child, impure);
        children_types.extend(types);
        hierarchy.extend(h);
    }
    let first_child_id = child_ids.first().cloned().unwrap_or_default();
    let id = &node.id;
    hierarchy.push((id.clone(), child_ids));

    // Signals, `on_<prop>_changed` watchers and `on_<event>` handlers have no type.
    let mut types: HashMap<String, AbstractValue> = node
        .properties
        .iter()
        .filter(|(_, k, _)| !k.is_signal() && !k.to_string().starts_with("on_"))
        .filter_map(|(t, k, _)| {
            let value_type = match t {
                PropertyType::Number => AbstractValue::Number(0.0),
                PropertyType::Bool => AbstractValue::Bool(false),
                PropertyType::String => AbstractValue::String(String::new()),
                PropertyType::Color => AbstractValue::Color(RED),
                // `opacity: 1` without a type: the engine's own.
                _ if rml_types::OPTIONAL_NUMBERS.contains(&k.to_string().as_str()) => AbstractValue::Number(0.0),
                _ if rml_types::OPTIONAL_COLORS.contains(&k.to_string().as_str()) => AbstractValue::Color(RED),
                _ => return None,
            };
            Some((format!("{}.{}", id, k), value_type))
        })
        .collect();
    if node.generated_id {
        types.insert(format!("{}.id", id), AbstractValue::String(String::new()));
    }
    // The `mutex` properties (read by threads) and the signals (emitted by `$.node.signal()`).
    for (_, k, _) in &node.properties {
        match k {
            PropertyKey::Mutex(name) => {
                types.insert(format!("__mutex.{id}.{name}"), AbstractValue::Bool(true));
            }
            PropertyKey::Signal(name) => {
                types.insert(format!("__signal.{id}.{name}"), AbstractValue::Bool(true));
            }
            _ => {}
        }
    }

    // `$.any_node.fn_name()` calls a function of the `rml!` input by its name.
    // Bool(true) = impure (uses engine/$.), Bool(false) = pure utility
    for sf in node.functions.iter().filter(|f| f.global) {
        let name = sf.f.name.to_string();
        let is_impure = impure.contains(&name);
        types.insert(format!("__fn.{}", name), AbstractValue::Bool(is_impure));
        // The node it is written in (else the root of the input) calls it: `$.form.send()`;
        // `$.other.send()` is an error.
        let owner = sf.f.owner.clone().unwrap_or_else(|| id.to_string());
        types.insert(format!("__fn_node.{}", name), AbstractValue::String(owner));
    }
    // `$.instance.fn_name()` calls the instance's own function before one of the input.
    for sf in node.functions.iter().filter(|f| !f.global) {
        types.insert(format!("__component_fn.{}", sf.f.name), AbstractValue::Bool(true));
    }

    types.extend(children_types);

    // Repeater: its template root reads `index`, `row` and the model's roles
    // (`$.todos.model.done` → `todo_row.done`).
    if node.type_name == "Repeater" && !first_child_id.is_empty() {
        types.entry(format!("{}.index", first_child_id)).or_insert(AbstractValue::Number(0.0));
        types.entry(format!("{}.row", first_child_id)).or_insert(AbstractValue::Number(0.0));
        for (role, t) in model_roles(&node.properties) {
            types.insert(format!("{}.{}", first_child_id, role), t);
        }
    }

    // A ProxyModel: its source, the types of the roles its `filter` and `sort` read
    // (`$.view.model.role`), and those of `$.view.get(row, "role")`.
    if node.kind == ItemTypeEnum::ProxyModel {
        if let Some(source) = proxy_source(&node.properties) {
            types.insert(format!("__proxy.{id}"), AbstractValue::String(source));
        }
        let source = proxy_source(&node.properties);
        for (role, t) in model_roles(&node.properties) {
            types.insert(format!("__proxy_role.{id}.{role}"), t.clone());
            types.entry(format!("__model.{id}.{role}")).or_insert(t.clone());
            // They are the roles of the source: `$.source.get(row, "role")`.
            if let Some(source) = &source {
                types.entry(format!("__model.{source}.{role}")).or_insert(t);
            }
        }
    }

    insert_default_props(&mut types, id, node.kind);

    // `$.model.get(row, "role")` reads a role with the type a view of the model declares
    // (`__model.{model}.{role}`). A Repeater without `model:` shows the model of its id.
    let view_roles = if node.type_name == "Repeater" {
        Some((model_name(&node.properties).unwrap_or_else(|| id.clone()), model_roles(&node.properties)))
    } else {
        node.delegate.as_ref().and_then(|d| Some((model_name(&node.properties)?, d.roles.clone())))
    };
    if let Some((model, roles)) = view_roles {
        for (role, t) in roles {
            types.insert(format!("__model.{model}.{role}"), t);
        }
    }

    // A component whose children are the delegate of its Repeater: its delegate root reads
    // the roles, and is the first child of the instance for `$.instance.model.role`.
    if let Some(d) = &node.delegate {
        for (role, t) in &d.roles {
            types.insert(format!("{}.{}", d.root_id, role), t.clone());
        }
        types.entry(format!("{}.index", d.root_id)).or_insert(AbstractValue::Number(0.0));
        types.entry(format!("{}.row", d.root_id)).or_insert(AbstractValue::Number(0.0));
        match hierarchy.iter_mut().find(|(hid, _)| hid == id) {
            Some(entry) => {
                if !entry.1.contains(&d.root_id) {
                    entry.1.insert(0, d.root_id.clone());
                }
            }
            None => hierarchy.push((id.clone(), vec![d.root_id.clone()])),
        }
    }

    (types, hierarchy)
}

/// The functions of the `rml!` input that need `engine`: their body uses `$` or `engine`,
/// or calls one of them by its bare name. (A component's functions always take `engine`:
/// they are called through `$.instance.name()`.)
pub fn impure_fns(root: &ENode) -> HashSet<String> {
    use proc_macro2::Delimiter;

    fn collect(node: &ENode, out: &mut Vec<(String, TokenStream)>) {
        for sf in node.functions.iter().filter(|f| f.global) {
            out.push((sf.f.name.to_string(), sf.f.body()));
        }
        for child in &node.children {
            collect(child, out);
        }
    }
    fn uses_engine(ts: &TokenStream) -> bool {
        ts.clone().into_iter().any(|t| match t {
            TokenTree::Punct(p) => p.as_char() == '$',
            TokenTree::Ident(i) => i == "engine",
            TokenTree::Group(g) => uses_engine(&g.stream()),
            TokenTree::Literal(_) => false,
        })
    }
    fn calls(ts: &TokenStream, out: &mut Vec<String>) {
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
    collect(root, &mut fns);
    let mut impure: HashSet<String> =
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
    impure
}

/// The engine finds a node by its id: each id names one node. (The nodes of a Repeater's
/// delegate get `{id}_{index}` ids, which must not collide either.)
pub fn check_unique_ids(root: &ENode) -> syn::Result<()> {
    fn visit<'a>(node: &'a ENode, seen: &mut HashSet<&'a str>, errors: &mut Option<syn::Error>) {
        if !seen.insert(node.id.as_str()) {
            let error = syn::Error::new(node.span, format!("the id `{}` is used by two nodes: each node needs its own", node.id));
            match errors {
                Some(e) => e.combine(error),
                None => *errors = Some(error),
            }
        }
        for child in &node.children {
            visit(child, seen, errors);
        }
    }
    let mut errors = None;
    visit(root, &mut HashSet::new(), &mut errors);
    // The items of a Repeater are `{id}_0`, `{id}_1`… (`{id}_0_2` in a nested one): no other
    // node may have such an id.
    fn per_item<'a>(node: &'a ENode, in_repeater: bool, out: &mut Vec<&'a str>) {
        if in_repeater {
            out.push(&node.id);
        }
        let in_repeater = in_repeater || node.kind == ItemTypeEnum::Repeater;
        node.children.iter().for_each(|child| per_item(child, in_repeater, out));
    }
    fn all<'a>(node: &'a ENode, out: &mut Vec<&'a ENode>) {
        out.push(node);
        node.children.iter().for_each(|child| all(child, out));
    }
    let (mut items, mut nodes) = (Vec::new(), Vec::new());
    per_item(root, false, &mut items);
    all(root, &mut nodes);
    for node in nodes {
        for item in &items {
            let suffix = node.id.strip_prefix(item).and_then(|rest| rest.strip_prefix('_'));
            if suffix.is_some_and(|s| s.starts_with(|c: char| c.is_ascii_digit()) && s.chars().all(|c| c.is_ascii_digit() || c == '_')) {
                let msg = format!(
                    "the id `{}` is also the id of an item of the Repeater around `{item}` (`{item}_0`, `{item}_1`…): give it another id",
                    node.id
                );
                let error = syn::Error::new(node.span, msg);
                match &mut errors {
                    Some(e) => e.combine(error),
                    None => errors = Some(error),
                }
            }
        }
    }
    errors.map_or(Ok(()), Err)
}

/// Mark the functions of the components in a Loader. A Loader in the delegate of a Repeater
/// is an error: its page would need ids per item.
pub fn check_loaders(root: &mut ENode) -> syn::Result<()> {
    fn visit(node: &mut ENode, in_loader: bool, in_repeater: bool) -> syn::Result<()> {
        if node.kind == ItemTypeEnum::Loader && in_repeater {
            let msg = format!("the Loader '{}' is in the delegate of a Repeater (or of a ListView, a TableView): not supported", node.id);
            return Err(syn::Error::new(node.span, msg));
        }
        for f in &mut node.functions {
            f.in_loader = in_loader && !in_repeater && !f.global;
        }
        let in_loader = in_loader || node.kind == ItemTypeEnum::Loader;
        let in_repeater = in_repeater || node.kind == ItemTypeEnum::Repeater;
        node.children.iter_mut().try_for_each(|child| visit(child, in_loader, in_repeater))
    }
    visit(root, false, false)
}

/// The ids of the nodes under `node`, without those of the Repeaters' items (each has its
/// own).
pub fn ids_under(node: &ENode) -> Vec<&str> {
    let mut ids = Vec::new();
    if node.kind != ItemTypeEnum::Repeater {
        for child in &node.children {
            ids.push(child.id.as_str());
            ids.extend(ids_under(child));
        }
    }
    ids
}

/// A property given without a type must be one its node's type has, or one the engine
/// reads on it (`ItemTypeEnum::knows`): a misspelled name is an error, not a property that
/// nothing reads. A new property is declared with its type (`number size: 4`). The words
/// of a property that takes words (`anchors: top | left`, `elide: right`) must be known.
pub fn check_props(root: &ENode) -> syn::Result<()> {
    fn visit(node: &ENode, errors: &mut Vec<syn::Error>) {
        for (prop_type, key, value) in &node.properties {
            if let PropertyKey::Animate(property) = key {
                errors.extend(check_animate(node, property).err());
                continue;
            }
            let PropertyKey::Simple(ident) = key else {
                continue;
            };
            let name = ident.to_string();
            if let Some(words) = rml_types::property_words(&name) {
                let given = match value {
                    Value::Ident(w) => Some(w.to_string()),
                    Value::Lit(Lit::Str(s)) if name != "anchors" => Some(s.value()),
                    _ => None,
                };
                for word in given.iter().flat_map(|g| g.split("__")) {
                    if !words.contains(&word) {
                        let msg = format!("`{name}` takes {}: not `{word}`{}", one_of(words), closest(word, words.iter().copied()));
                        errors.push(syn::Error::new(ident.span(), msg));
                    }
                }
            }
            // A property the node's type has is given a value, not declared again.
            if prop_type.keyword().is_some() {
                if name == "id" || (name == "model" && node.kind == ItemTypeEnum::Repeater) || node.kind.knows(&name) {
                    let msg = format!(
                        "{} `{}` has the property `{name}` already: give it no type, `{name}: …`",
                        node.kind.name(),
                        node.id
                    );
                    errors.push(syn::Error::new(ident.span(), msg));
                }
                continue;
            }
            let mut declared_names =
                node.properties.iter().filter(|(t, _, _)| t.keyword().is_some()).map(|(_, k, _)| k.to_string());
            let declared = declared_names.any(|n| n == name);
            if declared || name == "id" || name == "model" || name.starts_with("on_") || node.kind.knows(&name) {
                continue;
            }
            let declared_names =
                node.properties.iter().filter(|(t, _, _)| t.keyword().is_some()).map(|(_, k, _)| k.to_string());
            let known: Vec<String> = rml_types::COMMON_PROPS
                .iter()
                .chain(node.kind.default_props())
                .map(|(n, _)| n.to_string())
                .chain(rml_types::OPTIONAL_PROPS.iter().chain(node.kind.optional_props()).map(|n| n.to_string()))
                .chain(declared_names)
                .collect();
            let msg = format!(
                "{} `{}` has no property `{name}`{}: a new property is declared with its type, `number {name}: …`",
                node.type_name,
                node.id,
                closest(&name, known.iter().map(String::as_str)),
            );
            errors.push(syn::Error::new(ident.span(), msg));
        }
        for child in &node.children {
            visit(child, errors);
        }
    }
    let mut errors = Vec::new();
    visit(root, &mut errors);
    let mut errors = errors.into_iter();
    match errors.next() {
        Some(mut error) => {
            error.extend(errors);
            Err(error)
        }
        None => Ok(()),
    }
}

/// `animate property: …` is for a number or a color that `node` has.
fn check_animate(node: &ENode, property: &Ident) -> syn::Result<()> {
    let name = property.to_string();
    let given = node.properties.iter().filter(|(_, k, _)| matches!(k, PropertyKey::Simple(i) if i == property));
    let typed = given.clone().find(|(t, _, _)| t.keyword().is_some()).map(|(t, _, _)| t);
    let msg = match typed {
        Some(PropertyType::Number | PropertyType::Color) => return Ok(()),
        None if node.kind.animates(&name) => {
            let mut optional = rml_types::OPTIONAL_NUMBERS.iter().chain(rml_types::OPTIONAL_COLORS);
            if given.count() > 0 || !optional.any(|n| *n == name) {
                return Ok(());
            }
            format!("`animate {name}`: the {} `{}` is given no `{name}`", node.type_name, node.id)
        }
        None if !node.kind.knows(&name) => format!("{} `{}` has no property `{name}` to animate", node.type_name, node.id),
        _ => format!("`{name}` can't be animated: only the numbers and the colors that are not computed"),
    };
    Err(syn::Error::new(property.span(), msg))
}

/// `words` for a message: "`a`, `b` or `c`".
fn one_of(words: &[&str]) -> String {
    let quoted: Vec<String> = words.iter().map(|w| format!("`{w}`")).collect();
    match quoted.split_last() {
        Some((last, [])) => last.clone(),
        Some((last, rest)) => format!("{} or {last}", rest.join(", ")),
        None => String::new(),
    }
}

/// " (did you mean `x`?)" for the name of `candidates` closest to `name`, when one is close
/// (a few letters apart, or `name` starts or ends with it).
fn closest<'a>(name: &str, candidates: impl Iterator<Item = &'a str>) -> String {
    let distance = |a: &str, b: &str| {
        let b: Vec<char> = b.chars().collect();
        let mut row: Vec<usize> = (0..=b.len()).collect();
        for (i, ca) in a.chars().enumerate() {
            let mut previous = row[0];
            row[0] = i + 1;
            for (j, &cb) in b.iter().enumerate() {
                let current = row[j + 1];
                row[j + 1] = (previous + usize::from(ca != cb)).min(row[j] + 1).min(row[j + 1] + 1);
                previous = current;
            }
        }
        row[b.len()]
    };
    let close = |c: &str| {
        let d = distance(name, c);
        let near = d <= 2.max(name.len() / 4) || ((name.starts_with(c) || name.ends_with(c)) && c.len() >= 4);
        near.then_some(d)
    };
    candidates
        .filter_map(|c| close(c).map(|d| (d, c)))
        .min()
        .map_or(String::new(), |(_, c)| format!(" (did you mean `{c}`?)"))
}

/// Every declared property, typed or not, as `"node.prop"`: for the diagnosis of a `$`
/// expression that could not be resolved.
pub fn declared_props(root: &ENode) -> HashSet<String> {
    fn visit(node: &ENode, out: &mut HashSet<String>) {
        for (_, k, _) in &node.properties {
            out.insert(format!("{}.{}", node.id, k));
        }
        for child in &node.children {
            visit(child, out);
        }
    }
    let mut out = HashSet::new();
    visit(root, &mut out);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn renames_the_root_id_and_the_names_built_on_it_only() {
        let src = r#"Node { id: root
            Text { id: root_label  text: { $.root.title } }
            model: root_lv_pool
            on_click: { emit(engine, "root", "x"); let rooted = 1; let s = "root_slot_{}"; let t = "a root"; }
        }"#;
        let out = rename_ids(src.parse().unwrap(), "root", "list").to_string().replace(' ', "");
        for renamed in ["id:list", "id:list_label", "$.list.title", "model:list_lv_pool", "\"list\"", "\"list_slot_{}\""] {
            assert!(out.contains(renamed), "{renamed} in {out}");
        }
        for kept in ["rooted", "\"aroot\""] {
            assert!(out.contains(kept), "{kept} in {out}");
        }
    }

    fn node(src: &str) -> RmlNode {
        syn::parse_str(src).unwrap()
    }

    #[test]
    fn the_ids_of_a_component_start_with_its_root_id() {
        assert!(check_component_ids(&node("Node { id: s  Rectangle { id: s_track } }"), "s", true).is_ok());
        let err = check_component_ids(&node("Node { id: s  Rectangle { id: track } }"), "s", true).unwrap_err();
        assert!(err.contains("`track` must start with `s_`"), "{err}");
        let err = check_component_ids(&node("Node { Rectangle { id: track } }"), "", true).unwrap_err();
        assert!(err.contains("the root node has none"), "{err}");
    }

    /// Expand `src` with the component `Comp` read from a file.
    fn expand_with_component(component: &str, src: &str) -> syn::Result<ENode> {
        let dir = std::env::temp_dir().join(format!("rml_expand_test_{}_{}", std::process::id(), component.len()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("Comp.rml");
        std::fs::write(&path, component).unwrap();
        let def = ComponentDefinition { name: "Comp".into(), path: path.to_string_lossy().into_owned() };
        let parsed = RmlParser { components: HashMap::from([("Comp".to_string(), def)]), root_node: node(src) };
        let result = Expander::default().expand_root(parsed);
        std::fs::remove_dir_all(&dir).ok();
        result
    }

    fn check(src: &str) -> Result<(), String> {
        let tree = Expander::default().expand_root(RmlParser { components: HashMap::new(), root_node: node(src) }).unwrap();
        check_props(&tree).map_err(|e| e.into_iter().map(|e| e.to_string()).collect::<Vec<_>>().join("\n"))
    }

    #[test]
    fn an_unknown_property_is_an_error() {
        // Known: the type's, the engine's optional ones, a declared one, handlers.
        check("Rectangle { id: r  radius: 4  stretch: 1  number size: 2  size: 3  on_click: {}  Text { elide: right  font: \"a\" } }")
            .unwrap();
        let err = check("Node { id: n  Text { id: t  fill_width: 1 } }").unwrap_err();
        assert!(err.contains("Text `t` has no property `fill_width` (did you mean `width`?)"), "{err}");
        assert!(err.contains("`number fill_width: …`"), "{err}");
        let err = check("Rectangle { id: r  raduis: 4 }").unwrap_err();
        assert!(err.contains("(did you mean `radius`?)"), "{err}");
        // A property of another type.
        let err = check("Rectangle { id: r  elide: right }").unwrap_err();
        assert!(err.contains("Rectangle `r` has no property `elide`"), "{err}");
        // Every error at once.
        let err = check("Node { id: n  a_b_c: 1  x_y_z: 2 }").unwrap_err();
        assert_eq!(err.lines().count(), 2, "{err}");
    }

    #[test]
    fn an_unknown_word_is_an_error() {
        check("Node { id: n  anchors: top | left  Text { elide: middle }  MouseArea { accepted_buttons: left | right } }").unwrap();
        let err = check("Node { id: n  anchors: fill_width }").unwrap_err();
        assert!(err.contains("`anchors` takes `top`, `bottom`, `left`, `right`, `horizontal_center`, `vertical_center`, `center` or `fill`: not `fill_width` (did you mean `fill`?)"), "{err}");
        let err = check("Node { id: n  anchors: top | lft }").unwrap_err();
        assert!(err.contains("not `lft` (did you mean `left`?)"), "{err}");
        let err = check("Text { id: t  elide: end }").unwrap_err();
        assert!(err.contains("`elide` takes `none`, `left`, `middle` or `right`: not `end`"), "{err}");
    }

    #[test]
    fn a_property_a_component_declares_is_known_on_its_instances() {
        let component = "Rectangle { id: c  color text_color: \"red\" }";
        let tree = expand_with_component(component, "Node { id: root  Comp { id: a  text_color: \"blue\"  radius: 2 } }").unwrap();
        check_props(&tree).unwrap();
        let tree = expand_with_component(component, "Node { id: root  Comp { id: a  txt_color: \"blue\" } }").unwrap();
        let err = check_props(&tree).unwrap_err().to_string();
        assert!(err.contains("Rectangle `a` has no property `txt_color` (did you mean `text_color`?)"), "{err}");
    }

    #[test]
    fn a_component_is_renamed_overridden_and_filled_per_instance() {
        let component = "Rectangle { id: c  number size: 1  Node { id: c_box  Children { id: c_slot } } }";
        let tree = expand_with_component(component, "Node { id: root  Comp { id: a  size: 2  Text { id: t } }  Comp { } }").unwrap();
        let [a, b] = &tree.children[..] else { panic!("two instances") };
        assert_eq!((a.id.as_str(), b.id.as_str()), ("a", "generated_id_0"));
        assert_eq!(a.children[0].id, "a_box");
        assert_eq!(b.children[0].id, "generated_id_0_box");
        let size = a.properties.iter().find(|(_, k, _)| k.to_string() == "size").unwrap();
        assert!(matches!(size.0, PropertyType::Number) && size.2.to_string() == "2");
        // The instance's child went into the `Children` slot, which became a plain Node.
        let slot = &a.children[0].children[0];
        assert_eq!((slot.type_name.as_str(), slot.id.as_str()), ("Node", "a_slot"));
        assert_eq!(slot.children[0].id, "t");
        assert!(b.children[0].children[0].children.is_empty());
    }

    #[test]
    fn a_value_without_braces_may_assign_in_a_component() {
        // A component's assignments have a mark after their `$` (they keep the binding they
        // write): a value without braces still ends where the next property starts.
        let component = "Rectangle { id: c  number size: 1
            MouseArea { id: c_area
                on_click: $.c.size = 2
                on_mouse_down: if $.c.size > 1.0 { $.c.size -= 1.0 }
                number after: 3
            }
        }";
        let tree = expand_with_component(component, "Node { id: root  Comp { id: a } }").unwrap();
        let area = &tree.children[0].children[0];
        let value = |name: &str| {
            let (_, _, v) = area.properties.iter().find(|(_, k, _)| k.to_string() == name).unwrap();
            v.to_string()
        };
        assert_eq!(value("on_click").replace(' ', ""), format!("${}.a.size=2", crate::format::KEEP_BINDING));
        assert_eq!(value("on_mouse_down").matches(crate::format::KEEP_BINDING).count(), 1);
        assert_eq!(value("after"), "3");
    }

    /// Expand `src` as an `rml!` input, with `files` written in a directory (`$DIR` in `src`).
    fn expand_with_files(name: &str, files: &[(&str, &str)], src: &str) -> syn::Result<ENode> {
        let dir = std::env::temp_dir().join(format!("rml_scope_test_{}_{name}", std::process::id()));
        for (file, text) in files {
            let path = dir.join(file);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, text).unwrap();
        }
        let parsed: RmlParser = syn::parse_str(&src.replace("$DIR", &dir.to_string_lossy())).unwrap();
        let result = Expander::default().expand_root(parsed);
        std::fs::remove_dir_all(&dir).ok();
        result
    }

    const LIB: &[(&str, &str)] = &[
        ("lib/Label.rml", "Text { id: l }"),
        ("lib/Panel.rml", "Node { id: p  Label { id: p_label }  Children { id: p_slot } }"),
    ];

    #[test]
    fn a_component_finds_those_of_its_directory_whatever_its_user_imports() {
        // Under an alias, the user has no `Label`.
        let tree = expand_with_files("alias", LIB, "import \"$DIR/lib\" as UI  Node { id: root  UI::Panel { id: a } }").unwrap();
        assert_eq!(tree.children[0].children[0].type_name, "Text");
        // The user's own `Label` is for the user: its children in the panel, not the panel.
        let files = [LIB, &[("app/Label.rml", "Rectangle { id: l }")]].concat();
        let src = "import \"$DIR/lib\"  import \"$DIR/app\"  Node { id: root  Panel { id: a  Node { Label { id: mine } } } }";
        let tree = expand_with_files("shadow", &files, src).unwrap();
        let [label, slot] = &tree.children[0].children[..] else { panic!("a label and the slot") };
        assert_eq!(label.type_name, "Text");
        assert_eq!(slot.children[0].children[0].type_name, "Rectangle");
    }

    #[test]
    fn a_component_finds_its_imports_then_its_directory_then_its_user() {
        let files = [LIB, &[
            ("app/Label.rml", "Rectangle { id: l }"),
            ("app/Page.rml", "import \"../lib\"  Node { id: g  Label { }  Extra { } }"),
            ("more/Extra.rml", "MouseArea { id: e }"),
        ]].concat();
        let src = "import \"$DIR/app\"  import \"$DIR/more\"  Node { id: root  Page { id: a } }";
        let tree = expand_with_files("order", &files, src).unwrap();
        let types: Vec<_> = tree.children[0].children.iter().map(|c| c.type_name.as_str()).collect();
        assert_eq!(types, ["Text", "MouseArea"]);
    }

    #[test]
    fn an_instance_gives_no_type_to_a_property_of_its_component() {
        let component = "Rectangle { id: c  number size: 1  width: 10 }";
        assert!(expand_with_component(component, "Node { id: root  Comp { id: a  size: 2 } }").is_ok());
        for (given, what) in [("number size: 2", "declared `number`"), ("string size: \"2\"", "declared `number`"), ("number width: 2", "given")] {
            let src = format!("Node {{ id: root  Comp {{ id: a  {given} }} }}");
            let Err(err) = expand_with_component(component, &src) else {
                panic!("`{given}`: a typed property of the component is an error");
            };
            assert!(err.to_string().contains(&format!("is {what} by the component `Comp`")), "{err}");
        }
    }

    #[test]
    fn a_property_of_the_type_is_given_no_type() {
        let err = check("Node { id: root  Rectangle { id: r  number radius: 4  color color: \"red\"  number size: 2 } }").unwrap_err();
        let messages: Vec<&str> = err.lines().collect();
        assert_eq!(messages.len(), 2, "{messages:?}");
        assert!(messages[0].contains("Rectangle `r` has the property `radius` already: give it no type"), "{err}");
        assert!(messages[1].contains("Rectangle `r` has the property `color` already"), "{err}");
        // `model` is a property of a Repeater only: elsewhere a component declares it.
        check("Node { id: root  Rectangle { id: r  string model: \"m\" } }").unwrap();
    }

}

/// The code of two handlers of the same event, the component's then its instance's: each in
/// a closure called at once, so that a `return` in the first one doesn't skip the second.
fn chained_handlers(own: &TokenStream, given: &TokenStream) -> TokenStream {
    quote::quote! {
        (|| { #own })();
        (|| { #given })();
    }
}
