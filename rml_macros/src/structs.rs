
use std::rc::Rc;
use proc_macro2::TokenStream;
use quote::{format_ident, quote, ToTokens};
use rml_types::{DefaultValue, ItemTypeEnum};
use syn::{Ident, Lit};
use std::{collections::HashMap, fmt::Debug};

/// A property value known at compile time; in the type map, a value of the property's
/// type. The macro's counterpart of `rml_core::AbstractValue` (whose colors are
/// macroquad's, which the macro does not depend on): emitted as that value.
#[derive(Debug, Clone, PartialEq)]
pub enum AbstractValue {
    Bool(bool),
    String(String),
    Number(f32),
    /// `[r, g, b, a]`, in 0–1.
    Color([f32; 4]),
    Null,
}

/// A value of the color type (macroquad's `RED`).
pub const RED: [f32; 4] = [0.90, 0.16, 0.22, 1.00];

impl From<DefaultValue> for AbstractValue {
    fn from(value: DefaultValue) -> Self {
        match value {
            DefaultValue::Number(n) => AbstractValue::Number(n),
            DefaultValue::String(s) => AbstractValue::String(s.to_string()),
            DefaultValue::Bool(b) => AbstractValue::Bool(b),
            DefaultValue::Color(c) => AbstractValue::Color(c),
        }
    }
}

