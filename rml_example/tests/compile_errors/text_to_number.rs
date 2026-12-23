// Text written to a `number` property.
use rml_core::prelude::*;
use rml_macros::rml;

fn main() {
    let _engine = rml!(
        Node {
            id: root
            number size: 0
            on_ready: $.root.size = "big"
        }
    );
}
