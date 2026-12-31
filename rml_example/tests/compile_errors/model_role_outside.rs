// The role of a Repeater's item read outside its delegate: no item says which.
use rml_core::prelude::*;
use rml_macros::rml;

fn main() {
    let _engine = rml!(
        Node {
            id: root
            string first: $.rep.model.name
            Repeater {
                id: rep
                model: names
                model.name: string
                Node { id: cell }
            }
        }
    );
}
