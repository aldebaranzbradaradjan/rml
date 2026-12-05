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

#[derive(Debug, Clone, PartialEq)]
pub enum AbstractValue {
    Bool(bool),
    String(String),
    Number(f32),
    Color(Color),
    Array(Vec<AbstractValue>),
    Null,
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