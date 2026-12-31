// `$.view.model.role` of a ProxyModel is the row its `filter` and `sort` test: elsewhere, an
// error that says how to read a row.
use rml_core::prelude::*;
use rml_macros::rml;

fn main() {
    let _ = rml!(
        Node {
            id: root
            ProxyModel {
                id: view
                source: people
                model.name: string
                filter: !$.view.model.name.is_empty()
            }
            Text { id: label  text: $.view.model.name.clone() }
        }
    );
}
