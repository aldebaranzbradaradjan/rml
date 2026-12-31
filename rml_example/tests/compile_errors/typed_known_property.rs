// A property the node's type has is given a value, not declared again with a type.
use rml_core::prelude::*;
use rml_macros::rml;

fn main() {
    let _ = rml!(
        Node {
            id: root
            Rectangle { id: r  number width: 10  number size: 4 }
        }
    );
}
