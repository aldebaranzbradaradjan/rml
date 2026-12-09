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

// ---------------------------------------------------------------------------
// Group 11 – signal / on_<signal> handler
// ---------------------------------------------------------------------------

#[test]
fn test_signal_handler_basic() {
    // signal + on_signal on the same node: emit triggers the handler.
    let mut engine = rml!(
        Node {
            id: btn
            number count: 0
            signal pressed
            on_pressed: { $.btn.count += 1.0 }
        }
    );
    emit(&mut engine, "btn", "pressed");
    engine.run_callbacks();
    assert_eq!(engine.get_number_property_of_node("btn", "count", 0.0), 1.0);
}

#[test]
fn test_signal_fires_multiple_times() {
    // The toggle mechanism in emit ensures the same signal fires every time.
    let mut engine = rml!(
        Node {
            id: s
            number n: 0
            signal ping
            on_ping: { $.s.n += 1.0 }
        }
    );
    emit(&mut engine, "s", "ping");
    engine.run_callbacks();
    emit(&mut engine, "s", "ping");
    engine.run_callbacks();
    emit(&mut engine, "s", "ping");
    engine.run_callbacks();
    assert_eq!(engine.get_number_property_of_node("s", "n", 0.0), 3.0);
}

#[test]
fn test_signal_handler_writes_to_sibling() {
    // on_<signal> body can use $ to reach a different node in the same tree.
    let mut engine = rml!(
        Node {
            id: root
            Node {
                id: emitter
                signal done
                on_done: { $.receiver.status = 1.0 }
            }
            Node {
                id: receiver
                number status: 0
            }
        }
    );
    emit(&mut engine, "emitter", "done");
    engine.run_callbacks();
    assert_eq!(engine.get_number_property_of_node("receiver", "status", 0.0), 1.0);
}

// ---------------------------------------------------------------------------
// Group 12 – on_<prop>_changed property-watch callbacks
// ---------------------------------------------------------------------------

#[test]
fn test_property_changed_basic() {
    // on_value_changed fires whenever `value` is set.
    let mut engine = rml!(
        Node {
            id: n
            number value: 0
            number shadow: 0
            on_value_changed: { $.n.shadow = $.n.value }
        }
    );
    engine.set_property_of_node("n", "value", AbstractValue::Number(42.0));
    engine.run_callbacks();
    assert_eq!(engine.get_number_property_of_node("n", "shadow", 0.0), 42.0);
}

#[test]
fn test_property_changed_fires_on_every_distinct_value() {
    let mut engine = rml!(
        Node {
            id: n
            number v: 0
            number calls: 0
            on_v_changed: { $.n.calls += 1.0 }
        }
    );
    engine.set_property_of_node("n", "v", AbstractValue::Number(1.0));
    engine.run_callbacks();
    engine.set_property_of_node("n", "v", AbstractValue::Number(2.0));
    engine.run_callbacks();
    engine.set_property_of_node("n", "v", AbstractValue::Number(3.0));
    engine.run_callbacks();
    assert_eq!(engine.get_number_property_of_node("n", "calls", 0.0), 3.0);
}

#[test]
fn test_property_changed_does_not_fire_on_same_value() {
    // set_property_of_node is a no-op (returns false) when value is unchanged,
    // so the callback must NOT be queued.
    let mut engine = rml!(
        Node {
            id: n
            number v: 5
            number calls: 0
            on_v_changed: { $.n.calls += 1.0 }
        }
    );
    engine.set_property_of_node("n", "v", AbstractValue::Number(5.0)); // same value
    engine.run_callbacks();
    assert_eq!(engine.get_number_property_of_node("n", "calls", 0.0), 0.0);
}

#[test]
fn test_property_changed_writes_cross_node() {
    // on_<prop>_changed body can use $ to modify a sibling node.
    let mut engine = rml!(
        Node {
            id: root
            Node {
                id: src
                number flag: 0
                on_flag_changed: { $.dst.mirrored = $.src.flag }
            }
            Node {
                id: dst
                number mirrored: 0
            }
        }
    );
    engine.set_property_of_node("src", "flag", AbstractValue::Number(7.0));
    engine.run_callbacks();
    assert_eq!(engine.get_number_property_of_node("dst", "mirrored", 0.0), 7.0);
}

