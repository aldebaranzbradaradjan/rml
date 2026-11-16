// Block with missing `;` in a property binding → check_block_syntax fires.
// Error must include context: "in rml block: property 'flag' in node 'n'"
use rml_core::prelude::*;
use rml_macros::rml;

fn main() {
    let _ = rml!(
        Node {
            id: n
            bool flag: {
                let x = true
                x
            }
        }
    );
}
