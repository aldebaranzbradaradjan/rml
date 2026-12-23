// A fn written in `form`, called through another node.
use rml_core::prelude::*;
use rml_macros::rml;

fn main() {
    let _engine = rml!(
        Node {
            id: root
            on_ready: $.other.send()
            Node { id: form  number sent: 0  fn send() { $.form.sent += 1; } }
            Node { id: other }
        }
    );
}
