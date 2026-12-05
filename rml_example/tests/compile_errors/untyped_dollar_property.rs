// A property declared without a type can't be read with `$`: the error says to give it one.
use rml_core::prelude::*;
use rml_macros::rml;

fn main() {
    let _ = rml!(
        Node {
            id: root
            speed: 5
            Rectangle { id: r  width: { $.root.speed * 2.0 } }
        }
    );
}
