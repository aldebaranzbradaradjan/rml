// An unknown anchor is an error, with the anchors there are.
use rml_core::prelude::*;
use rml_macros::rml;

fn main() {
    let _ = rml!(
        Column {
            id: col
            Text { id: t  anchors: fill_width  text: "a" }
        }
    );
}
