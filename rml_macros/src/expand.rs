//! Expansion of the components, once, on the syntax tree: the parsed tree becomes a tree
//! of built-in nodes with their final ids ([`ENode`]), from which the types of the
//! properties are computed for the `$` syntax ([`type_map`]).

use proc_macro2::{Group, Span, TokenStream, TokenTree};
use rml_core::prelude::{RED, WHITE};
use rml_core::{AbstractValue, ItemTypeEnum};
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use syn::parse::ParseStream;
use syn::{Ident, Lit, LitStr};

use crate::format::{is_method_or_path_call, mark_keep_binding};
use crate::structs::*;

/// The built-in node types.
pub const BUILTIN_TYPES: &[(&str, ItemTypeEnum)] = &[
    ("Node", ItemTypeEnum::Node),
    ("Rectangle", ItemTypeEnum::Rectangle),
    ("Text", ItemTypeEnum::Text),
    ("MouseArea", ItemTypeEnum::MouseArea),
    ("Texture", ItemTypeEnum::Texture),
    ("Repeater", ItemTypeEnum::Repeater),
    ("Column", ItemTypeEnum::Column),
    ("Row", ItemTypeEnum::Row),
    ("TextInput", ItemTypeEnum::TextInput),
    ("Timer", ItemTypeEnum::Timer),
];

pub fn builtin_type(name: &str) -> Option<ItemTypeEnum> {
    BUILTIN_TYPES.iter().find(|(n, _)| *n == name).map(|(_, t)| t.clone())
}

/// A component file, read and checked once per expansion.
struct Template {
    tokens: TokenStream,
    /// The id of its root node, which each instance replaces with its own ("" if none).
    root_id: String,
}

#[derive(Default)]
pub struct Expander {
    /// For the ids of the nodes that have none: `generated_id_N`, in tree order.
    counter: u32,
    templates: HashMap<String, Rc<Template>>,
}

impl Expander {
    fn next_id(&mut self) -> String {
        let id = format!("generated_id_{}", self.counter);
        self.counter += 1;
        id
    }

    /// Expand the `rml!` input.
    pub fn expand_root(&mut self, parsed: RmlParser) -> syn::Result<ENode> {
        self.expand(parsed.root_node, &parsed.components, "")
    }