// ---------------------------------------------------------------------------
// Group 13 – on_ready
// ---------------------------------------------------------------------------

#[test]
fn test_on_ready_runs_at_construction() {
    // on_ready executes synchronously during engine construction;
    // its effects are visible immediately after rml!() returns.
    let engine = rml!(
        Node {
            id: root
            number value: 0
            on_ready: { $.root.value = 99.0 }
        }
    );
    assert_eq!(engine.get_number_property_of_node("root", "value", 0.0), 99.0);
}

#[test]
fn test_on_ready_sees_children() {
    // on_ready runs AFTER children are added to the arena, so
    // children_count reflects all declared children.
    let engine = rml!(
        Node {
            id: root
            number child_count: 0
            on_ready: { $.root.child_count = $.root.children_count as f32 }
            Node { id: a }
            Node { id: b }
        }
    );
    assert_eq!(engine.get_number_property_of_node("root", "child_count", 0.0), 2.0);
}

#[test]
fn test_on_ready_can_use_dollar_this() {
    // $.this inside on_ready resolves to the node's own id.
    let engine = rml!(
        Node {
            id: host
            number ready: 0
            on_ready: { $.this.ready = 1.0 }
        }
    );
    assert_eq!(engine.get_number_property_of_node("host", "ready", 0.0), 1.0);
}

#[test]
fn test_on_ready_cross_node_write() {
    // on_ready body can reach a sibling via $.sibling.prop.
    let engine = rml!(
        Node {
            id: root
            Node {
                id: initializer
                on_ready: { $.target.value = 55.0 }
            }
            Node {
                id: target
                number value: 0
            }
        }
    );
    assert_eq!(engine.get_number_property_of_node("target", "value", 0.0), 55.0);
}

// ---------------------------------------------------------------------------
// Group 14 – $.node.id virtual property
// ---------------------------------------------------------------------------

#[test]
fn test_dollar_node_id_in_binding() {
    // $.n.id expands to the string literal "n" at macro-expansion time.
    let engine = rml!(
        Node {
            id: n
            string my_id: { $.n.id }
        }
    );
    assert_eq!(
        engine.get_string_property_of_node("n", "my_id", "".to_string()),
        "n"
    );
}

#[test]
fn test_dollar_node_id_in_callback() {
    // $.target.id in a callback expands to the literal "target".
    let mut engine = rml!(
        Node {
            id: root
            string last: ""
            Node {
                id: target
                MouseArea {
                    id: ma
                    on_click: { $.root.last = $.target.id }
                }
            }
        }
    );
    engine.fire_click_on_node("ma");
    assert_eq!(
        engine.get_string_property_of_node("root", "last", "".to_string()),
        "target"
    );
}

// ---------------------------------------------------------------------------
// Group 15 – $.node.flat_children_count
// ---------------------------------------------------------------------------

#[test]
fn test_flat_children_count_no_repeater() {
    // Without a Repeater, flat_children_count == children_count.
    let mut engine = rml!(
        Node {
            id: root
            number cnt: 0
            Node { id: a }
            Node { id: b }
            Node { id: c }
            MouseArea {
                id: ma
                on_click: { $.root.cnt = $.root.flat_children_count as f32 }
            }
        }
    );
    engine.fire_click_on_node("ma");
    // root has: a, b, c, ma → 4 direct children
    assert_eq!(engine.get_number_property_of_node("root", "cnt", 0.0), 4.0);
}

// ---------------------------------------------------------------------------
// Group 16 – string += concat
// ---------------------------------------------------------------------------

#[test]
fn test_string_concat_compound_assign() {
    let mut engine = rml!(
        Node {
            id: n
            string msg: "hello"
            MouseArea {
                id: ma
                on_click: { $.n.msg += " world" }
            }
        }
    );
    engine.fire_click_on_node("ma");
    assert_eq!(
        engine.get_string_property_of_node("n", "msg", "".to_string()),
        "hello world"
    );
}

