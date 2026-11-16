// Block with missing `;` in an on_click callback → check_block_syntax fires.
// Error must include context: "in rml block: on_click in node 'ma'"
use rml_core::prelude::*;
use rml_macros::rml;

fn main() {
    let _ = rml!(
        Node {
            id: root
            number count: 0
            MouseArea {
                id: ma
                on_click: {
                    let x = 1
                    $.root.count += x as f32
                }
            }
        }
    );
}
