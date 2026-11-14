// Non-regression tests for the RML macro pipeline.
//
// Each test verifies a specific transform or code-generation behaviour by
// building an engine with rml!() and asserting on the resulting engine state.
// No macroquad window is needed: RmlEngine::new() is a plain struct init.

use rml_core::prelude::*;
use rml_macros::rml;

// ---------------------------------------------------------------------------
// Group 1 – Basic property types
// ---------------------------------------------------------------------------

#[test]
fn test_number_property() {
    let engine = rml!(
        Rectangle {
            id: rect
            number width: 150
            number height: 75
        }
    );
    assert_eq!(engine.get_number_property_of_node("rect", "width", 0.0), 150.0);
    assert_eq!(engine.get_number_property_of_node("rect", "height", 0.0), 75.0);
}

#[test]
fn test_string_property() {
    let engine = rml!(
        Node {
            id: label
            string text: "hello world"
        }
    );
    assert_eq!(
        engine.get_string_property_of_node("label", "text", "".to_string()),
        "hello world"
    );
}

#[test]
fn test_bool_property() {
    let engine = rml!(
        Node {
            id: toggle
            bool active: true
            bool hidden: false
        }
    );
    assert!(engine.get_bool_property_of_node("toggle", "active", false));
    assert!(!engine.get_bool_property_of_node("toggle", "hidden", true));
}

#[test]
fn test_number_zero_default() {
    let engine = rml!(
        Node { id: n
            number counter: 0
        }
    );
    assert_eq!(engine.get_number_property_of_node("n", "counter", -1.0), 0.0);
}

// ---------------------------------------------------------------------------
// Group 2 – Node hierarchy
// ---------------------------------------------------------------------------

#[test]
fn test_nested_nodes_exist() {
    let engine = rml!(
        Node {
            id: parent
            Node { id: child1 }
            Node { id: child2 }
        }
    );
    assert!(engine.get_node_by_id("parent").is_some());
    assert!(engine.get_node_by_id("child1").is_some());
    assert!(engine.get_node_by_id("child2").is_some());
}

#[test]
fn test_children_count() {
    let engine = rml!(
        Node {
            id: parent
            Node { id: c1 }
            Node { id: c2 }
            Node { id: c3 }
        }
    );
    assert_eq!(engine.get_children_count_by_id("parent"), 3);
}

#[test]
fn test_deep_nesting() {
    let engine = rml!(
        Node {
            id: root
            Node {
                id: mid
                Node { id: leaf
                    number value: 42
                }
            }
        }
    );
    assert_eq!(engine.get_number_property_of_node("leaf", "value", 0.0), 42.0);
    assert_eq!(engine.get_children_count_by_id("mid"), 1);
}

// ---------------------------------------------------------------------------
// Group 3 – Dollar getter in property binding expressions
// ---------------------------------------------------------------------------

#[test]
fn test_dollar_getter_number_binding() {
    let engine = rml!(
        Node {
            id: source
            number width: 200
            Node {
                id: child
                number width: { $.source.width }
            }
        }
    );
    // Child's width should be initialised from source's width at construction.
    assert_eq!(engine.get_number_property_of_node("child", "width", 0.0), 200.0);
}

#[test]
fn test_dollar_getter_string_binding() {
    let engine = rml!(
        Node {
            id: src
            string label: "hello"
            Node {
                id: dst
                string label: { $.src.label }
            }
        }
    );
    assert_eq!(
        engine.get_string_property_of_node("dst", "label", "".to_string()),
        "hello"
    );
}

#[test]
fn test_dollar_getter_bool_binding() {
    let engine = rml!(
        Node {
            id: src
            bool flag: true
            Node {
                id: dst
                bool flag: { $.src.flag }
            }
        }
    );
    assert!(engine.get_bool_property_of_node("dst", "flag", false));
}

// ---------------------------------------------------------------------------
// Group 4 – Reactive binding propagation on change
// ---------------------------------------------------------------------------