    fn expand(
        &mut self,
        node: RmlNode,
        components: &HashMap<String, ComponentDefinition>,
        parent_id: &str,
    ) -> syn::Result<ENode> {
        if let Some(def) = components.get(&node._ident) {
            return self.expand_instance(node, def, components, parent_id);
        }
        let Some(kind) = builtin_type(&node._ident) else {
            let names: Vec<&str> = BUILTIN_TYPES.iter().map(|(n, _)| *n).collect();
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
        let mut children = Vec::with_capacity(node.children.len());
        for child in node.children {
            children.push(self.expand(child, components, &id)?);
        }
        // Functions are hoisted to the root of their file: here, the `rml!` input's.
        let functions = node
            .functions
            .into_iter()
            .map(|f| ScopedFn { f, this_id: String::new(), parent_id: String::new(), global: true })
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
        parent_components: &HashMap<String, ComponentDefinition>,
        parent_id: &str,
    ) -> syn::Result<ENode> {
        let template = self.template(def, node._span)?;
        let (n_id, generated_id) = match node.explicit_id() {
            Some(id) => (id, false),
            None => (self.next_id(), true),
        };
        let RmlNode { _span: span, properties: mut props, children: user_children, functions: own_functions, .. } = node;
        if !props.iter().any(|(_, k, _)| k.to_string() == "id") {
            let id = Value::Lit(Lit::Str(LitStr::new(&n_id, Span::call_site())));
            props.push((PropertyType::String, PropertyKey::Simple(Ident::new("id", Span::call_site())), id));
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
        let (mut root, mut components) = (parsed.root_node, parsed.components);
        let slot = take_children_slot(&mut root);

        // Functions are prefixed with the instance id so that instances don't collide:
        // `fn focus()` in `TextField { id: todo_input }` → `fn todo_input_focus()`.
        let mut functions = std::mem::take(&mut root.functions);
        for f in &mut functions {
            let name = f.name.to_string();
            if !name.starts_with(&n_id) {
                f.name = Ident::new(&format!("{}_{}", n_id, name), f.name.span());
            }
        }

        // The instance's properties override the component's.
        for (prop_type, prop_key, prop_value) in &props {
            match root.properties.iter_mut().find(|(_, k, _)| k.to_string() == prop_key.to_string()) {
                Some(existing) => {
                    if let (Some(given), Some(declared)) = (prop_type.keyword(), existing.0.keyword()) {
                        if given != declared {
                            let msg = format!(
                                "`{}` is declared `{}` by the component `{}`: give it no type here, or the same",
                                prop_key, declared, def.name
                            );
                            return Err(syn::Error::new(prop_key.span(), msg));
                        }
                    }
                    existing.2 = prop_value.clone();
                }
                None => root.properties.push((prop_type.clone(), prop_key.clone(), prop_value.clone())),
            }
        }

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

        // Forward model.* role declarations from the caller to the internal Repeater,
        // so that it registers the right roles and $.id.model.role transforms work.
        forward_model_props_to_first_repeater(&mut root, &props);

        components.extend(parent_components.clone());
        let mut enode = self.expand(root, &components, parent_id)?;
        enode.span = span; // errors about the instance point at its use
        enode.generated_id = generated_id;
        enode.functions.extend(functions.into_iter().map(|f| ScopedFn {
            f,
            this_id: n_id.clone(),
            parent_id: parent_id.to_string(),
            global: false,
        }));
        // Functions declared in the instance (when the `rml!` root is a component).
        enode.functions.extend(own_functions.into_iter().map(|f| ScopedFn {
            f,
            this_id: String::new(),
            parent_id: String::new(),
            global: true,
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
        let root = parse_component(tokens.clone(), def, use_span)?.root_node;
        let root_id = root.explicit_id().unwrap_or_default();
        check_component_ids(&root, &root_id, true).map_err(err)?;
        let t = Rc::new(Template { tokens, root_id });
        self.templates.insert(def.path.clone(), t.clone());
        Ok(t)
    }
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

/// Single source of truth for common default properties shared by all nodes.
/// `node_name` is intentionally absent — it uses the runtime node type string
/// and is emitted separately in the code-gen.
pub fn node_common_props() -> Vec<(&'static str, AbstractValue)> {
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
pub fn node_type_specific_props(node_type_str: &str) -> Vec<(&'static str, AbstractValue)> {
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
                _ => return None,
            };
            Some((format!("{}.{}", id, k), value_type))
        })
        .collect();
    if node.generated_id {
        types.insert(format!("{}.id", id), AbstractValue::String(String::new()));
    }

    // `$.any_node.fn_name()` calls a function of the `rml!` input by its name.
    // Bool(true) = impure (uses engine/$.), Bool(false) = pure utility
    for sf in node.functions.iter().filter(|f| f.global) {
        let name = sf.f.name.to_string();
        let is_impure = impure.contains(&name);
        types.insert(format!("__fn.{}", name), AbstractValue::Bool(is_impure));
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

    insert_default_props(&mut types, id, &node.type_name);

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
    errors.map_or(Ok(()), Err)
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
    fn an_instance_cannot_retype_a_property_of_its_component() {
        let component = "Rectangle { id: c  number size: 1 }";
        assert!(expand_with_component(component, "Node { id: root  Comp { id: a  number size: 2 } }").is_ok());
        let Err(err) = expand_with_component(component, "Node { id: root  Comp { id: a  string size: \"2\" } }") else {
            panic!("a retyped property is an error");
        };
        assert!(err.to_string().contains("`size` is declared `number` by the component `Comp`"), "{err}");
    }
}
