// A misspelled property is an error, with the name it is close to.
use rml_core::prelude::*;
use rml_macros::rml;

fn main() {
    let _ = rml!(
        Node {
            id: root
            Rectangle { id: r  width: 10  raduis: 4 }
        }
    );
}