#[test]
fn test_binding_updates_on_set() {
    let mut engine = rml!(
        Node {
            id: src
            number value: 10
            Node {
                id: dst
                number value: { $.src.value }
            }
        }
    );
    // Mutate source → callback should fire → dst updates.
    engine.set_property_of_node("src", "value", AbstractValue::Number(99.0));
    engine.run_callbacks();
    assert_eq!(engine.get_number_property_of_node("dst", "value", 0.0), 99.0);
}

// ---------------------------------------------------------------------------
// Group 5 – Dollar setter in MouseArea on_click
// ---------------------------------------------------------------------------

#[test]
fn test_on_click_number_assign() {
    let mut engine = rml!(
        Node {
            id: container
            number counter: 0
            MouseArea {
                id: ma
                on_click: { $.container.counter = 42.0 }
            }
        }
    );
    engine.fire_click_on_node("ma");
    assert_eq!(engine.get_number_property_of_node("container", "counter", 0.0), 42.0);
}

#[test]
fn test_on_click_number_compound_plus() {
    let mut engine = rml!(
        Node {
            id: c
            number v: 10
            MouseArea {
                id: ma
                on_click: { $.c.v += 5.0 }
            }
        }
    );
    engine.fire_click_on_node("ma");
    assert_eq!(engine.get_number_property_of_node("c", "v", 0.0), 15.0);
}

#[test]
fn test_on_click_number_compound_minus() {
    let mut engine = rml!(
        Node {
            id: c
            number v: 10
            MouseArea {
                id: ma
                on_click: { $.c.v -= 3.0 }
            }
        }
    );
    engine.fire_click_on_node("ma");
    assert_eq!(engine.get_number_property_of_node("c", "v", 0.0), 7.0);
}

#[test]
fn test_on_click_number_compound_multiply() {
    let mut engine = rml!(
        Node {
            id: c
            number v: 4
            MouseArea {
                id: ma
                on_click: { $.c.v *= 3.0 }
            }
        }
    );
    engine.fire_click_on_node("ma");
    assert_eq!(engine.get_number_property_of_node("c", "v", 0.0), 12.0);
}

#[test]
fn test_on_click_bool_assign() {
    let mut engine = rml!(
        Node {
            id: c
            bool flag: false
            MouseArea {
                id: ma
                on_click: { $.c.flag = true }
            }
        }
    );
    engine.fire_click_on_node("ma");
    assert!(engine.get_bool_property_of_node("c", "flag", false));
}

#[test]
fn test_on_click_string_assign() {
    let mut engine = rml!(
        Node {
            id: c
            string msg: "initial"
            MouseArea {
                id: ma
                on_click: { $.c.msg = "updated".to_string() }
            }
        }
    );
    engine.fire_click_on_node("ma");
    assert_eq!(
        engine.get_string_property_of_node("c", "msg", "".to_string()),
        "updated"
    );
}

#[test]
fn test_on_click_multiple_times() {
    let mut engine = rml!(
        Node {
            id: c
            number count: 0
            MouseArea {
                id: ma
                on_click: { $.c.count += 1.0 }
            }
        }
    );
    engine.fire_click_on_node("ma");
    engine.fire_click_on_node("ma");
    engine.fire_click_on_node("ma");
    assert_eq!(engine.get_number_property_of_node("c", "count", 0.0), 3.0);
}

// ---------------------------------------------------------------------------
// Group 6 – $.parent alias in MouseArea callback
// ---------------------------------------------------------------------------

#[test]
fn test_dollar_parent_in_on_click() {
    let mut engine = rml!(
        Node {
            id: p
            number v: 5
            MouseArea {
                id: ma
                on_click: { $.parent.v = 99.0 }
            }
        }
    );
    engine.fire_click_on_node("ma");
    assert_eq!(engine.get_number_property_of_node("p", "v", 0.0), 99.0);
}

// ---------------------------------------------------------------------------
// Group 7 – Functions (simple-name calling via $.node.fn())
// ---------------------------------------------------------------------------

