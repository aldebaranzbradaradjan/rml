// `animate` with a `$` path instead of the name of a property.
use rml_core::prelude::*;
use rml_macros::rml;

fn main() {
    let _engine = rml!(
        Rectangle {
            id: box
            width: 100
            animate $.this.width: 200
        }
    );
}
