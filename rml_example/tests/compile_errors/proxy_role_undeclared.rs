// A role the filter of a ProxyModel reads is declared on it, with its type.
use rml_core::prelude::*;
use rml_macros::rml;

fn main() {
    let _ = rml!(
        Node {
            id: root
            ProxyModel {
                id: view
                source: people
                filter: !$.view.model.name.is_empty()
            }
        }
    );
}