impl ToTokens for AbstractValue {
    fn to_tokens(&self, tokens: &mut TokenStream) {
        tokens.extend(match self {
            AbstractValue::Bool(b) => quote! { AbstractValue::Bool(#b) },
            AbstractValue::String(s) => quote! { AbstractValue::String(#s.to_string()) },
            AbstractValue::Number(n) => quote! { AbstractValue::Number(#n) },
            AbstractValue::Color([r, g, b, a]) => quote! { AbstractValue::Color(Color::new(#r, #g, #b, #a)) },
            AbstractValue::Null => quote! { AbstractValue::Null },
        });
    }
}

/// The node type in the generated code: `ItemTypeEnum::Rectangle`...
pub fn item_type_tokens(kind: ItemTypeEnum) -> TokenStream {
    let variant = format_ident!("{}", kind.name());
    quote! { ItemTypeEnum::#variant }
}

#[derive(Debug, Clone)]
pub enum PropertyType {
    Number,
    Bool,
    String,
    Color,
    Signal,
    Unknown
}

impl PropertyType {
    /// The keyword declaring this type (`number`...), for a typed property.
    pub fn keyword(&self) -> Option<&'static str> {
        match self {
            PropertyType::Number => Some("number"),
            PropertyType::Bool => Some("bool"),
            PropertyType::String => Some("string"),
            PropertyType::Color => Some("color"),
            PropertyType::Signal | PropertyType::Unknown => None,
        }
    }
}

// struct to represent a property key
// It can be a simple identifier or a composed one (base.field)
#[derive(Debug, Clone)]
pub enum PropertyKey {
    Simple(Ident),
    Composed { 
        base: Ident, 
        field: Ident 
    },
    Signal(Ident),
    /// `animate width: 200 ease_in`: the property. The value is the code of the duration and
    /// the easing, `((200) as f32, Easing::EaseIn)`.
    Animate(Ident),
    /// `mutex string name: …`: `name` is a `mutex` property (the property itself is a
    /// typed one next to this marker), read and written by threads.
    Mutex(Ident),
}

// struct to represent an import statement
#[derive(Debug, Clone)]
pub struct ImportStatement {
    pub path: String,
    pub alias: Option<String>,
    pub span: proc_macro2::Span,
}

/// Types of the expanded tree: `"node.prop"` → value type, and the node hierarchy as
/// (node id, children ids) pairs.
pub type PreGenerated = (HashMap<String, AbstractValue>, Vec<(String, Vec<String>)>);

#[derive(Clone, Debug)]
pub struct ComponentDefinition {
    pub name: String,
    pub path: String,
}

impl std::fmt::Display for PropertyKey {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            PropertyKey::Simple(ident) => write!(f, "{}", ident),
            PropertyKey::Composed { base, field } => write!(f, "{}_{}", base, field),
            PropertyKey::Signal(ident) => write!(f, "{}", ident),
            PropertyKey::Animate(ident) => write!(f, "animate {}", ident),
            PropertyKey::Mutex(ident) => write!(f, "mutex {}", ident),
        }
    }
}

impl PropertyKey {
    
    pub fn to_ident(&self) -> Ident {
        match self {
            PropertyKey::Mutex(name) => format_ident!("__mutex_{}", name),
            PropertyKey::Animate(name) => format_ident!("__animate_{}", name),
            _ => format_ident!("{}", self.to_string()),
        }
    }
    
    pub fn is_signal(&self) -> bool {
        matches!(self, PropertyKey::Signal(_))
    }

    /// Source location of the key, for error messages.
    pub fn span(&self) -> proc_macro2::Span {
        match self {
            PropertyKey::Simple(ident)
            | PropertyKey::Signal(ident)
            | PropertyKey::Animate(ident)
            | PropertyKey::Mutex(ident) => ident.span(),
            PropertyKey::Composed { base, .. } => base.span(),
        }
    }
}

/// Levenshtein distance, for "did you mean" suggestions.
pub fn edit_distance(a: &str, b: &str) -> usize {
    let b: Vec<char> = b.chars().collect();
    let mut prev: Vec<usize> = (0..=b.len()).collect();
    for (i, ca) in a.chars().enumerate() {
        let mut cur = vec![i + 1; b.len() + 1];
        for (j, cb) in b.iter().enumerate() {
            cur[j + 1] = (prev[j] + usize::from(ca != *cb)).min(prev[j + 1] + 1).min(cur[j] + 1);
        }
        prev = cur;
    }
    prev[b.len()]
}

/// The candidate closest to `name`, if it is close enough to be a typo.
pub fn closest_match<'a>(name: &str, candidates: impl IntoIterator<Item = &'a str>) -> Option<&'a str> {
    candidates
        .into_iter()
        .map(|c| (edit_distance(name, c), c))
        .filter(|(d, c)| *d <= 2.max(c.len() / 3))
        .min_by_key(|(d, _)| *d)
        .map(|(_, c)| c)
}


/// A property value: literal, identifier, or raw block tokens (may contain `$.` sugar).
#[derive(Clone)]
pub enum Value {
    Lit(Lit),
    Ident(Ident),
    /// Raw token content of a `{ ... }` block, **without** the outer braces.
    /// Stored as-is so that `$.node.prop` expressions (which are not valid Rust)
    /// can be parsed without errors, then transformed during code generation.
    Block(proc_macro2::TokenStream),
}

impl Debug for Value {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Value::Lit(_lit) => write!(f, "Lit()"),
            Value::Ident(ident) => write!(f, "Ident({})", ident),
            Value::Block(ts) => write!(f, "Block({})", ts),
        }
    }
}

pub fn lit_to_string(literal: &Lit) -> Option<String> {
    match literal {
        Lit::Str(lit_str) => Some(lit_str.value()),
        Lit::ByteStr(lit_byte_str) => {
            Some(String::from_utf8_lossy(&lit_byte_str.value()).to_string())
        }
        Lit::Char(lit_char) => Some(lit_char.value().to_string()),
        Lit::Int(lit_int) => Some(lit_int.base10_digits().to_string()),
        Lit::Float(lit_float) => Some(lit_float.base10_digits().to_string()),
        Lit::Bool(lit_bool) => Some(lit_bool.value.to_string()),
        Lit::Byte(lit_byte) => Some(format!("{:?}", lit_byte.value())),
        _ => None,
    }
}

pub fn value_to_abstract_value(value: &Value) -> AbstractValue {
    match value {
        Value::Lit(literal) => match literal {
            Lit::Str(lit_str) => AbstractValue::String(lit_str.value()),
            Lit::ByteStr(lit_byte_str) => {
                AbstractValue::String(String::from_utf8_lossy(&lit_byte_str.value()).to_string())
            }
            Lit::Char(lit_char) => AbstractValue::String(lit_char.value().to_string()),
            Lit::Int(lit_int) => {
                let number: f32 = lit_int.base10_parse().unwrap_or_default();
                AbstractValue::Number(number)
            }
            Lit::Float(lit_float) => {
                let number: f32 = lit_float.base10_parse().unwrap_or_default();
                AbstractValue::Number(number)
            }
            Lit::Bool(lit_bool) => AbstractValue::Bool(lit_bool.value),
            Lit::Byte(lit_byte) => AbstractValue::Number(lit_byte.value() as f32),
            _ => AbstractValue::Null,
        },
        Value::Ident(ident) => AbstractValue::String(ident.to_string()),
        Value::Block(_ts) => AbstractValue::Null,
    }
}

impl std::fmt::Display for Value {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Value::Lit(literal) => write!(f, "{}", lit_to_string(literal).unwrap_or_default()),
            Value::Ident(ident) => write!(f, "{}", ident),
            Value::Block(ts) => write!(f, "{}", ts),
        }
    }
}

/// A `fn` declared in RML, kept as tokens: its body may use the `$` syntax, which is not
/// Rust. It is parsed (`syn::ItemFn`) once its `$` expressions are resolved.
#[derive(Clone)]
pub struct RmlFn {
    pub name: Ident,
    /// What follows the name: parameters, return type, body.
    pub rest: proc_macro2::TokenStream,
    /// The id written on the node the fn is written in (`None`: no id, the root of the file):
    /// `$.owner.name()` calls it.
    pub owner: Option<String>,
}

impl RmlFn {
    pub fn tokens(&self) -> proc_macro2::TokenStream {
        let (name, rest) = (&self.name, &self.rest);
        quote::quote! { fn #name #rest }
    }

    /// The body (the last `{ ... }` group).
    pub fn body(&self) -> proc_macro2::TokenStream {
        self.rest
            .clone()
            .into_iter()
            .filter_map(|t| match t {
                proc_macro2::TokenTree::Group(g) if g.delimiter() == proc_macro2::Delimiter::Brace => Some(g.stream()),
                _ => None,
            })
            .last()
            .unwrap_or_default()
    }
}

/// The components a file can use, by the name they have there (`Button`, `UI::Button`).
pub type Components = HashMap<String, ComponentDefinition>;

/// A node as parsed: built-in type or component.
#[derive(Clone)]
pub struct RmlNode {
    pub _ident: String,
    pub _span: proc_macro2::Span,
    pub properties: Vec<(PropertyType, PropertyKey, Value)>,
    pub children: Vec<RmlNode>,
    /// The functions of the file, hoisted to its root node.
    pub functions: Vec<RmlFn>,
    /// The components of the file the node is written in, when it was moved into the tree of
    /// another one (the children of an instance); otherwise those of the node around it.
    pub scope: Option<Rc<Components>>,
}

impl RmlNode {
    /// The value of the `id` property, if the node has one.
    pub fn explicit_id(&self) -> Option<String> {
        self.properties.iter().find_map(|(_, k, v)| (k.to_string() == "id").then(|| v.to_string()))
    }
}

impl Debug for RmlNode {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RmlNode")
            .field("_ident", &self._ident)
            .field("properties", &self.properties)
            .field("children", &self.children)
            .field("functions", &self.functions.iter().map(|func| &func.name).collect::<Vec<&Ident>>())
            .finish()
    }
}

/// A node of the expanded tree: components are replaced by their content (their file,
/// with the instance's properties and children), and every node has its final id.
pub struct ENode {
    pub kind: ItemTypeEnum,
    /// The type's name: `Rectangle`, `Repeater`...
    pub type_name: String,
    pub span: proc_macro2::Span,
    pub id: String,
    /// The id was generated (`generated_id_N`).
    pub generated_id: bool,
    pub properties: Vec<(PropertyType, PropertyKey, Value)>,
    pub children: Vec<ENode>,
    /// The functions of the file this node is the root of (the `rml!` input or a component).
    pub functions: Vec<ScopedFn>,
    /// A component instance whose children are the delegate of an inner Repeater
    /// (ListView, TableView): `$.instance.model.role` reads the delegate's roles.
    pub delegate: Option<Delegate>,
}

/// A function and the nodes `$.this` and `$.parent` stand for in its body.
pub struct ScopedFn {
    pub f: RmlFn,
    pub this_id: String,
    pub parent_id: String,
    /// Declared in the `rml!` input: called by its bare name. A component's functions are
    /// renamed per instance (`{instance}_{name}`) and called with `$.instance.name()`.
    pub global: bool,
    /// A component's function, in a Loader: calling it while not loaded is reported.
    pub in_loader: bool,
}

pub struct Delegate {
    pub root_id: String,
    /// `(role, type)`, from the instance's `model.role: type` declarations.
    pub roles: Vec<(String, AbstractValue)>,
}

/// Main RML parser that includes imports

#[derive(Debug)]
pub struct RmlParser {
    pub components: Components,
    pub root_node: RmlNode,
}

pub struct NodeCode {
    pub id: String,
    pub node: proc_macro2::TokenStream,
    pub fns: proc_macro2::TokenStream,
    pub init: proc_macro2::TokenStream,
}