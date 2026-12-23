// A path through the nodes (`$.p.header.height` is `$.p_header.height`) with a misspelled
// node.
use rml_core::prelude::*;
use rml_macros::rml;

fn main() {
    let _ = rml!(
        Node {
            id: root
            number h: $.p.headr.height
            Node {
                id: p
                Rectangle { id: p_header  height: 20 }
            }
        }
    );
}
