// `parent` in a path goes up one node: the root has none.
use rml_core::prelude::*;
use rml_macros::rml;

fn main() {
    let _ = rml!(
        Node {
            id: root
            number v: $.root.parent.value
            Node { id: child }
        }
    );
}
