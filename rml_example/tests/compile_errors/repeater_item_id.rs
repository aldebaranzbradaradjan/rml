// A node whose id is also the id of an item of a Repeater (`item_1`): the engine finds a node
// by its id, the Repeater could not create its item.
use rml_core::prelude::*;
use rml_macros::rml;

fn main() {
    let _ = rml!(
        Node {
            id: root
            Rectangle { id: item_1 }
            Repeater {
                id: rep
                item_count: 3
                Rectangle { id: item }
            }
        }
    );
}
