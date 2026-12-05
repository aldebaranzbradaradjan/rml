// `$.node.prop` with a node that doesn't exist: the error names it and suggests the closest id.
use rml_core::prelude::*;
use rml_macros::rml;

fn main() {
    let _ = rml!(
        Node {
            id: root
            Text { id: label  string text: "a" }
            MouseArea {
                id: ma
                on_click: { $.labl.text = "b"; }
            }
        }
    );
}
