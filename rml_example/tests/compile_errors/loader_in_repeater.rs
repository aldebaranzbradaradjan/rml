use rml_core::prelude::*;
use rml_macros::rml;

fn main() {
    let _engine = rml!(
        Node {
            id: root
            Repeater {
                id: rows
                Node {
                    id: row_item
                    Loader { id: details  Text { id: text } }
                }
            }
        }
    );
}