#[test]
fn test_string_concat_accumulates_over_clicks() {
    let mut engine = rml!(
        Node {
            id: n
            string log: ""
            MouseArea {
                id: ma
                on_click: { $.n.log += "x" }
            }
        }
    );
    engine.fire_click_on_node("ma");
    engine.fire_click_on_node("ma");
    engine.fire_click_on_node("ma");
    assert_eq!(
        engine.get_string_property_of_node("n", "log", "".to_string()),
        "xxx"
    );
}

// ---------------------------------------------------------------------------
// Group 17 – color type property with get_color_property_of_node assert
// ---------------------------------------------------------------------------

#[test]
fn test_color_property_literal_block() {
    // `color prop: { RED }` stores the color and can be read back.
    let engine = rml!(
        Node {
            id: n
            color background: { RED }
        }
    );
    let c = engine.get_color_property_of_node("n", "background", WHITE);
    assert_eq!(c, RED);
}

#[test]
fn test_color_property_via_typed_keyword() {
    // `color prop_name: { ... }` with explicit `color` type keyword.
    let engine = rml!(
        Rectangle {
            id: r
            color fill: { BLUE }
        }
    );
    let c = engine.get_color_property_of_node("r", "fill", WHITE);
    assert_eq!(c, BLUE);
}

#[test]
fn test_color_set_in_callback() {
    // Color property changed via a dollar setter in on_click.
    let mut engine = rml!(
        Node {
            id: n
            color tint: { GRAY }
            MouseArea {
                id: ma
                on_click: { $.n.tint = ORANGE }
            }
        }
    );
    engine.fire_click_on_node("ma");
    let c = engine.get_color_property_of_node("n", "tint", WHITE);
    assert_eq!(c, ORANGE);
}

#[test]
fn test_color_reactive_binding() {
    // Color binding is re-evaluated when the source bool changes.
    let mut engine = rml!(
        Node {
            id: src
            bool active: false
            Node {
                id: dst
                color tint: { if $.src.active { GREEN } else { RED } }
            }
        }
    );
    // initial: active=false → RED
    assert_eq!(engine.get_color_property_of_node("dst", "tint", WHITE), RED);

    engine.set_property_of_node("src", "active", AbstractValue::Bool(true));
    engine.run_callbacks();
    // after toggle: active=true → GREEN
    assert_eq!(engine.get_color_property_of_node("dst", "tint", WHITE), GREEN);
}

// ---------------------------------------------------------------------------
// Group 18 – color literals: rgb(), rgba(), #RRGGBB
// ---------------------------------------------------------------------------

#[test]
fn test_rgb_color_literal() {
    // rgb(255, 0, 0) → Color::new(1.0, 0.0, 0.0, 1.0).
    // Note: macroquad's RED constant is NOT (1,0,0) — it is a stylised tomato red.
    let engine = rml!(
        Node {
            id: n
            color c: rgb(255, 0, 0)
        }
    );
    assert_eq!(
        engine.get_color_property_of_node("n", "c", WHITE),
        Color::new(1.0, 0.0, 0.0, 1.0)
    );
}

#[test]
fn test_rgba_color_literal() {
    // rgba(r, g, b, a): r/g/b are 0–255; a is 0.0–1.0 (already a float).
    let engine = rml!(
        Node {
            id: n
            color c: rgba(0, 0, 255, 1.0)
        }
    );
    assert_eq!(
        engine.get_color_property_of_node("n", "c", WHITE),
        Color::new(0.0, 0.0, 1.0, 1.0)
    );
}

#[test]
fn test_hex_color_literal_letters_only() {
    // #RRGGBB where all hex chars are letters → tokenises as # Ident("ff0000").
    let engine = rml!(
        Node {
            id: n
            color c: #ff0000
        }
    );
    assert_eq!(
        engine.get_color_property_of_node("n", "c", WHITE),
        Color::new(1.0, 0.0, 0.0, 1.0)
    );
}

