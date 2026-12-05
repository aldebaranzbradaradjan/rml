// `$.node.prop` with a property the node doesn't have: the error suggests the closest one.
use rml_core::prelude::*;
use rml_macros::rml;

fn main() {
    let _ = rml!(
        Node {
            id: root
            number counter: 0
            Text { id: label  string text: { format!("{}", $.root.countr) } }
        }
    );
}
