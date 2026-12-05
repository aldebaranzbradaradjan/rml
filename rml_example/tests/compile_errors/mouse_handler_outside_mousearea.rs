// Mouse handlers belong to a MouseArea.
use rml_core::prelude::*;
use rml_macros::rml;

fn main() {
    let _ = rml!(
        Node {
            id: root
            Rectangle {
                id: r
                on_click: { println!("click"); }
            }
        }
    );
}
