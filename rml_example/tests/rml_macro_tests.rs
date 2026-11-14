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
