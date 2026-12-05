// A string literal on a color property is parsed at compile time: an invalid color is an error.
use rml_core::prelude::*;
use rml_macros::rml;

fn main() {
    let _ = rml!(
        Rectangle { id: r  color: "reddish" }
    );
}