#[test]
fn test_hex_color_literal_all_digits() {
    // #123456 — all decimal digits → tokenises as # LitInt("123456", suffix "").
    // Expected: r=0x12=18, g=0x34=52, b=0x56=86, a=255.
    // Note: #0000ff is NOT supported: `0000` and `ff` tokenise as two separate
    // tokens in Rust's lexer (integer + identifier), so the hex parser only sees
    // four digits and the validation fails.
    let engine = rml!(
        Node {
            id: n
            color c: #123456
        }
    );
    assert_eq!(
        engine.get_color_property_of_node("n", "c", WHITE),
        Color::from_rgba(0x12, 0x34, 0x56, 0xff)
    );
}

// ---------------------------------------------------------------------------
// Group 19 – $.node.childrens[i].prop get / set
// ---------------------------------------------------------------------------

#[test]
fn test_childrens_getter_by_index() {
    let mut engine = rml!(
        Node {
            id: root
            number result: 0
            Node { id: c0  number value: 10 }
            Node { id: c1  number value: 20 }
            Node { id: c2  number value: 30 }
            MouseArea {
                id: ma
                on_click: { $.root.result = $.root.childrens[1].value }
            }
        }
    );
    engine.fire_click_on_node("ma");
    // childrens[1] is c1 (value=20); ma is at index 3
    assert_eq!(engine.get_number_property_of_node("root", "result", 0.0), 20.0);
}

#[test]
fn test_childrens_setter_by_index() {
    let mut engine = rml!(
        Node {
            id: root
            Node { id: c0  number value: 0 }
            Node { id: c1  number value: 0 }
            MouseArea {
                id: ma
                on_click: { $.root.childrens[0].value = 99.0 }
            }
        }
    );
    engine.fire_click_on_node("ma");
    assert_eq!(engine.get_number_property_of_node("c0", "value", 0.0), 99.0);
    // c1 must be untouched
    assert_eq!(engine.get_number_property_of_node("c1", "value", 0.0), 0.0);
}

#[test]
fn test_childrens_id_virtual_property() {
    // $.root.childrens[i].id returns the runtime string id of the i-th child.
    let mut engine = rml!(
        Node {
            id: root
            string found: ""
            Node { id: c0 }
            Node { id: c1 }
            MouseArea {
                id: ma
                on_click: { $.root.found = $.root.childrens[1].id }
            }
        }
    );
    engine.fire_click_on_node("ma");
    assert_eq!(
        engine.get_string_property_of_node("root", "found", "".to_string()),
        "c1"
    );
}

// ---------------------------------------------------------------------------
// Group 20 – Pure utility functions (no engine / $ in body)
// ---------------------------------------------------------------------------

#[test]
fn test_pure_fn_called_from_callback() {
    // A pure fn (no $. or engine) can be used directly in a setter value
    // expression without engine injection. No double-borrow risk.
    let mut engine = rml!(
        Node {
            id: n
            number v: 0

            fn double(x: f32) -> f32 {
                x * 2.0
            }

            MouseArea {
                id: ma
                on_click: { $.n.v = double(5.0) }
            }
        }
    );
    engine.fire_click_on_node("ma");
    assert_eq!(engine.get_number_property_of_node("n", "v", 0.0), 10.0);
}

#[test]
fn test_pure_fn_called_from_impure_fn() {
    // A pure fn can be called inside the body of an impure fn.
    // `square` is pure (no $.), `store_square` is impure (sets $.n.result).
    let mut engine = rml!(
        Node {
            id: n
            number result: 0

            fn square(x: f32) -> f32 {
                x * x
            }

            fn store_square(x: f32) {
                $.n.result = square(x)
            }

            MouseArea {
                id: ma
                on_click: { $.n.store_square(5.0) }
            }
        }
    );
    engine.fire_click_on_node("ma");
    assert_eq!(engine.get_number_property_of_node("n", "result", 0.0), 25.0);
}

#[test]
fn test_pure_fn_chain() {
    // Multiple pure fns chained: add(mul(x, 3.0), 1.0).
    // Neither fn touches $. so no engine injection occurs.
    let mut engine = rml!(
        Node {
            id: n
            number v: 0

            fn mul(x: f32, factor: f32) -> f32 { x * factor }
            fn add(x: f32, offset: f32) -> f32 { x + offset }

            MouseArea {
                id: ma
                on_click: { $.n.v = add(mul(4.0, 3.0), 1.0) }
            }
        }
    );
    engine.fire_click_on_node("ma");
    // mul(4,3)=12, add(12,1)=13
    assert_eq!(engine.get_number_property_of_node("n", "v", 0.0), 13.0);
}

