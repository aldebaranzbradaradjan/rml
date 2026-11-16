// Unknown node type → compile_error! with the type name and valid alternatives.
use rml_core::prelude::*;
use rml_macros::rml;

fn main() {
    let _ = rml!(
        UnknownNode { id: n }
    );
}
