use macroquad::color::Color;
use crate::color::{color_to_hex, parse_color};

pub struct Property {
    pub value: AbstractValue,
}

impl std::fmt::Debug for Property {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Property")
            .field("value", &self.value)
            //.field("callbacks", &format!("callbacks ommited, count : {}", &self.callbacks.len()))
            .finish()
    }
}

impl Property {
    pub fn new(initial_value: AbstractValue) -> Self {
        Self {
            value: initial_value,
        }
    }

    pub fn set(&mut self, new_value: AbstractValue) {
        self.value = new_value;
    }

    pub fn get(&self) -> AbstractValue {
        self.value.clone()
    }
}

#[derive(Debug, Clone)]
pub enum AbstractValue {
    Bool(bool),
    String(String),
    Number(f32),
    Color(Color),
    Array(Vec<AbstractValue>),
    Null,
}

/// As derived, except that NaN equals NaN: a property set again to NaN (`0.0 / 0.0` in a
/// binding) does not change, its watchers and the bindings that read it are not woken.
impl PartialEq for AbstractValue {
    fn eq(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Bool(a), Self::Bool(b)) => a == b,
            (Self::String(a), Self::String(b)) => a == b,
            (Self::Number(a), Self::Number(b)) => a == b || (a.is_nan() && b.is_nan()),
            (Self::Color(a), Self::Color(b)) => a == b,
            (Self::Array(a), Self::Array(b)) => a == b,
            (Self::Null, Self::Null) => true,
            _ => false,
        }
    }
}

impl From<u32> for AbstractValue {
    fn from(val: u32) -> Self {
        AbstractValue::Number(val as f32)
    }
}

impl From<f32> for AbstractValue {
    fn from(val: f32) -> Self {
        AbstractValue::Number(val)
    }
}
    
impl From<bool> for AbstractValue {
    fn from(val: bool) -> Self {
        AbstractValue::Bool(val)
    }
}

impl From<rml_types::DefaultValue> for AbstractValue {
    fn from(val: rml_types::DefaultValue) -> Self {
        match val {
            rml_types::DefaultValue::Number(n) => AbstractValue::Number(n),
            rml_types::DefaultValue::String(s) => AbstractValue::String(s.to_string()),
            rml_types::DefaultValue::Bool(b) => AbstractValue::Bool(b),
            rml_types::DefaultValue::Color(c) => AbstractValue::Color(Color::from(c)),
        }
    }
}
    
impl From<&str> for AbstractValue {
    fn from(val: &str) -> Self {
        AbstractValue::String(val.to_string())
    }
}
    
impl From<String> for AbstractValue {
    fn from(val: String) -> Self {
        AbstractValue::String(val)
    }
}
    
impl From<Vec<AbstractValue>> for AbstractValue {
    fn from(val: Vec<AbstractValue>) -> Self {
        AbstractValue::Array(val)
    }
}
    
impl From<()> for AbstractValue {
    fn from(_: ()) -> Self {
        AbstractValue::Null
    }
}

impl From<Color> for AbstractValue {
    fn from(val: Color) -> Self {
        AbstractValue::Color(val)
    }
}

impl std::fmt::Display for AbstractValue {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            AbstractValue::Bool(b) => write!(f, "{}", b),
            AbstractValue::String(s) => write!(f, "{}", s),
            AbstractValue::Number(n) => write!(f, "{}", n),
            AbstractValue::Color(c) => write!(f, "{}", color_to_hex(*c)),
            AbstractValue::Array(arr) => write!(f, "{:?}", arr),
            AbstractValue::Null => write!(f, "null"),
        }
    }
}

impl AbstractValue {
    // `to_string()` comes from `Display` (via `ToString`).

    pub fn to_number(&self) -> Option<f32> {
        match self {
            AbstractValue::Number(n) => Some(*n),
            _ => None,
        }
    }

    pub fn to_bool(&self) -> Option<bool> {
        match self {
            AbstractValue::Bool(b) => Some(*b),
            _ => None,
        }
    }

    pub fn to_color(&self) -> Option<Color> {
        match self {
            AbstractValue::Color(c) => Some(*c),
            // Color names, #hex, rgb(...) / rgba(...); None (→ caller's default) if invalid.
            AbstractValue::String(s) => parse_color(s),
            _ => None,
        }
    }
}
/// A value written to a `number` property with the `$` syntax (`$.n.x = 5;`): the numbers of
/// Rust, as `f32`. Not `bool` (`true as f32` would be 1.0). Used by the generated code.
#[doc(hidden)]
#[diagnostic::on_unimplemented(
    message = "a `number` property takes a number, not `{Self}`",
    label = "not a number",
    note = "a number of Rust (`5`, `2.5`, `len as f32`…)"
)]
pub trait IntoNumber {
    fn into_number(self) -> f32;
}

macro_rules! into_number {
    ($($t:ty),*) => {$(
        impl IntoNumber for $t {
            fn into_number(self) -> f32 {
                self as f32
            }
        }
        impl IntoNumber for &$t {
            fn into_number(self) -> f32 {
                *self as f32
            }
        }
    )*};
}
into_number!(f32, f64, i8, i16, i32, i64, i128, isize, u8, u16, u32, u64, u128, usize);

/// A value written to a `string` property with the `$` syntax: text only, not a number
/// (`$.n.text = 4.5;` used to write "4.5" without a word). Used by the generated code.
#[doc(hidden)]
#[diagnostic::on_unimplemented(
    message = "a `string` property takes text, not `{Self}`",
    label = "not text",
    note = "write it as text: `x.to_string()`, `format!(…)`"
)]
pub trait IntoText {
    fn into_text(self) -> String;
}

impl IntoText for String {
    fn into_text(self) -> String {
        self
    }
}

impl IntoText for &String {
    fn into_text(self) -> String {
        self.clone()
    }
}

impl IntoText for &str {
    fn into_text(self) -> String {
        self.to_string()
    }
}

impl IntoText for &&str {
    fn into_text(self) -> String {
        self.to_string()
    }
}

impl IntoText for char {
    fn into_text(self) -> String {
        self.to_string()
    }
}

impl IntoText for std::borrow::Cow<'_, str> {
    fn into_text(self) -> String {
        self.into_owned()
    }
}

impl IntoText for Box<str> {
    fn into_text(self) -> String {
        self.into()
    }
}

impl IntoText for std::sync::Arc<str> {
    fn into_text(self) -> String {
        self.to_string()
    }
}