// ---------------------------------------------------------------------------
// Group 21 – Impure functions ($ side effects + return value)
// ---------------------------------------------------------------------------

#[test]
fn test_impure_fn_side_effect_and_return_value() {
    // An impure fn can mutate an engine property (side effect) AND return
    // a value used as the setter RHS. Both effects must be observable.
    let mut engine = rml!(
        Node {
            id: n
            number result: 0
            number calls: 0

            fn add_logged(a: f32, b: f32) -> f32 {
                $.n.calls += 1.0;
                a + b
            }

            MouseArea {
                id: ma
                on_click: { $.n.result = add_logged(3.0, 4.0) }
            }
        }
    );
    engine.fire_click_on_node("ma");
    assert_eq!(engine.get_number_property_of_node("n", "result", 0.0), 7.0);
    assert_eq!(engine.get_number_property_of_node("n", "calls", 0.0), 1.0);
}

#[test]
fn test_fn_body_sets_text_node_prop() {
    // Verifies that `$.text_id.text` resolves inside a fn body.
    // `text` is a default property for Text nodes added by insert_default_props,
    // so transform_dollar_tokens can resolve it even though it has an implicit type.
    let mut engine = rml!(
        Node {
            id: root

            fn set_title() {
                $.title.text = "hello"
            }

            Text {
                id: title
                text: ""
            }

            MouseArea {
                id: ma
                on_click: { $.root.set_title() }
            }
        }
    );
    engine.fire_click_on_node("ma");
    assert_eq!(
        engine.get_string_property_of_node("title", "text", "".to_string()),
        "hello"
    );
}

#[test]
fn test_impure_fn_reads_and_transforms_property() {
    // Impure fn reads $.n.base, doubles it, writes to $.n.result.
    let mut engine = rml!(
        Node {
            id: n
            number base: 7
            number result: 0

            fn compute() {
                $.n.result = $.n.base * 2.0
            }

            MouseArea {
                id: ma
                on_click: { $.n.compute() }
            }
        }
    );
    engine.fire_click_on_node("ma");
    assert_eq!(engine.get_number_property_of_node("n", "result", 0.0), 14.0);
}

// ---------------------------------------------------------------------------
// Group 22 – Multi-level arg unwinding for nested impure calls
// ---------------------------------------------------------------------------

#[test]
fn test_impure_fn_as_setter_value() {
    // $.n.result = impure_fn() — the impure fn's return value is extracted
    // to a temp var before engine.set_property_of_node to prevent E0499.
    let mut engine = rml!(
        Node {
            id: n
            number result: 0
            number base: 10

            fn get_doubled() -> f32 {
                $.n.base * 2.0
            }

            MouseArea {
                id: ma
                on_click: { $.n.result = get_doubled() }
            }
        }
    );
    engine.fire_click_on_node("ma");
    assert_eq!(engine.get_number_property_of_node("n", "result", 0.0), 20.0);
}

#[test]
fn test_nested_impure_fn_calls() {
    // $.n.result = outer(inner(x)) where BOTH outer and inner are impure.
    // Arg unwinding generates sequential let bindings so engine borrows
    // never overlap.
    let mut engine = rml!(
        Node {
            id: n
            number result: 0
            number calls: 0

            fn add_one(x: f32) -> f32 {
                $.n.calls += 1.0;
                x + 1.0
            }

            fn double_it(x: f32) -> f32 {
                $.n.calls += 10.0;
                x * 2.0
            }

            MouseArea {
                id: ma
                on_click: { $.n.result = double_it(add_one(3.0)) }
            }
        }
    );
    engine.fire_click_on_node("ma");
    // add_one(3)=4, double_it(4)=8
    assert_eq!(engine.get_number_property_of_node("n", "result", 0.0), 8.0);
    // add_one contributes +1, double_it contributes +10 → 11 total
    assert_eq!(engine.get_number_property_of_node("n", "calls", 0.0), 11.0);
}

