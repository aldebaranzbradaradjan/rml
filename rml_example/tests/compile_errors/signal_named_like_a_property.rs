// A signal named like a property of its node's type → compile_error!: emitting it would
// change what the property does (`signal cut` made a Rectangle erase what is under it).
use rml_core::prelude::*;
use rml_macros::rml;

fn main() {
    let _ = rml!(
        Rectangle {
            id: menu
            signal cut
        }
    );
}