#[test]
fn test_simple_name_function_call() {
    let mut engine = rml!(
        Node {
            id: container
            number counter: 0

            fn increment() {
                $.container.counter += 1.0
            }

            MouseArea {
                id: ma
                on_click: { $.container.increment() }
            }
        }
    );
    engine.fire_click_on_node("ma");
    assert_eq!(engine.get_number_property_of_node("container", "counter", 0.0), 1.0);
}

#[test]
fn test_function_called_multiple_times() {
    let mut engine = rml!(
        Node {
            id: c
            number n: 0

            fn step() {
                $.c.n += 10.0
            }

            MouseArea {
                id: ma
                on_click: { $.c.step() }
            }
        }
    );
    engine.fire_click_on_node("ma");
    engine.fire_click_on_node("ma");
    assert_eq!(engine.get_number_property_of_node("c", "n", 0.0), 20.0);
}

#[test]
fn test_function_modifies_named_node() {
    // fn body must use explicit node id (not $.this) because $.this is only
    // resolved during per-node generation, after the second parse.
    let mut engine = rml!(
        Node {
            id: host
            number value: 0

            fn set_value() {
                $.host.value = 77.0
            }

            MouseArea {
                id: ma
                on_click: { $.host.set_value() }
            }
        }
    );
    engine.fire_click_on_node("ma");
    assert_eq!(engine.get_number_property_of_node("host", "value", 0.0), 77.0);
}

#[test]
fn test_dollar_this_in_on_click() {
    // $.this in an on_click block resolves to the MouseArea's own id.
    let mut engine = rml!(
        Node {
            id: root
            MouseArea {
                id: ma
                number click_count: 0
                on_click: {
                    $.this.click_count += 1.0
                }
            }
        }
    );
    engine.fire_click_on_node("ma");
    assert_eq!(engine.get_number_property_of_node("ma", "click_count", 0.0), 1.0);
}

// ---------------------------------------------------------------------------
// Group 8 – $.node.children_count
// ---------------------------------------------------------------------------

#[test]
fn test_children_count_via_dollar() {
    let mut engine = rml!(
        Node {
            id: root
            number cnt: 0
            Node { id: a }
            Node { id: b }
            MouseArea {
                id: ma
                on_click: {
                    $.root.cnt = $.root.children_count as f32
                }
            }
        }
    );
    engine.fire_click_on_node("ma");
    // root has: a, b, ma → 3 direct children
    assert_eq!(engine.get_number_property_of_node("root", "cnt", 0.0), 3.0);
}

// ---------------------------------------------------------------------------
// Group 9 – on_submit (TextInput)
// ---------------------------------------------------------------------------

#[test]
fn test_on_submit_callback() {
    let mut engine = rml!(
        Node {
            id: container
            number submitted: 0
            TextInput {
                id: input
                on_submit: { $.container.submitted += 1.0 }
            }
        }
    );
    engine.fire_submit_on_node("input");
    assert_eq!(engine.get_number_property_of_node("container", "submitted", 0.0), 1.0);
}

// ---------------------------------------------------------------------------
// Group 10 – Dollar getter/setter used together (read-modify-write)
// ---------------------------------------------------------------------------

#[test]
fn test_read_then_write_in_callback() {
    let mut engine = rml!(
        Node {
            id: c
            number a: 10
            number b: 0
            MouseArea {
                id: ma
                on_click: {
                    $.c.b = $.c.a * 2.0
                }
            }
        }
    );
    engine.fire_click_on_node("ma");
    assert_eq!(engine.get_number_property_of_node("c", "b", 0.0), 20.0);
}

#[test]
fn test_cross_node_read_write_in_callback() {
    let mut engine = rml!(
        Node {
            id: src
            number x: 7
            Node {
                id: dst
                number x: 0
                MouseArea {
                    id: ma
                    on_click: {
                        $.dst.x = $.src.x + 1.0
                    }
                }
            }
        }
    );
    engine.fire_click_on_node("ma");
    assert_eq!(engine.get_number_property_of_node("dst", "x", 0.0), 8.0);
}
