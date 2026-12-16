use rml_core::prelude::*;
use rml_macros::rml;

fn main() {
    let _engine = rml!(
        Node {
            id: root
            Loader {
                id: pages
                Text { id: a }
                Text { id: b }
            }
        }
    );
}
