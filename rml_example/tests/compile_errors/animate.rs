// `animate` takes a number or a color of the node, and a known easing.
use rml_core::prelude::*;
use rml_macros::rml;

fn main() {
    let _ = rml!(
        Node {
            id: root
            Text { id: t  text: "a"  animate text: 100 }
            Rectangle { id: r  animate widht: 100  animate opacity: 100  animate computed_x: 100 }
        }
    );
    let _ = rml!(
        Rectangle { id: easing  animate width: 100 ease_out_in }
    );
}
