// A node of a delegate read outside it: one per item, nothing says which.
use rml_core::prelude::*;
use rml_macros::rml;

fn main() {
    let _engine = rml!(
        Node {
            id: root
            number w: $.cell.width
            Repeater {
                id: rep
                model: names
                Node { id: cell  width: 42 }
            }
        }
    );
}
