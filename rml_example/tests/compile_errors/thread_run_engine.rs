// `engine` in the `run` of a ThreadRunner: it runs in another thread, without the engine.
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
                    emit(engine, "root", "state");
                    Ok(())
                }
            }
        }
    );
}