#[test]
fn test_nested_impure_fn_evaluation_order() {
    // Verifies that the innermost impure fn executes before the outer one.
    // inner_fn sets side="inner"; outer_fn overwrites side="outer".
    let mut engine = rml!(
        Node {
            id: n
            number result: 0
            string side: ""

            fn inner_fn(x: f32) -> f32 {
                $.n.side = "inner";
                x + 1.0
            }

            fn outer_fn(x: f32) -> f32 {
                $.n.side = "outer";
                x * 2.0
            }

            MouseArea {
                id: ma
                on_click: { $.n.result = outer_fn(inner_fn(2.0)) }
            }
        }
    );
    engine.fire_click_on_node("ma");
    // inner_fn(2)=3, outer_fn(3)=6
    assert_eq!(engine.get_number_property_of_node("n", "result", 0.0), 6.0);
    // inner runs first (side="inner"), outer overwrites (side="outer")
    assert_eq!(
        engine.get_string_property_of_node("n", "side", "".to_string()),
        "outer"
    );
}

#[test]
fn test_nested_impure_fn_multiple_impure_args() {
    // $.n.result = sum_ab(get_a(x), get_b(y)) — all three fns are impure.
    // Args are evaluated left-to-right: get_a first, then get_b, then sum_ab.
    let mut engine = rml!(
        Node {
            id: n
            number result: 0
            number seq: 0

            fn get_a(x: f32) -> f32 {
                $.n.seq += 1.0;
                x + 10.0
            }

            fn get_b(x: f32) -> f32 {
                $.n.seq += 100.0;
                x + 20.0
            }

            fn sum_ab(a: f32, b: f32) -> f32 {
                $.n.seq += 1000.0;
                a + b
            }

            MouseArea {
                id: ma
                on_click: { $.n.result = sum_ab(get_a(1.0), get_b(2.0)) }
            }
        }
    );
    engine.fire_click_on_node("ma");
    // get_a(1)=11, get_b(2)=22, sum_ab(11,22)=33
    assert_eq!(engine.get_number_property_of_node("n", "result", 0.0), 33.0);
    // seq: get_a(+1) + get_b(+100) + sum_ab(+1000) = 1101
    assert_eq!(engine.get_number_property_of_node("n", "seq", 0.0), 1101.0);
}

// ---------------------------------------------------------------------------
// Group 23 – on_text_changed reactive callback (TextInput)
// ---------------------------------------------------------------------------

#[test]
fn test_on_text_changed_increments_counter() {
    // Setting a TextInput's text property triggers on_text_changed.
    let mut engine = rml!(
        Node {
            id: n
            number changed_count: 0
            TextInput {
                id: input
                on_text_changed: { $.n.changed_count += 1.0 }
            }
        }
    );
    engine.set_property_of_node("input", "text", AbstractValue::String("hello".to_string()));
    engine.run_callbacks();
    assert_eq!(engine.get_number_property_of_node("n", "changed_count", 0.0), 1.0);

    engine.set_property_of_node("input", "text", AbstractValue::String("world".to_string()));
    engine.run_callbacks();
    assert_eq!(engine.get_number_property_of_node("n", "changed_count", 0.0), 2.0);
}

#[test]
fn test_on_text_changed_mirrors_text() {
    // on_text_changed reads the new text via $.input.text and mirrors it.
    let mut engine = rml!(
        Node {
            id: n
            string last_text: ""
            TextInput {
                id: input
                on_text_changed: { $.n.last_text = $.input.text.clone() }
            }
        }
    );
    engine.set_property_of_node("input", "text", AbstractValue::String("world".to_string()));
    engine.run_callbacks();
    assert_eq!(
        engine.get_string_property_of_node("n", "last_text", "".to_string()),
        "world"
    );
}

#[test]
fn test_on_text_changed_with_impure_fn() {
    // on_text_changed calls an impure fn that reads the new text and formats it.
    let mut engine = rml!(
        Node {
            id: n
            string display: ""

            fn format_text(raw: String) -> String {
                $.n.display = format!("[{}]", raw);
                $.n.display.clone()
            }

            TextInput {
                id: input
                on_text_changed: {
                    $.n.format_text($.input.text.clone());
                }
            }
        }
    );
    engine.set_property_of_node("input", "text", AbstractValue::String("hi".to_string()));
    engine.run_callbacks();
    assert_eq!(
        engine.get_string_property_of_node("n", "display", "".to_string()),
        "[hi]"
    );
}

