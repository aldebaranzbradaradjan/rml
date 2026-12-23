// A property that isn't `mutex` in the `run` of a ThreadRunner.
use rml_core::prelude::*;
use rml_macros::rml;

fn main() {
    let _ = rml!(
        Node {
            id: root
            string state: ""
            ThreadRunner {
                id: worker
                run: {
                    $.root.state = "connected".to_string();
                    Ok(())
                }
            }
        }
    );
}
