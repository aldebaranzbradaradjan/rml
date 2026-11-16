// Block with missing `;` in on_ready → check_block_syntax fires.
// Error must include context: "in rml block: on_ready in node 'n'"
use rml_core::prelude::*;
use rml_macros::rml;

fn main() {
    let _ = rml!(
        Node {
            id: n
            number v: 0
            on_ready: {
                let x = 1
                $.n.v = x as f32
            }
        }
    );
}
