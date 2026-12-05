// A Repeater has exactly one child: the delegate created for each item.
use rml_core::prelude::*;
use rml_macros::rml;

fn main() {
    let _ = rml!(
        Node {
            id: root
            Repeater {
                id: rep
                Rectangle { id: a }
                Rectangle { id: b }
            }
        }
    );
}
