// `$.this` names the node where it is written: a fn has none.
use rml_core::prelude::*;
use rml_macros::rml;

fn main() {
    let _ = rml!(
        Node {
            id: root
            number counter: 0
            fn bump() { $.this.counter += 1.0; }
        }
    );
}
