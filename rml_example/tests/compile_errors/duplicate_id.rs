// Two nodes with the same id: the engine finds a node by its id.
use rml_core::prelude::*;
use rml_macros::rml;

fn main() {
    let _ = rml!(
        Node {
            id: root
            Rectangle { id: box_a }
            Rectangle { id: box_a }
        }
    );
}
