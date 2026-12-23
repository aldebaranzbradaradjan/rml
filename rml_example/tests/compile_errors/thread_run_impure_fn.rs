// An RML function that uses the engine, called in the `run` of a ThreadRunner.
use rml_core::prelude::*;
use rml_macros::rml;

fn main() {
    let _ = rml!(
        Node {
            id: root
            string state: ""
            fn report() { $.root.state = "x".to_string(); }
            ThreadRunner {
                id: worker
                run: {
                    report();
                    Ok(())
                }
            }
        }
    );
}