// ---------------------------------------------------------------------------
// Group 24 – Values without braces: expressions, as in a block
// ---------------------------------------------------------------------------

const SIDE: f32 = 24.0;
const COUNT: usize = 3;
const SHOWN: bool = false;

fn label(i: usize) -> String {
    format!("#{i}")
}

#[test]
fn test_value_without_braces_is_an_expression() {
    let mut engine = rml!(
        Node {
            id: root
            number step: 10
            Rectangle {
                id: r
                x: -$.root.step
                y: 2.0 * $.root.step + 1.0
                width: SIDE
                height: COUNT as f32 * SIDE
                visible: !SHOWN
                border_width: -2
                color: rgba(10, 20, 30, 0.5)
                Text {
                    id: t
                    text: label(COUNT)
                }
            }
        }
    );
    let num = |e: &RmlEngine, p: &str| e.get_number_property_of_node("r", p, f32::NAN);
    assert_eq!(num(&engine, "x"), -10.0);
    assert_eq!(num(&engine, "y"), 21.0);
    assert_eq!(num(&engine, "width"), 24.0, "a constant, not the string \"SIDE\"");
    assert_eq!(num(&engine, "height"), 72.0);
    assert_eq!(num(&engine, "border_width"), -2.0);
    assert!(engine.get_bool_property_of_node("r", "visible", false));
    assert_eq!(engine.get_color_property_of_node("r", "color", WHITE), Color::new(10.0 / 255.0, 20.0 / 255.0, 30.0 / 255.0, 0.5));
    assert_eq!(engine.get_string_property_of_node("t", "text", String::new()), "#3");

    // `$` makes a binding, as in a block.
    engine.set_property_of_node("root", "step", AbstractValue::Number(4.0));
    engine.run_callbacks();
    assert_eq!(num(&engine, "x"), -4.0);
    assert_eq!(num(&engine, "y"), 9.0);
}

#[test]
fn test_rgb_and_rgba_in_code() {
    let mut engine = rml!(
        Node {
            id: root
            bool on: false
            number alpha: 0.25
            Rectangle {
                id: r
                color: {
                    if $.root.on { rgb(255, 0, 0) } else { rgba(0, 0, 0, 90) }
                }
                border_color: rgba(0, 0, 255, $.root.alpha)
            }
        }
    );
    assert_eq!(engine.get_color_property_of_node("r", "color", WHITE), Color::new(0.0, 0.0, 0.0, 90.0 / 255.0));
    assert_eq!(engine.get_color_property_of_node("r", "border_color", WHITE), Color::new(0.0, 0.0, 1.0, 0.25));
    engine.set_property_of_node("root", "on", AbstractValue::Bool(true));
    engine.set_property_of_node("root", "alpha", AbstractValue::Number(1.0));
    engine.run_callbacks();
    assert_eq!(engine.get_color_property_of_node("r", "color", WHITE), Color::new(1.0, 0.0, 0.0, 1.0));
    assert_eq!(engine.get_color_property_of_node("r", "border_color", WHITE), Color::new(0.0, 0.0, 1.0, 1.0));
}

#[test]
fn test_words_stay_words() {
    // `anchors`, `accepted_buttons`, `rendering`, `id` and `model` take words, not
    // expressions: `fill` is not a Rust value.
    let engine = rml!(
        Node {
            id: root
            Text {
                id: t
                anchors: top | left
                rendering: super
            }
            MouseArea {
                id: ma
                anchors: fill
                accepted_buttons: none
            }
        }
    );
    let s = |id: &str, p: &str| engine.get_string_property_of_node(id, p, String::new());
    assert_eq!(s("t", "anchors"), "top__left");
    assert_eq!(s("t", "rendering"), "super");
    assert_eq!(s("ma", "anchors"), "fill");
    assert_eq!(s("ma", "accepted_buttons"), "none");
}
