// A fn of the `rml!` input reading a node of a delegate.
use rml_core::prelude::*;
use rml_macros::rml;

fn main() {
    let _engine = rml!(
        Node {
            id: root
            fn width_of_cell() -> f32 { $.cell.width }
            Repeater {
                id: rep
                model: names
                Node { id: cell  width: 42 }
            }
        }
    );
}
