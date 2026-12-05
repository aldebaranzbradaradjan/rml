// A misspelled handler (`on_clik`) is an error, with a suggestion.
use rml_core::prelude::*;
use rml_macros::rml;

fn main() {
    let _ = rml!(
        Node {
            id: root
            MouseArea {
                id: ma
                on_clik: { $.root.x = 1.0; }
            }
        }
    );
}
