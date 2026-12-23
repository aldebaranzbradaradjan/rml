// Two nodes `b` under `a`, at different depths, in containers without an id: `$.a.b` is
// ambiguous (the nearer one doesn't win), and no path tells them apart: the error says to
// give an id to the containers.
use rml_core::prelude::*;
use rml_macros::rml;

fn main() {
    let _ = rml!(
        Node {
            id: root
            number v: $.a.b.value
            Node {
                id: a
                Column { Node { id: b  number value: 1 } }
                Row { Column { Node { id: b  number value: 2 } } }
            }
        }
    );
}
