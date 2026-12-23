// A number written to a `string` property: text only (`4.5.to_string()`).
use rml_core::prelude::*;
use rml_macros::rml;

fn main() {
    let _engine = rml!(
        Node {
            id: root
            string label: ""
            on_ready: $.root.label = 4.5
        }
    );
}
