// The same id in two branches, and `$.status` written where both are as near: which one is
// meant must be said by the path (`$.p.status`, `$.q.status`).
use rml_core::prelude::*;
use rml_macros::rml;

fn main() {
    let _ = rml!(
        Node {
            id: root
            number v: $.status.value
            Node { id: p  Node { id: status  number value: 1 } }
            Node { id: q  Node { id: status  number value: 2 } }
        }
    );
}
