// Regression tests for the bugs found by the 2026-12 audit (docs/AUDIT_2026-12.md).
//
// Each test asserts the CORRECT behaviour. Tests for bugs that are not fixed yet are
// marked `#[ignore = "..."]`; run them with `cargo test --test regression_tests -- --ignored`.
// Cases that must fail to compile live in tests/compile_errors/ (trybuild).
// No macroquad window is needed: RmlEngine::new() is a plain struct init.

use rml_core::prelude::*;
use rml_macros::rml;

fn helper(x: f32) -> f32 {
    x * 2.0
}

// ---------------------------------------------------------------------------
// Reactivity
// ---------------------------------------------------------------------------

#[test]
fn binding_chain_settles_in_one_run_callbacks() {
    let mut engine = rml!(
        Node {
            id: root
            number a: 1
            number b: { $.root.a * 2.0 }
            number c: { $.root.b * 2.0 }
        }
    );
    engine.run_callbacks();
    engine.set_property_of_node("root", "a", AbstractValue::Number(5.0));
    engine.run_callbacks(); // one "frame"
    assert_eq!(engine.get_number_property_of_node("root", "b", 0.0), 10.0, "b");
    assert_eq!(engine.get_number_property_of_node("root", "c", 0.0), 20.0, "c");
}

#[test]
fn binding_loop_does_not_hang() {
    // a and b depend on each other: run_callbacks must stop (and defer the rest).
    let mut engine = rml!(
        Node {
            id: root
            number a: { $.root.b + 1.0 }
            number b: { $.root.a + 1.0 }
        }
    );
    engine.run_callbacks();
    engine.set_property_of_node("root", "a", AbstractValue::Number(0.0));
    engine.run_callbacks();
    // The report names the properties involved.
    let report = engine.binding_loop().expect("loop reported");
    assert!(report.contains("root.a") && report.contains("root.b"), "{report}");
}

#[test]
fn binding_created_at_runtime() {
    // A handler can bind a property; `$` works inside the closure.
    let mut engine = rml!(
        Node {
            id: root
            number w: 10
            number v: 0
            on_ready: {
                engine.bind_property_of_node("root", "v", |engine| ($.root.w * 2.0).into());
            }
        }
    );
    engine.run_callbacks();
    assert_eq!(engine.get_number_property_of_node("root", "v", -1.0), 20.0);
    engine.set_property_of_node("root", "w", AbstractValue::Number(7.0));
    engine.run_callbacks();
    assert_eq!(engine.get_number_property_of_node("root", "v", -1.0), 14.0);
}

#[test]
fn repeater_template_root_binding_is_reactive() {
    let mut engine = rml!(
        Node {
            id: root
            Repeater {
                id: rep
                item_count: 2
                Rectangle {
                    id: item
                    number base: 1
                    width: { $.item.base * 10.0 }
                }
            }
        }
    );
    for _ in 0..3 {
        engine.run_callbacks();
    }
    assert_eq!(engine.get_number_property_of_node("item_0", "width", -1.0), 10.0, "initial");
    engine.set_property_of_node("item_0", "base", AbstractValue::Number(5.0));
    for _ in 0..3 {
        engine.run_callbacks();
    }
    assert_eq!(engine.get_number_property_of_node("item_0", "width", -1.0), 50.0);
}

#[test]
fn repeater_follows_its_item_count() {
    // `item_count` bound to a property: the items follow it, those kept stay as they are.
    let mut engine = rml!(
        Node {
            id: root
            number n: 3
            Repeater {
                id: rep
                item_count: $.root.n
                Rectangle {
                    id: item
                    number mark: 0
                }
            }
        }
    );
    engine.run_callbacks();
    let items = |engine: &RmlEngine| (0..10).filter(|i| engine.get_node_id(&format!("item_{i}")).is_some()).count();
    assert_eq!(items(&engine), 3, "initial");
    engine.set_property_of_node("item_1", "mark", AbstractValue::Number(7.0));
    engine.set_property_of_node("root", "n", AbstractValue::Number(5.0));
    engine.run_callbacks();
    assert_eq!(items(&engine), 5, "more");
    assert_eq!(engine.get_number_property_of_node("item_1", "mark", -1.0), 7.0, "kept");
    engine.set_property_of_node("root", "n", AbstractValue::Number(1.0));
    engine.run_callbacks();
    assert_eq!(items(&engine), 1, "fewer");
    assert!(engine.get_node_id("item_1").is_none());
    engine.set_property_of_node("root", "n", AbstractValue::Number(2.0));
    engine.run_callbacks();
    assert_eq!(engine.get_number_property_of_node("item_1", "mark", -1.0), 0.0, "created again");
}

#[test]
fn childrens_index_binding_is_reactive() {
    let mut engine = rml!(
        Node {
            id: root
            number total: { $.root.childrens[0].width }
            Node { id: c0  width: 10 }
        }
    );
    for _ in 0..3 {
        engine.run_callbacks();
    }
    assert_eq!(engine.get_number_property_of_node("root", "total", -1.0), 10.0, "initial");
    engine.set_property_of_node("c0", "width", AbstractValue::Number(99.0));
    for _ in 0..3 {
        engine.run_callbacks();
    }
    assert_eq!(engine.get_number_property_of_node("root", "total", -1.0), 99.0);
}

#[test]
fn assignment_replaces_the_binding() {
    // As in QML, an assignment in RML code (`=`, `+=`...) removes the binding of the
    // property it writes. The engine's setters keep it.
    let mut engine = rml!(
        Node {
            id: root
            number v: 1
            number w: { $.root.v * 2.0 }
            number h: { $.root.v * 3.0 }
            number k: { $.root.v * 4.0 }
            signal pin
            on_pin: {
                $.root.w = 50.0;
                $.root.h += 1.0;
                $.root.childrens[0].width = 7.0;
            }
            Node { id: c0  width: { $.root.v } }
        }
    );
    engine.run_callbacks();
    emit(&mut engine, "root", "pin");
    engine.run_callbacks();
    assert_eq!((num(&engine, "w"), num(&engine, "h")), (50.0, 4.0));
    engine.set_property_of_node("root", "k", AbstractValue::Number(0.0));
    engine.set_property_of_node("root", "v", AbstractValue::Number(10.0));
    engine.run_callbacks();
    assert_eq!(num(&engine, "w"), 50.0, "assigned");
    assert_eq!(num(&engine, "h"), 4.0, "compound assignment");
    assert_eq!(engine.get_number_property_of_node("c0", "width", -1.0), 7.0, "childrens[i]");
    assert_eq!(num(&engine, "k"), 40.0, "set by the engine: still bound");
}

// ---------------------------------------------------------------------------
// Engine
// ---------------------------------------------------------------------------

#[test]
fn nested_literal_z_index_marks_ancestors() {
    // Generated code creates the properties (z_index included) before attaching the
    // node to its parent: the overlay flag must be propagated by add_child too.
    let engine = rml!(
        Node {
            id: root
            Node {
                id: mid
                Rectangle { id: pop  z_index: 5 }
            }
        }
    );
    assert!(engine.get_node_by_id("mid").unwrap().has_overlay_descendant, "mid");
    assert!(engine.get_node_by_id("root").unwrap().has_overlay_descendant, "root");
}

#[test]
fn z_index_set_at_runtime_marks_ancestors() {
    let mut engine = rml!(
        Node {
            id: root
            Node {
                id: mid
                Rectangle { id: pop  z_index: 0 }
            }
        }
    );
    assert!(!engine.get_node_by_id("mid").unwrap().has_overlay_descendant);
    engine.set_property_of_node("pop", "z_index", AbstractValue::Number(3.0));
    assert!(engine.get_node_by_id("mid").unwrap().has_overlay_descendant, "mid");
    assert!(engine.get_node_by_id("root").unwrap().has_overlay_descendant, "root");
}

// ---------------------------------------------------------------------------
// Colors
// ---------------------------------------------------------------------------

#[test]
fn string_color_literal_is_converted() {
    // `color: "red"` used to be stored as a String and panicked when read as a color.
    let engine = rml!(
        Node {
            id: n
            color: "red"
            color bg_color: "#1e1e1e"
            color c3: "rgba(0, 0, 255, 0.5)"
        }
    );
    assert_eq!(engine.get_color_property_of_node("n", "color", WHITE), Color::new(1.0, 0.0, 0.0, 1.0));
    assert_eq!(engine.get_color_property_of_node("n", "bg_color", WHITE), Color::from_rgba(0x1e, 0x1e, 0x1e, 255));
    assert_eq!(engine.get_color_property_of_node("n", "c3", WHITE), Color::new(0.0, 0.0, 1.0, 0.5));
}

#[test]
fn string_value_read_as_color_does_not_panic() {
    let mut engine = rml!(
        Node { id: n  string s: "x" }
    );
    // Not a color: the default is returned.
    assert_eq!(engine.get_color_property_of_node("n", "s", WHITE), WHITE);
    engine.set_property_of_node("n", "s", AbstractValue::String("navy".into()));
    assert_eq!(engine.get_color_property_of_node("n", "s", WHITE), Color::from_rgba(0, 0, 128, 255));
}

#[test]
fn hex_colors_starting_with_digits() {
    // `#1e1e1e` / `#2e3440` are lexed as float literals and `#0000ff` as an int literal
    // whose digits were normalised: all three used to be rejected.
    let engine = rml!(
        Node {
            id: n
            color c1: #1e1e1e
            color c2: #2e3440
            color c3: #0000ff
            color c4: #f00
            color c5: #3c3c3f80
        }
    );
    assert_eq!(engine.get_color_property_of_node("n", "c1", WHITE), Color::from_rgba(0x1e, 0x1e, 0x1e, 255));
    assert_eq!(engine.get_color_property_of_node("n", "c2", WHITE), Color::from_rgba(0x2e, 0x34, 0x40, 255));
    assert_eq!(engine.get_color_property_of_node("n", "c3", WHITE), Color::from_rgba(0, 0, 255, 255));
    assert_eq!(engine.get_color_property_of_node("n", "c4", WHITE), Color::from_rgba(255, 0, 0, 255));
    assert_eq!(engine.get_color_property_of_node("n", "c5", WHITE), Color::from_rgba(0x3c, 0x3c, 0x3f, 0x80));
}

#[test]
fn rgba_integer_alpha_is_0_255() {
    // `rgba(0, 0, 0, 90)` used to give alpha = 90.0 (rendered opaque).
    let engine = rml!(
        Node {
            id: n
            color c1: rgba(0, 0, 0, 90)
            color c2: rgba(0, 0, 0, 255)
            color c3: rgba(0, 0, 0, 0.5)
        }
    );
    assert_eq!(engine.get_color_property_of_node("n", "c1", WHITE).a, 90.0 / 255.0);
    assert_eq!(engine.get_color_property_of_node("n", "c2", WHITE).a, 1.0);
    assert_eq!(engine.get_color_property_of_node("n", "c3", WHITE).a, 0.5);
}

#[test]
fn property_ids_never_collide() {
    let mut engine = RmlEngine::new();
    let p0 = engine.add_property(Property::new(AbstractValue::Number(1.0)));
    let p1 = engine.add_property(Property::new(AbstractValue::Number(2.0)));
    engine.remove_property(p0);
    let p2 = engine.add_property(Property::new(AbstractValue::Number(3.0)));
    assert_ne!(p2, p1, "new property reuses the id of a live one");
    assert_ne!(p2, p0, "new property gets the id of a removed one");
    assert!(engine.get_property(p0).is_none(), "a stale id resolves to nothing");
}

// ---------------------------------------------------------------------------
// Components
// ---------------------------------------------------------------------------

#[test]
fn listview_static_pool_size_is_respected() {
    // `$.x.pool_size` used to be rewritten to engine.virtual_pool_size(x), which is 0
    // inside ListView's on_ready -> the pool was always clamped to 5 rows.
    let engine = rml!(
        import "../rml_components"
        Node {
            id: root
            width: 400
            height: 400
            ListView {
                id: lv
                width: 400
                height: 400
                model: lv_model
                model.text: string
                item_height: 20
                pool_size: 20
                Rectangle {
                    id: lv_row
                    height: 20
                    Text { id: lv_txt  text: { $.lv.model.text } }
                }
            }
        }
    );
    assert_eq!(engine.virtual_pool_size("lv"), 20);
}

#[test]
fn text_field_follows_typing_after_an_assignment() {
    // CRUD fills its fields with `$.field.text = ...`. TextField copied what is typed into
    // `text` with a binding, which such an assignment now removes: typing was lost.
    let mut engine = rml!(
        import "../rml_components"
        Node {
            id: root
            signal fill
            on_fill: { $.field.text = "John"; }
            TextField { id: field }
        }
    );
    let text = |engine: &RmlEngine, id: &str| engine.get_string_property_of_node(id, "text", "?".to_string());
    engine.run_callbacks();
    emit(&mut engine, "root", "fill");
    engine.run_callbacks();
    assert_eq!(text(&engine, "field_input"), "John");
    // Typing: the component writes its input.
    engine.set_property_of_node("field_input", "text", AbstractValue::String("Johnny".into()));
    engine.run_callbacks();
    assert_eq!(text(&engine, "field"), "Johnny");
    emit(&mut engine, "root", "fill");
    engine.run_callbacks();
    assert_eq!(text(&engine, "field_input"), "John");
}

#[test]
fn a_component_function_comes_before_one_of_the_same_name() {
    // `$.f.focus()` called the `fn focus()` of the input. And the function kept its name,
    // unprefixed, when it started with the instance's id.
    let mut engine = rml!(
        import "../rml_components"
        Node {
            id: root
            number calls: 0
            signal go
            fn focus() { $.root.calls += 1.0; }
            on_go: {
                focus();
                $.f.focus();
            }
            TextField { id: f }
        }
    );
    emit(&mut engine, "root", "go");
    engine.run_callbacks();
    assert_eq!(engine.get_number_property_of_node("root", "calls", 0.0), 1.0);
    assert!(engine.get_bool_property_of_node("f_input", "focused", false));
}

#[test]
fn a_component_updating_itself_keeps_the_users_binding() {
    // Assignments written in a component file keep bindings, as Qt Quick's C++ controls
    // do: Flickable follows its scrollbar by assigning `content_y`, which the user bound.
    let mut engine = rml!(
        import "../rml_components"
        Node {
            id: root
            number target: 10
            Flickable {
                id: flick
                width: 100
                height: 100
                content_height: 1000
                content_y: { $.root.target }
            }
        }
    );
    let content_y = |engine: &RmlEngine| engine.get_number_property_of_node("flick", "content_y", -1.0);
    engine.run_callbacks();
    assert_eq!(content_y(&engine), 10.0);
    engine.set_property_of_node("flick_vscroll", "value", AbstractValue::Number(30.0));
    engine.run_callbacks();
    assert_eq!(content_y(&engine), 30.0, "Flickable's handler assigned content_y");
    engine.set_property_of_node("root", "target", AbstractValue::Number(70.0));
    engine.run_callbacks();
    assert_eq!(content_y(&engine), 70.0, "the user's binding is still there");
}

// ---------------------------------------------------------------------------
// `engine` injection in RML fns / handlers
// ---------------------------------------------------------------------------

#[test]
fn plain_rust_call_in_rml_fn_gets_no_engine() {
    // `helper(1.0);` used to become `helper(engine, 1.0)` (E0061).
    let mut engine = rml!(
        Node {
            id: root
            number v: 0
            fn set_v() { helper(1.0); $.root.v = 3.0; }
            on_ready: { $.root.set_v(); }
        }
    );
    engine.run_callbacks();
    assert_eq!(engine.get_number_property_of_node("root", "v", 0.0), 3.0);
}

#[test]
fn method_or_path_named_like_an_rml_fn_gets_no_engine() {
    // `list.clear()` used to become `list.clear(&mut engine)` because of `fn clear` (E0061).
    let mut engine = rml!(
        Node {
            id: root
            number v: 5
            number n: 3
            fn clear() { $.root.v = 100.0; }
            fn count() -> usize { $.root.n as usize }
            on_ready: {
                let mut list: Vec<i32> = vec![1, 2];
                list.clear();
                let mut other: Vec<i32> = vec![1];
                Vec::<i32>::clear(&mut other);
                let mut total = 0;
                for _ in 0..count() { total += 1; }
                $.root.v = (list.len() + other.len() + total) as f32;
            }
        }
    );
    engine.run_callbacks();
    assert_eq!(engine.get_number_property_of_node("root", "v", -1.0), 3.0);
}

#[test]
fn impure_fn_in_binding_compiles() {
    // `{ $.root.calc() }` with a fn using `$` used to fail with E0308: the initial
    // evaluation passed the owned `engine` where `&mut RmlEngine` was expected.
    let mut engine = rml!(
        Node {
            id: root
            number base: 1
            number w: { $.root.calc() }
            fn calc() -> f32 { $.root.base * 2.0 }
        }
    );
    engine.run_callbacks();
    assert_eq!(engine.get_number_property_of_node("root", "w", -1.0), 2.0);
}

#[test]
fn binding_through_fn_is_reactive() {
    let mut engine = rml!(
        Node {
            id: root
            number base: 1
            number w: { $.root.calc() }
            fn calc() -> f32 { $.root.base * 2.0 }
        }
    );
    engine.run_callbacks();
    engine.set_property_of_node("root", "base", AbstractValue::Number(7.0));
    engine.run_callbacks();
    assert_eq!(engine.get_number_property_of_node("root", "w", -1.0), 14.0);
}

#[test]
fn rml_fn_calling_an_impure_fn_by_bare_name() {
    // `twice` has no `$` but calls `count`, which needs `engine`: twice needs it too.
    let mut engine = rml!(
        Node {
            id: root
            number n: 3
            number v: 0
            fn count() -> f32 { $.root.n }
            fn twice() -> f32 { count() * 2.0 }
            on_ready: { $.root.v = $.root.twice(); }
        }
    );
    engine.run_callbacks();
    assert_eq!(engine.get_number_property_of_node("root", "v", -1.0), 6.0);
}

// ---------------------------------------------------------------------------
// Mouse events (dispatched without a window: geometry is set by hand)
// ---------------------------------------------------------------------------

fn place(engine: &mut RmlEngine, id: &str, x: f32, y: f32, w: f32, h: f32) {
    for (prop, v) in [("computed_x", x), ("computed_y", y), ("computed_width", w), ("computed_height", h)] {
        engine.set_property_of_node(id, prop, AbstractValue::Number(v));
    }
}

fn press(engine: &mut RmlEngine, button: MouseButton, x: f32, y: f32) {
    engine.set_mouse_position(x, y);
    engine.dispatch_events(&[SystemEvent::MouseDown { node_id: NodeId::default(), button, x, y }]);
    engine.run_callbacks();
}

fn release(engine: &mut RmlEngine, button: MouseButton, x: f32, y: f32) {
    engine.set_mouse_position(x, y);
    engine.dispatch_events(&[
        SystemEvent::MouseUp { node_id: NodeId::default(), button, x, y },
        SystemEvent::Click { node_id: NodeId::default(), button, x, y },
    ]);
    engine.run_callbacks();
}

fn move_to(engine: &mut RmlEngine, x: f32, y: f32) {
    engine.set_mouse_position(x, y);
    engine.dispatch_events(&[SystemEvent::MouseMove { node_id: NodeId::default(), x, y, delta_x: 1.0, delta_y: 0.0 }]);
    engine.run_callbacks();
}

fn two_areas() -> RmlEngine {
    let mut engine = rml!(
        Node {
            id: root
            number a_clicks: 0
            number b_clicks: 0
            number a_ups: 0
            number a_moves: 0
            number a_wheel: 0
            number b_wheel: 0
            MouseArea {
                id: a
                on_click: { $.root.a_clicks += 1.0; }
                on_mouse_up: { $.root.a_ups += 1.0; }
                on_mouse_move: { $.root.a_moves += 1.0; }
                on_mouse_wheel: { $.root.a_wheel += 1.0; }
            }
            MouseArea {
                id: b
                accepted_buttons: left | right
                on_click: { $.root.b_clicks += 1.0; }
                on_mouse_wheel: { $.root.b_wheel += 1.0; }
            }
        }
    );
    engine.run_callbacks();
    place(&mut engine, "a", 10.0, 10.0, 100.0, 100.0);
    place(&mut engine, "b", 200.0, 10.0, 100.0, 100.0);
    engine
}

fn num(engine: &RmlEngine, prop: &str) -> f32 {
    engine.get_number_property_of_node("root", prop, -1.0)
}

#[test]
fn click_respects_accepted_buttons() {
    // A right click used to activate any MouseArea (e.g. a Button).
    let mut engine = two_areas();
    press(&mut engine, MouseButton::Right, 50.0, 50.0);
    release(&mut engine, MouseButton::Right, 50.0, 50.0);
    assert_eq!(num(&engine, "a_clicks"), 0.0, "right click on a left-only area");
    press(&mut engine, MouseButton::Left, 50.0, 50.0);
    release(&mut engine, MouseButton::Left, 50.0, 50.0);
    assert_eq!(num(&engine, "a_clicks"), 1.0, "left click");
    press(&mut engine, MouseButton::Right, 250.0, 50.0);
    release(&mut engine, MouseButton::Right, 250.0, 50.0);
    assert_eq!(num(&engine, "b_clicks"), 1.0, "right click on `accepted_buttons: left | right`");
}

#[test]
fn click_needs_press_and_release_on_the_same_node() {
    // Pressing on a then releasing on b used to click b.
    let mut engine = two_areas();
    press(&mut engine, MouseButton::Left, 50.0, 50.0);
    release(&mut engine, MouseButton::Left, 250.0, 50.0);
    assert_eq!(num(&engine, "a_clicks"), 0.0);
    assert_eq!(num(&engine, "b_clicks"), 0.0);
}

#[test]
fn release_outside_reaches_the_pressed_node() {
    let mut engine = two_areas();
    press(&mut engine, MouseButton::Left, 50.0, 50.0);
    move_to(&mut engine, 500.0, 500.0);
    assert_eq!(num(&engine, "a_moves"), 1.0, "moves follow the pressed node (drag)");
    release(&mut engine, MouseButton::Left, 500.0, 500.0);
    assert_eq!(num(&engine, "a_ups"), 1.0, "release outside");
    move_to(&mut engine, 600.0, 500.0);
    assert_eq!(num(&engine, "a_moves"), 1.0, "no more moves once released");
}

#[test]
fn wheel_goes_to_the_hovered_node_only() {
    // The wheel used to be sent to every enabled MouseArea: all lists scrolled together.
    let mut engine = two_areas();
    engine.set_mouse_position(50.0, 50.0);
    engine.dispatch_events(&[SystemEvent::MouseWheel { node_id: NodeId::default(), delta_x: 0.0, delta_y: 1.0 }]);
    engine.run_callbacks();
    assert_eq!(num(&engine, "a_wheel"), 1.0);
    assert_eq!(num(&engine, "b_wheel"), 0.0);
}

#[test]
fn consume_flag_does_not_leak_to_the_next_event() {
    // A node consuming one kind of event (here the mouse moves) must not stop the next
    // event of the same frame at a node that lets that event through (`b`, on top of `a`).
    let mut engine = rml!(
        Node {
            id: root
            number a_downs: 0
            number b_downs: 0
            MouseArea {
                id: a
                consume_mouse_move: true
                on_mouse_down: { $.root.a_downs += 1.0; }
            }
            MouseArea {
                id: b
                consume_mouse_down: false
                on_mouse_down: { $.root.b_downs += 1.0; }
            }
        }
    );
    engine.run_callbacks();
    place(&mut engine, "a", 10.0, 10.0, 100.0, 100.0);
    place(&mut engine, "b", 10.0, 10.0, 100.0, 100.0);
    engine.set_mouse_position(50.0, 50.0);
    engine.dispatch_events(&[
        SystemEvent::MouseMove { node_id: NodeId::default(), x: 50.0, y: 50.0, delta_x: 1.0, delta_y: 0.0 },
        SystemEvent::MouseDown { node_id: NodeId::default(), button: MouseButton::Left, x: 50.0, y: 50.0 },
    ]);
    engine.run_callbacks();
    assert_eq!(num(&engine, "a_downs"), 1.0);
    assert_eq!(num(&engine, "b_downs"), 1.0);
}

// ---------------------------------------------------------------------------
// Node removal
// ---------------------------------------------------------------------------

#[test]
fn removed_nodes_free_their_properties() {
    let mut engine = rml!(
        Node {
            id: root
            Node {
                id: parent
                Rectangle { id: child  width: 10 }
            }
            Rectangle { id: kept  width: 20 }
        }
    );
    let child_width = engine.get_node_by_id("child").unwrap().get_property("width").unwrap();
    let parent_x = engine.get_node_by_id("parent").unwrap().get_property("x").unwrap();
    let nid = engine.get_node_id("parent").unwrap();
    engine.remove_node(nid);
    assert!(engine.get_node_by_id("child").is_none());
    assert!(engine.get_property(child_width).is_none(), "child property leaked");
    assert!(engine.get_property(parent_x).is_none(), "parent property leaked");
    assert_eq!(engine.get_number_property_of_node("kept", "width", -1.0), 20.0);
}

#[test]
fn node_ids_are_stable_and_never_reused() {
    // Removing a node used to shift the ids of every node created after it.
    let mut engine = rml!(
        Node {
            id: root
            Rectangle { id: a  width: 1 }
            Rectangle { id: b  width: 2 }
            Rectangle { id: c  width: 3 }
        }
    );
    let a = engine.get_node_id("a").unwrap();
    let c = engine.get_node_id("c").unwrap();
    engine.remove_node(a);
    assert_eq!(engine.get_node(c).map(|n| n.id.as_str()), Some("c"), "c kept its id");
    assert!(engine.get_node(a).is_none(), "a stale id resolves to nothing");
    let d = engine
        .add_node("d".to_string(), ItemTypeEnum::Rectangle, Default::default())
        .unwrap();
    assert_ne!(d, a, "the id of a removed node is not given to a new node");
    assert!(engine.get_node(a).is_none());
}

#[test]
fn handler_removing_a_hovered_node_mid_dispatch() {
    // The list of hovered nodes is computed before the handlers run. When a handler
    // removed a node, the shifted ids made the next deliveries hit the wrong nodes
    // (here `killer` ran twice). `killer` and `victim` let the press through to the nodes
    // below them.
    let mut engine = rml!(
        Node {
            id: root
            number b: 0
            number v: 0
            number k: 0
            MouseArea {
                id: bystander
                on_mouse_down: { $.root.b += 1.0; }
            }
            MouseArea {
                id: victim
                consume_mouse_down: false
                on_mouse_down: { $.root.v += 1.0; }
            }
            MouseArea {
                id: killer
                consume_mouse_down: false
                on_mouse_down: {
                    $.root.k += 1.0;
                    if let Some(n) = engine.get_node_id("victim") {
                        engine.remove_node(n);
                    }
                }
            }
        }
    );
    engine.run_callbacks();
    for id in ["bystander", "victim", "killer"] {
        place(&mut engine, id, 10.0, 10.0, 100.0, 100.0);
    }
    // The last created node is on top: killer, then victim, then bystander.
    press(&mut engine, MouseButton::Left, 50.0, 50.0);
    assert_eq!(num(&engine, "k"), 1.0, "killer once");
    assert_eq!(num(&engine, "v"), 0.0, "victim removed before its turn");
    assert_eq!(num(&engine, "b"), 1.0, "bystander still reached");
}

// ---------------------------------------------------------------------------
// Model-driven Repeater: rows created and removed at runtime
// ---------------------------------------------------------------------------

struct Names(Vec<String>);

impl RmlTableModel for Names {
    fn row_count(&self) -> usize {
        self.0.len()
    }
    fn col_count(&self) -> usize {
        1
    }
    fn data(&self, row: usize, _col: usize, role: &str) -> AbstractValue {
        match role {
            "name" => AbstractValue::String(self.0[row].clone()),
            _ => AbstractValue::Null,
        }
    }
    fn set_data(&mut self, row: usize, _col: usize, role: &str, value: AbstractValue) -> bool {
        if role != "name" {
            return false;
        }
        self.0[row] = value.to_string();
        true
    }
    fn insert_row(&mut self, at: usize, roles: &[(&str, AbstractValue)]) -> bool {
        let name = roles.iter().find(|(r, _)| *r == "name").map(|(_, v)| v.to_string());
        self.0.insert(at, name.unwrap_or_default());
        true
    }
    fn remove_row(&mut self, row: usize) -> bool {
        self.0.remove(row);
        true
    }
}

/// The text shown by each row of the `names` Repeater, in order.
fn shown_names(engine: &RmlEngine) -> Vec<String> {
    engine
        .get_children_str_ids_by_id("names")
        .unwrap_or_default()
        .iter()
        .map(|row| {
            let label = engine.get_children_str_ids_by_id(row).unwrap_or_default();
            engine.get_string_property_of_node(&label[0], "text", "?".to_string())
        })
        .collect()
}

/// Also covers a role called `name`: `model.name: string` used to become a `model_name`
/// property, the one that selects the Repeater's model, so the Repeater showed model
/// "string" (empty) instead of `names_model`.
#[test]
fn model_rows_inserted_and_removed() {
    let mut engine = rml!(
        Node {
            id: root
            Repeater {
                id: names
                model: names_model
                model.name: string
                Rectangle {
                    id: row
                    Text {
                        id: row_label
                        text: { $.names.model.name.clone() }
                    }
                }
            }
        }
    );
    let names = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
    engine.attach_table_model("names_model", Box::new(Names(names(&["a", "b", "c"]))));
    engine.run_callbacks();
    assert_eq!(shown_names(&engine), names(&["a", "b", "c"]));
    let nodes_before = engine.get_arena().len();

    engine.model_insert_row("names_model", &[("name", AbstractValue::String("d".into()))]);
    engine.run_callbacks();
    assert_eq!(shown_names(&engine), names(&["a", "b", "c", "d"]));

    engine.model_remove_row("names_model", 1);
    engine.run_callbacks();
    assert_eq!(shown_names(&engine), names(&["a", "c", "d"]));

    engine.model_remove_row("names_model", 0);
    engine.run_callbacks();
    assert_eq!(shown_names(&engine), names(&["c", "d"]));
    // Each row is a Rectangle and a Text: one row added, two removed, nothing left behind.
    assert_eq!(engine.get_arena().len(), nodes_before + 2 - 4);
}

/// `$.model.method(…)`: a model's rows from RML, by the name it is attached with. A
/// negative row (the `-1` of "no row") is no row, even for a model that indexes its rows
/// without checking them (`Names`).
#[test]
fn a_model_from_rml_by_its_name() {
    let mut engine = rml!(
        Node {
            id: root
            string first: ""
            string missing: "?"
            number count: 0
            signal edit
            on_edit: {
                $.names_model.add("name", "d");
                $.names_model.set(0, "name", "A");
                $.names_model.notify(0);
                $.names_model.remove(1);
                $.root.first = $.names_model.get(0, "name");
                $.root.missing = $.names_model.get(-1, "name");
                $.names_model.set(-1, "name", "x");
                $.names_model.notify(-1);
                $.names_model.remove(-1);
                $.root.count = $.names_model.row_count() as f32;
            }
            Repeater {
                id: names
                model: names_model
                model.name: string
                Rectangle {
                    id: row
                    Text {
                        id: row_label
                        text: { $.names.model.name.clone() }
                    }
                }
            }
        }
    );
    let names = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
    engine.attach_table_model("names_model", Box::new(Names(names(&["a", "b", "c"]))));
    engine.run_callbacks();
    emit(&mut engine, "root", "edit");
    engine.run_callbacks();
    assert_eq!(shown_names(&engine), names(&["A", "c", "d"]));
    let text = |id: &str| engine.get_string_property_of_node("root", id, "?".to_string());
    assert_eq!((text("first"), text("missing")), ("A".to_string(), String::new()));
    assert_eq!(engine.get_number_property_of_node("root", "count", 0.0), 3.0);
}

/// A ProxyModel between a model and a Repeater: its rows filtered and sorted, its items
/// following the source and what the filter reads, writes through it going to the source.
#[test]
fn a_proxy_model_filters_and_sorts_its_source() {
    let mut engine = rml!(
        Node {
            id: root
            string prefix: ""
            bool reversed: false
            string first: ""
            number source_row: -1
            signal edit
            on_edit: {
                $.root.first = $.names_view.get(0, "name");
                $.root.source_row = $.names_view.source_row(0);
                // To the source, shown if accepted.
                $.names_view.add("name", "bob");
                $.names_view.add("name", "zed");
            }
            signal rename
            on_rename: {
                // Row 0 of the proxy, in the source: it moves.
                $.names_view.set(0, "name", "bz");
                $.names_view.notify(0);
            }
            ProxyModel {
                id: names_view
                source: names_model
                model.name: string
                sort_descending: $.root.reversed
                filter: $.names_view.model.name.starts_with(&$.root.prefix)
                sort: $.names_view.model.name.clone()
            }
            Repeater {
                id: names
                model: names_view
                model.name: string
                Rectangle {
                    id: row
                    Text {
                        id: row_label
                        text: { $.names.model.name.clone() }
                    }
                }
            }
        }
    );
    let names = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
    engine.attach_table_model("names_model", Box::new(Names(names(&["carl", "bea", "anna", "ben"]))));
    engine.run_callbacks();
    assert_eq!(shown_names(&engine), names(&["anna", "bea", "ben", "carl"]));
    assert_eq!(engine.get_number_property_of_node("names_view", "count", 0.0), 4.0);

    engine.set_property_of_node("root", "prefix", "b".into());
    engine.run_callbacks();
    assert_eq!(shown_names(&engine), names(&["bea", "ben"]));
    engine.set_property_of_node("root", "reversed", true.into());
    engine.run_callbacks();
    assert_eq!(shown_names(&engine), names(&["ben", "bea"]));
    engine.set_property_of_node("root", "reversed", false.into());
    engine.run_callbacks();

    emit(&mut engine, "root", "edit");
    engine.run_callbacks();
    assert_eq!(engine.get_string_property_of_node("root", "first", String::new()), "bea");
    assert_eq!(engine.get_number_property_of_node("root", "source_row", 0.0), 1.0);
    assert_eq!(shown_names(&engine), names(&["bea", "ben", "bob"]));
    assert_eq!(engine.model_row_count("names_model"), 6);

    emit(&mut engine, "root", "rename");
    engine.run_callbacks();
    assert_eq!(shown_names(&engine), names(&["ben", "bob", "bz"]));
    assert_eq!(engine.model_get_cell("names_model", 1, 0, "name"), AbstractValue::String("bz".into()));

    engine.set_property_of_node("root", "prefix", "".into());
    engine.run_callbacks();
    assert_eq!(shown_names(&engine), names(&["anna", "ben", "bob", "bz", "carl", "zed"]));
}

#[test]
fn binding_waits_for_a_node_created_later() {
    // `names_0` (the first row) doesn't exist when the binding is created: the binding is
    // evaluated again when it appears, then follows its property, then its removal.
    let mut engine = rml!(
        Node {
            id: root
            string first: { engine.get_string_property_of_node("names_row_0", "name", "none".to_string()) }
            Repeater {
                id: names
                model: names_model
                model.name: string
                Rectangle { id: names_row }
            }
        }
    );
    let first = |engine: &RmlEngine| engine.get_string_property_of_node("root", "first", "?".to_string());
    engine.run_callbacks();
    assert_eq!(first(&engine), "none");
    let names = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
    engine.attach_table_model("names_model", Box::new(Names(names(&["a", "b"]))));
    engine.run_callbacks();
    assert_eq!(first(&engine), "a");
    engine.model_remove_row("names_model", 0);
    engine.run_callbacks();
    assert_eq!(first(&engine), "none", "row 0 removed (the next row keeps its own id)");
}

#[test]
fn removed_rows_free_their_bindings_and_callbacks() {
    let mut engine = rml!(
        Node {
            id: root
            Repeater {
                id: names
                model: names_model
                model.name: string
                Rectangle {
                    id: row
                    Text {
                        id: row_label
                        text: { $.names.model.name.clone() }
                    }
                    MouseArea {
                        id: row_area
                        on_click: { println!("{}", $.names.model.name); }
                    }
                }
            }
        }
    );
    let names = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
    engine.attach_table_model("names_model", Box::new(Names(names(&["a", "b", "c"]))));
    engine.run_callbacks();
    let (bindings, callbacks) = (engine.binding_count(), engine.callback_count());
    for i in 0..5 {
        engine.model_insert_row("names_model", &[("name", AbstractValue::String(format!("n{i}")))]);
        engine.model_remove_row("names_model", 0);
        engine.run_callbacks();
    }
    assert_eq!(engine.binding_count(), bindings, "bindings");
    assert_eq!(engine.callback_count(), callbacks, "callbacks");
    assert_eq!(shown_names(&engine).len(), 3);
}

#[test]
fn a_component_in_a_repeater_signals_its_own_item() {
    // The Button's MouseArea emits `click` on the Button (`emit(engine, $.root_btn_template.id, ..)`):
    // in a delegate, that id is the item's (`btn_1`), not the template's (`btn`).
    let mut engine = rml!(
        import "../rml_components"
        Node {
            id: root
            number clicked: -1
            Repeater {
                id: rep
                item_count: 3
                Button {
                    id: btn
                    on_click: { $.root.clicked = $.btn.index; }
                }
            }
        }
    );
    engine.run_callbacks();
    for i in 0..3 {
        // The Button's children: its Text, then its MouseArea.
        let children = engine.get_children_str_ids_by_id(&format!("btn_{i}")).expect("an item per index");
        let area = children.last().expect("the Button's MouseArea").clone();
        place(&mut engine, &area, 0.0, 50.0 * i as f32, 100.0, 40.0);
    }
    press(&mut engine, MouseButton::Left, 10.0, 60.0);
    release(&mut engine, MouseButton::Left, 10.0, 60.0);
    assert_eq!(num(&engine, "clicked"), 1.0);
}

#[test]
fn the_mouse_area_on_top_takes_the_click() {
    // As in QML: an area over another one (the OK button of the circles' dialog over the
    // canvas) takes the press and the click; the area below gets neither. It used to get
    // both: OK also added a circle.
    let mut engine = rml!(
        Node {
            id: root
            number below_downs: 0
            number below_clicks: 0
            number above_clicks: 0
            MouseArea {
                id: below
                on_mouse_down: { $.root.below_downs += 1.0; }
                on_click: { $.root.below_clicks += 1.0; }
            }
            MouseArea {
                id: above
                on_click: { $.root.above_clicks += 1.0; }
            }
        }
    );
    engine.run_callbacks();
    place(&mut engine, "below", 0.0, 0.0, 300.0, 300.0);
    place(&mut engine, "above", 10.0, 10.0, 100.0, 100.0);
    press(&mut engine, MouseButton::Left, 50.0, 50.0);
    release(&mut engine, MouseButton::Left, 50.0, 50.0);
    assert_eq!(num(&engine, "above_clicks"), 1.0);
    assert_eq!(num(&engine, "below_downs"), 0.0);
    assert_eq!(num(&engine, "below_clicks"), 0.0);
    // Outside the area on top, the area below gets the click.
    press(&mut engine, MouseButton::Left, 200.0, 200.0);
    release(&mut engine, MouseButton::Left, 200.0, 200.0);
    assert_eq!(num(&engine, "below_downs"), 1.0);
    assert_eq!(num(&engine, "below_clicks"), 1.0);
}

#[test]
fn an_area_can_let_the_clicks_through() {
    // `consume_mouse_down: false` lets the press and the click through; an area for the
    // wheel only declares `accepted_buttons: none` (ListView, TableView, Flickable).
    let mut engine = rml!(
        Node {
            id: root
            number below_clicks: 0
            number through_clicks: 0
            number wheel: 0
            MouseArea {
                id: below
                on_click: { $.root.below_clicks += 1.0; }
            }
            MouseArea {
                id: through
                consume_mouse_down: false
                on_click: { $.root.through_clicks += 1.0; }
            }
            MouseArea {
                id: wheel_only
                accepted_buttons: none
                consume_mouse_wheel: true
                on_mouse_wheel: { $.root.wheel += 1.0; }
            }
        }
    );
    engine.run_callbacks();
    for id in ["below", "through", "wheel_only"] {
        place(&mut engine, id, 0.0, 0.0, 100.0, 100.0);
    }
    press(&mut engine, MouseButton::Left, 50.0, 50.0);
    release(&mut engine, MouseButton::Left, 50.0, 50.0);
    assert_eq!(num(&engine, "through_clicks"), 1.0);
    assert_eq!(num(&engine, "below_clicks"), 1.0);
    engine.dispatch_events(&[SystemEvent::MouseWheel { node_id: NodeId::default(), delta_x: 0.0, delta_y: 1.0 }]);
    engine.run_callbacks();
    assert_eq!(num(&engine, "wheel"), 1.0);
}

/// The string ids of the enabled MouseAreas and TextEdits under the point, the one drawn on
/// top first.
fn ids_at(engine: &mut RmlEngine, x: f32, y: f32) -> Vec<String> {
    let nodes = engine.nodes_at(x, y);
    nodes.into_iter().filter_map(|n| engine.get_node(n).map(|node| node.id.clone())).collect()
}

#[test]
fn the_area_drawn_on_top_gets_the_mouse_first() {
    // The nodes under the mouse were taken in creation order (and by z): a node created
    // later but placed earlier in the tree (a Repeater's row, a node added at run time) got
    // the mouse before the nodes drawn over it. They are now taken in drawing order.
    let mut engine = rml!(
        Node {
            id: root
            number late_clicks: 0
            number top_clicks: 0
            Node { id: early }
            MouseArea {
                id: top
                on_click: { $.root.top_clicks += 1.0; }
            }
        }
    );
    engine.run_callbacks();
    // Created after `top`, but in `early`: drawn below `top`.
    let early = engine.get_node_id("early").unwrap();
    let late = engine.create_node("late".to_string(), ItemTypeEnum::MouseArea).unwrap();
    engine.add_child(early, late);
    let cb = engine.add_callback(|engine| {
        let clicks = engine.get_number_property_of_node("root", "late_clicks", 0.0);
        engine.set_property_of_node("root", "late_clicks", AbstractValue::Number(clicks + 1.0));
    });
    engine.add_event_handler(EventType::Click, "late", cb);
    place(&mut engine, "late", 0.0, 0.0, 100.0, 100.0);
    place(&mut engine, "top", 0.0, 0.0, 100.0, 100.0);
    assert_eq!(ids_at(&mut engine, 50.0, 50.0), ["top", "late"]);
    press(&mut engine, MouseButton::Left, 50.0, 50.0);
    release(&mut engine, MouseButton::Left, 50.0, 50.0);
    assert_eq!((num(&engine, "top_clicks"), num(&engine, "late_clicks")), (1.0, 0.0));
}

#[test]
fn an_overlay_gets_the_mouse_outside_the_clip_of_its_parent() {
    // An overlay (z_index > 0) is drawn above the rest and outside the clipping of its
    // ancestors, but its part outside a clipped parent (a popup sticking out of a list)
    // could not be clicked.
    let mut engine = rml!(
        Node {
            id: root
            Rectangle {
                id: clipper
                clip: true
                MouseArea { id: inside }
                Rectangle {
                    id: popup
                    z_index: 1
                    MouseArea { id: in_popup }
                }
            }
            MouseArea { id: after }
        }
    );
    engine.run_callbacks();
    place(&mut engine, "clipper", 0.0, 0.0, 100.0, 100.0);
    for id in ["inside", "popup", "in_popup"] {
        place(&mut engine, id, 50.0, 50.0, 100.0, 100.0);
    }
    place(&mut engine, "after", 0.0, 0.0, 200.0, 200.0);
    assert_eq!(ids_at(&mut engine, 75.0, 75.0), ["in_popup", "after", "inside"]);
    // Outside the clip, only what is drawn there.
    assert_eq!(ids_at(&mut engine, 125.0, 125.0), ["in_popup", "after"]);
}

#[test]
fn hidden_or_disabled_areas_get_no_mouse() {
    let mut engine = rml!(
        Node {
            id: root
            Node {
                id: group
                MouseArea { id: area }
            }
        }
    );
    engine.run_callbacks();
    place(&mut engine, "area", 0.0, 0.0, 100.0, 100.0);
    assert_eq!(ids_at(&mut engine, 50.0, 50.0), ["area"]);
    engine.set_property_of_node("group", "visible", AbstractValue::Bool(false));
    assert!(ids_at(&mut engine, 50.0, 50.0).is_empty(), "hidden parent");
    engine.set_property_of_node("group", "visible", AbstractValue::Bool(true));
    engine.set_property_of_node("group", "enabled", AbstractValue::Bool(false));
    assert!(ids_at(&mut engine, 50.0, 50.0).is_empty(), "disabled parent");
}

#[test]
fn a_removed_node_gets_no_more_window_events() {
    let mut engine = rml!(
        Node {
            id: root
            number resizes: 0
            Node {
                id: watcher
                on_window_resize: { $.root.resizes += 1.0; }
            }
            Node {
                id: other
                on_window_resize: { $.root.resizes += 10.0; }
            }
        }
    );
    engine.run_callbacks();
    let resize = [SystemEvent::WindowResize { node_id: NodeId::default(), width: 640.0, height: 480.0 }];
    engine.dispatch_events(&resize);
    engine.run_callbacks();
    assert_eq!(num(&engine, "resizes"), 11.0);
    let watcher = engine.get_node_id("watcher").unwrap();
    engine.remove_node(watcher);
    engine.dispatch_events(&resize);
    engine.run_callbacks();
    assert_eq!(num(&engine, "resizes"), 21.0);
}

#[test]
fn a_click_unfocuses_the_text_input_except_at_the_end_of_a_drag() {
    let mut engine = rml!(
        Node {
            id: root
            TextEdit { id: input }
            MouseArea {
                id: area
                bool is_dragging: false
            }
        }
    );
    engine.run_callbacks();
    place(&mut engine, "area", 0.0, 0.0, 100.0, 100.0);
    let focused = |engine: &RmlEngine| engine.get_bool_property_of_node("input", "focused", false);
    engine.set_property_of_node("input", "focused", AbstractValue::Bool(true));
    engine.set_focused_node("input");
    // A MouseArea still dragging (the mouse released outside of it): the input keeps the
    // focus, and nothing is dragging any more.
    engine.set_property_of_node("area", "is_dragging", AbstractValue::Bool(true));
    press(&mut engine, MouseButton::Left, 50.0, 50.0);
    release(&mut engine, MouseButton::Left, 50.0, 50.0);
    assert!(focused(&engine), "kept at the end of a drag");
    assert!(!engine.get_bool_property_of_node("area", "is_dragging", true));
    // A click elsewhere: the input loses the focus.
    press(&mut engine, MouseButton::Left, 50.0, 50.0);
    release(&mut engine, MouseButton::Left, 50.0, 50.0);
    assert!(!focused(&engine));
    assert_eq!(engine.get_event_manager().get_focused_node(), None);
}

// ---------------------------------------------------------------------------
// Keyboard (dispatched without a window: the events of one frame by hand)
// ---------------------------------------------------------------------------

fn text_field() -> RmlEngine {
    let mut engine = rml!(
        import "../rml_components"
        Node {
            id: root
            TextField { id: field }
        }
    );
    engine.run_callbacks();
    engine
}

fn set_text(engine: &mut RmlEngine, text: &str, cursor: f32) {
    engine.set_property_of_node("field_input", "text", AbstractValue::String(text.into()));
    engine.set_property_of_node("field_input", "cursor_pos", AbstractValue::Number(cursor));
    engine.set_property_of_node("field_input", "selection_anchor", AbstractValue::Number(cursor));
    engine.run_callbacks();
    engine.set_focused_node("field_input");
}

/// The events of a key pressed in this frame, with the modifiers held at its press.
fn key_press(key: KeyCode, mods: KeyMods) -> [SystemEvent; 2] {
    [
        SystemEvent::KeyPressed { node_id: NodeId::default(), key, mods },
        SystemEvent::KeyDown { node_id: NodeId::default(), key, mods },
    ]
}

fn field_text(engine: &RmlEngine) -> String {
    engine.get_string_property_of_node("field", "text", "?".to_string())
}

#[test]
fn quick_ctrl_a_backspace_then_typing() {
    // In the cells editor, Ctrl+A, Backspace, 9 gave "a9": a key pressed and released
    // within one frame had no KeyDown (Backspace lost), and Ctrl was read once released
    // (no select all, and the 'a' typed). Each key down of the frame now has a KeyDown,
    // with the modifiers held at its press.
    let mut engine = text_field();
    set_text(&mut engine, "12", 2.0);
    let ctrl = KeyMods { ctrl: true, ..Default::default() };
    let mut frame = Vec::new();
    frame.extend(key_press(KeyCode::LeftControl, KeyMods::default()));
    frame.extend(key_press(KeyCode::A, ctrl));
    engine.dispatch_events(&frame);
    engine.run_callbacks();
    engine.dispatch_events(&key_press(KeyCode::Backspace, KeyMods::default()));
    engine.run_callbacks();
    engine.dispatch_events(&[SystemEvent::CharInput { node_id: NodeId::default(), ch: '9' }]);
    engine.run_callbacks();
    assert_eq!(field_text(&engine), "9");
}

#[test]
fn shift_left_selects_one_character() {
    // The key handler of TextField runs once per key down; it handled every key at each
    // run: with Shift held, Shift+Left moved twice (and Ctrl+V pasted twice).
    let mut engine = text_field();
    set_text(&mut engine, "abc", 3.0);
    let shift = KeyMods { shift: true, ..Default::default() };
    let mut frame = vec![SystemEvent::KeyDown { node_id: NodeId::default(), key: KeyCode::LeftShift, mods: shift }];
    frame.extend(key_press(KeyCode::Left, shift));
    engine.dispatch_events(&frame);
    engine.run_callbacks();
    let num = |prop| engine.get_number_property_of_node("field_input", prop, -1.0);
    assert_eq!((num("cursor_pos"), num("selection_anchor")), (2.0, 3.0));
}

#[test]
fn text_goes_to_the_focused_text_edit_only() {
    // The characters typed and Enter go to the focused TextEdit when it is enabled.
    let mut engine = rml!(
        Node {
            id: root
            string typed: ""
            number submits: 0
            TextEdit {
                id: input
                on_char_input: {
                    if let Some(SystemEvent::CharInput { ch, .. }) = engine.current_event {
                        $.root.typed = format!("{}{}", $.root.typed, ch);
                    }
                }
                on_submit: { $.root.submits += 1.0; }
            }
            Node { id: other }
        }
    );
    engine.run_callbacks();
    let typed = |engine: &RmlEngine| engine.get_string_property_of_node("root", "typed", "?".to_string());
    let frame = [
        SystemEvent::CharInput { node_id: NodeId::default(), ch: 'x' },
        SystemEvent::Submit { node_id: NodeId::default() },
    ];
    // No focus: dropped.
    engine.dispatch_events(&frame);
    engine.run_callbacks();
    assert_eq!((typed(&engine).as_str(), num(&engine, "submits")), ("", 0.0));
    engine.set_focused_node("input");
    engine.dispatch_events(&frame);
    engine.run_callbacks();
    assert_eq!((typed(&engine).as_str(), num(&engine, "submits")), ("x", 1.0));
    // Disabled: dropped.
    engine.set_property_of_node("input", "enabled", AbstractValue::Bool(false));
    engine.dispatch_events(&frame);
    engine.run_callbacks();
    assert_eq!((typed(&engine).as_str(), num(&engine, "submits")), ("x", 1.0));
}

// ---------------------------------------------------------------------------
// Layout (without a window: no Text, measured with macroquad's fonts)
// ---------------------------------------------------------------------------

fn geometry(engine: &RmlEngine, id: &str) -> (f32, f32, f32, f32) {
    let get = |prop| engine.get_number_property_of_node(id, prop, f32::NAN);
    (get("computed_x"), get("computed_y"), get("computed_width"), get("computed_height"))
}

#[test]
fn layout_places_by_anchors_and_margins() {
    let mut engine = rml!(
        Node {
            id: root
            anchors: fill
            Rectangle {
                id: filled
                anchors: fill
                margins: 10
            }
            Rectangle {
                id: corner
                anchors: right | bottom
                width: 50
                height: 20
                right_margin: 5
                bottom_margin: 5
            }
            Rectangle {
                id: centered
                anchors: center
                width: 100
                height: 40
                margins: 7
            }
        }
    );
    engine.run_callbacks();
    engine.layout((400.0, 300.0));
    assert_eq!(geometry(&engine, "root"), (0.0, 0.0, 400.0, 300.0));
    assert_eq!(geometry(&engine, "filled"), (10.0, 10.0, 380.0, 280.0));
    assert_eq!(geometry(&engine, "corner"), (345.0, 275.0, 50.0, 20.0));
    // `center` alone: no margin.
    assert_eq!(geometry(&engine, "centered"), (150.0, 130.0, 100.0, 40.0));
    // The window grows: laid out again.
    engine.layout((500.0, 300.0));
    assert_eq!(geometry(&engine, "corner"), (445.0, 275.0, 50.0, 20.0));
}

#[test]
fn anchors_set_at_run_time_are_followed() {
    let mut engine = rml!(
        Node {
            id: root
            anchors: fill
            Rectangle {
                id: box1
                width: 50
                height: 20
            }
        }
    );
    engine.run_callbacks();
    engine.layout((400.0, 300.0));
    assert_eq!(geometry(&engine, "box1"), (0.0, 0.0, 50.0, 20.0));
    engine.set_property_of_node("box1", "anchors", AbstractValue::String("right__bottom".into()));
    engine.layout((400.0, 300.0));
    assert_eq!(geometry(&engine, "box1"), (350.0, 280.0, 50.0, 20.0));
}

#[test]
fn a_column_stacks_its_children() {
    // The size of a Column comes from the last geometry of its children: it settles at the
    // next frames, the children being centered in it.
    let mut engine = rml!(
        Node {
            id: root
            anchors: fill
            Column {
                id: col
                spacing: 5
                Rectangle { id: first  width: 40 height: 10 }
                Rectangle { id: second width: 20 height: 30 }
            }
        }
    );
    engine.run_callbacks();
    for _ in 0..4 {
        engine.layout((400.0, 300.0));
    }
    assert_eq!(geometry(&engine, "col"), (0.0, 0.0, 40.0, 45.0));
    assert_eq!(geometry(&engine, "first"), (0.0, 0.0, 40.0, 10.0));
    assert_eq!(geometry(&engine, "second"), (10.0, 15.0, 20.0, 30.0));
    // A Column positions its children without rewriting their anchors.
    assert_eq!(engine.get_string_property_of_node("second", "anchors", "?".into()), "");
}

#[test]
fn a_binding_on_a_geometry_settles_in_the_same_layout() {
    // `computed_*` are written by the layout; the bindings that read them are evaluated
    // before drawing, and the tree laid out again: no frame shows the old value.
    let mut engine = rml!(
        Node {
            id: root
            anchors: fill
            Rectangle {
                id: a
                anchors: fill
                margins: 10
            }
            Rectangle {
                id: b
                height: 10
                width: { $.a.computed_width / 2.0 }
                x: { $.a.computed_x + $.a.computed_width - $.b.computed_width }
            }
        }
    );
    engine.run_callbacks();
    engine.layout((400.0, 300.0));
    assert_eq!(geometry(&engine, "b"), (200.0, 0.0, 190.0, 10.0));
    assert!(engine.layout_loop().is_none());
}

#[test]
fn a_layout_that_never_settles_is_reported() {
    // The width of `w` follows its own computed width, plus one: it grows at each layout.
    let mut engine = rml!(
        Node {
            id: root
            anchors: fill
            Rectangle {
                id: w
                height: 10
                width: { $.w.computed_width + 1.0 }
            }
        }
    );
    engine.run_callbacks();
    for _ in 0..3 {
        engine.layout((400.0, 300.0));
    }
    assert!(engine.layout_loop().is_some_and(|report| report.contains("layout loop")));
}

// ---------------------------------------------------------------------------
// Loader
// ---------------------------------------------------------------------------

/// Labels, one per row (role `label`).
struct Labels(Vec<&'static str>);

impl RmlTableModel for Labels {
    fn row_count(&self) -> usize {
        self.0.len()
    }
    fn col_count(&self) -> usize {
        1
    }
    fn data(&self, row: usize, _: usize, role: &str) -> AbstractValue {
        match role {
            "label" => AbstractValue::String(self.0[row].to_string()),
            _ => AbstractValue::Null,
        }
    }
}

fn set_bool(engine: &mut RmlEngine, node: &str, name: &str, value: bool) {
    engine.set_property_of_node(node, name, AbstractValue::Bool(value));
    engine.run_callbacks();
}

fn text_of(engine: &RmlEngine, node: &str, name: &str) -> String {
    engine.get_string_property_of_node(node, name, "?".to_string())
}

#[test]
fn a_loader_creates_its_page_while_active() {
    let mut engine = rml!(
        import "tests/loader_pages"
        Node {
            id: root
            bool shown: false
            string seen: $.page.title
            number opened: 0
            Loader {
                id: loader
                active: $.root.shown
                on_loaded: { $.root.opened += 1.0; $.page.open("first"); }
                Page { id: page }
            }
        }
    );
    engine.run_callbacks();
    assert!(engine.get_node_id("page").is_none());
    assert_eq!(text_of(&engine, "root", "seen"), "");
    assert!(!engine.get_bool_property_of_node("loader", "loaded", true));

    set_bool(&mut engine, "root", "shown", true);
    assert!(engine.get_bool_property_of_node("loader", "loaded", false));
    // `on_loaded` ran after the page's own `on_ready`; a binding outside follows the page.
    assert_eq!(text_of(&engine, "page", "title"), "ready, first");
    assert_eq!(text_of(&engine, "page_label", "text"), "ready, first");
    assert_eq!(text_of(&engine, "root", "seen"), "ready, first");

    // Unloaded, then loaded again: a new page.
    engine.set_property_of_node("page", "title", AbstractValue::String("changed".into()));
    set_bool(&mut engine, "root", "shown", false);
    assert!(engine.get_node_id("page").is_none() && engine.get_node_id("page_label").is_none());
    assert_eq!(text_of(&engine, "root", "seen"), "");
    set_bool(&mut engine, "root", "shown", true);
    assert_eq!(text_of(&engine, "root", "seen"), "ready, first");
    assert_eq!(engine.get_number_property_of_node("root", "opened", 0.0), 2.0);
}

#[test]
fn a_page_loaded_again_and_again_leaves_nothing_behind() {
    let mut engine = rml!(
        import "../rml_components"
        Node {
            id: root
            bool shown: false
            Loader {
                id: loader
                active: $.root.shown
                Node {
                    id: page
                    ListView {
                        id: list
                        width: 100
                        height: 100
                        model: names
                        model.label: string
                        item_height: 20
                        pool_size: 6
                        Text { id: item  text: $.list.model.label }
                    }
                    Repeater {
                        id: rep
                        model: names
                        model.label: string
                        Text { id: rep_item  text: $.rep.model.label }
                    }
                    TextField { id: field }
                    Timer { id: tick  on_tick: {} }
                }
            }
        }
    );
    engine.attach_table_model("names", Box::new(Labels(vec!["a", "b", "c"])));
    engine.run_callbacks();
    let count = |engine: &RmlEngine| (engine.get_flat_children_str_ids_by_id("root").len(), engine.callback_count(), engine.binding_count());
    let empty = count(&engine);
    set_bool(&mut engine, "root", "shown", true);
    let full = count(&engine);
    assert!(full.1 > empty.1 && full.2 > empty.2);
    for _ in 0..100 {
        set_bool(&mut engine, "root", "shown", false);
        assert_eq!(count(&engine), empty);
        set_bool(&mut engine, "root", "shown", true);
        assert_eq!(count(&engine), full);
    }
    // The model attached before the page is shown, and followed.
    assert_eq!(engine.get_number_property_of_node("list", "_total_rows", 0.0), 3.0);
    assert_eq!(text_of(&engine, "item_1", "text"), "b");
    assert_eq!(text_of(&engine, "rep_item_2", "text"), "c");
    assert_eq!(engine.get_childrens_ids("rep").len(), 3);
    // Attached while the page is unloaded.
    set_bool(&mut engine, "root", "shown", false);
    engine.attach_table_model("names", Box::new(Labels(vec!["z"])));
    set_bool(&mut engine, "root", "shown", true);
    assert_eq!(text_of(&engine, "item_0", "text"), "z");
    assert_eq!(engine.get_childrens_ids("rep").len(), 1);
}

#[test]
fn a_page_can_unload_itself_and_hold_a_loader() {
    let mut engine = rml!(
        Node {
            id: root
            width: 200
            height: 200
            bool shown: true
            bool inner: true
            Loader {
                id: outer
                active: $.root.shown
                Node {
                    id: page
                    MouseArea { id: close_area  width: 100  height: 100  on_click: { $.root.shown = false; } }
                    Loader { id: nested  active: $.root.inner  Rectangle { id: deep } }
                }
            }
        }
    );
    engine.run_callbacks();
    assert!(engine.get_node_id("deep").is_some());
    set_bool(&mut engine, "root", "inner", false);
    assert!(engine.get_node_id("deep").is_none() && engine.get_node_id("page").is_some());
    set_bool(&mut engine, "root", "inner", true);
    engine.layout((200.0, 200.0));
    press(&mut engine, MouseButton::Left, 50.0, 50.0);
    release(&mut engine, MouseButton::Left, 50.0, 50.0);
    engine.run_callbacks();
    assert!(engine.get_node_id("page").is_none() && engine.get_node_id("deep").is_none());
    set_bool(&mut engine, "root", "shown", true);
    assert!(engine.get_node_id("deep").is_some());
}

#[test]
#[cfg(debug_assertions)]
fn using_a_page_not_loaded_is_reported() {
    let mut engine = rml!(
        import "tests/loader_pages"
        Node {
            id: root
            bool shown: false
            number write: 0
            number call: 0
            string seen: $.page.title
            on_write_changed: $.page.title = "lost"
            on_call_changed: $.page.open("lost")
            Loader { id: loader  active: $.root.shown  Page { id: page } }
        }
    );
    engine.run_callbacks();
    // A binding may read it.
    assert!(!engine.not_loaded_reported("loader"));
    for name in ["write", "call"] {
        engine.set_property_of_node("root", name, AbstractValue::Number(1.0));
        engine.run_callbacks();
        assert!(engine.not_loaded_reported("loader"), "{name}");
        set_bool(&mut engine, "root", "shown", true);
        assert!(!engine.not_loaded_reported("loader"));
        set_bool(&mut engine, "root", "shown", false);
    }
}

// ---------------------------------------------------------------------------
// Translation
// ---------------------------------------------------------------------------

#[test]
fn the_texts_follow_the_language() {
    let mut engine = rml!(
        import "../rml_components"
        Node {
            id: root
            number count: 1
            string lines: tr("{n} lignes", n: $.root.count)
            string named: tr("{who} : {what}", who: double($.root.count), what: tr("rien"))
            fn double(x: f32) -> f32 { $.root.count + x }
            fn title() -> String { tr("rien") }
            string from_fn: title()
            Popup { id: popup  confirm_label: tr("rien") }
        }
    );
    let texts = |engine: &RmlEngine| {
        [("root", "lines"), ("root", "named"), ("root", "from_fn"), ("popup", "confirm_label"), ("popup", "cancel_label")]
            .map(|(node, name)| text_of(engine, node, name))
    };
    assert_eq!(texts(&engine), ["1 lignes", "2 : rien", "rien", "rien", "Annuler"]);
    let en = "\"rien\" = \"nothing\"\n\"Annuler\" = \"Cancel\"\n\"{who} : {what}\" = \"{what}: {who}\"\n\
              \"{n} lignes\" = { one = \"{n} line\", other = \"{n} lines\" }";
    engine.add_language("en", en).unwrap();
    engine.set_language("en");
    engine.run_callbacks();
    assert_eq!(texts(&engine), ["1 line", "nothing: 2", "nothing", "nothing", "Cancel"]);
    engine.set_property_of_node("root", "count", AbstractValue::Number(3.0));
    engine.run_callbacks();
    assert_eq!(texts(&engine)[0], "3 lines");
    engine.set_language("");
    engine.run_callbacks();
    assert_eq!(texts(&engine)[..2], ["3 lignes", "6 : rien"]);
}

#[test]
fn a_text_has_a_translation_by_context() {
    let mut engine = rml!(
        Node {
            id: root
            string time: tr("Temps")
            string weather: tr("Temps", context: "météo")
            string other: tr("Temps", context: "sport")
        }
    );
    engine.add_language("en", "\"Temps\" = \"Time\"\n[\"@météo\"]\n\"Temps\" = \"Weather\"").unwrap();
    engine.set_language("en");
    engine.run_callbacks();
    assert_eq!(["time", "weather", "other"].map(|name| text_of(&engine, "root", name)), ["Time", "Weather", "Time"]);
}

// ---------------------------------------------------------------------------
// Focus with Tab
// ---------------------------------------------------------------------------

fn press_key(engine: &mut RmlEngine, key: KeyCode, shift: bool) {
    engine.dispatch_events(&key_press(key, KeyMods { shift, ..Default::default() }));
    engine.run_callbacks();
}

fn focused_id(engine: &RmlEngine) -> String {
    let node = engine.get_event_manager().get_focused_node().and_then(|node| engine.get_node(node));
    node.map(|node| node.id.clone()).unwrap_or_default()
}

#[test]
fn tab_goes_through_the_fields_and_the_buttons() {
    let mut engine = rml!(
        import "../rml_components"
        Node {
            id: root
            number clicks: 0
            bool dialog: false
            TextField { id: first  text: "abc" }
            Button { id: hidden  visible: false }
            Node { id: off  enabled: false  Button { id: disabled } }
            CheckBox { id: check  on_change: $.check.checked = !$.check.checked }
            TextField { id: out  tab_stop: false }
            Button { id: button  on_click: { $.root.clicks += 1.0; $.root.dialog = true; } }
            Popup {
                id: popup
                visible: $.root.dialog
                on_confirm: $.root.dialog = false
                TextField { id: name }
            }
        }
    );
    engine.run_callbacks();
    let tab = |engine: &mut RmlEngine, shift| {
        press_key(engine, KeyCode::Tab, shift);
        focused_id(engine)
    };
    assert_eq!(tab(&mut engine, false), "first_input");
    // Its text selected, to be typed over.
    assert!(engine.get_bool_property_of_node("first", "focused", false));
    assert_eq!(engine.get_number_property_of_node("first_input", "cursor_pos", 0.0), 3.0);
    assert!(engine.get_bool_property_of_node("first_input", "has_selection", false));
    assert_eq!(tab(&mut engine, false), "check");
    assert!(!engine.get_bool_property_of_node("first", "focused", true));
    press_key(&mut engine, KeyCode::Space, false);
    assert!(engine.get_bool_property_of_node("check", "checked", false));
    assert_eq!(tab(&mut engine, false), "button");
    assert!(engine.get_bool_property_of_node("button", "focused", false));
    assert_eq!(tab(&mut engine, false), "first_input");
    assert_eq!(tab(&mut engine, true), "button");

    // The button opens the dialog: a second Enter doesn't press it behind.
    press_key(&mut engine, KeyCode::Enter, false);
    press_key(&mut engine, KeyCode::Enter, false);
    assert_eq!(engine.get_number_property_of_node("root", "clicks", 0.0), 1.0);
    assert_eq!(focused_id(&engine), "");
    // Tab stays in it.
    let stops: Vec<String> = (0..4).map(|_| tab(&mut engine, false)).collect();
    assert_eq!(stops, ["popup_cancel_bg", "popup_confirm_bg", "name_input", "popup_cancel_bg"]);
    tab(&mut engine, false);
    press_key(&mut engine, KeyCode::Enter, false);
    assert!(!engine.get_bool_property_of_node("root", "dialog", true));
    assert_eq!(tab(&mut engine, false), "first_input");
}

#[test]
fn a_node_that_is_no_tab_stop_keeps_the_tab_key() {
    let mut engine = rml!(
        Node {
            id: root
            number tabs: 0
            Node { id: grid  on_key_pressed: if get_key_event!(engine) == Some(KeyCode::Tab) { $.root.tabs += 1.0; } }
            TextEdit { id: input }
        }
    );
    engine.set_focused_node("grid");
    press_key(&mut engine, KeyCode::Tab, false);
    assert_eq!(focused_id(&engine), "grid");
    assert_eq!(engine.get_number_property_of_node("root", "tabs", 0.0), 1.0);
    // Ctrl+Tab is not the engine's.
    engine.set_focused_node("input");
    let ctrl = KeyMods { ctrl: true, ..Default::default() };
    engine.dispatch_events(&key_press(KeyCode::Tab, ctrl));
    assert_eq!(focused_id(&engine), "input");
}

#[test]
fn the_arrows_move_the_current_row_of_a_list() {
    struct Rows(usize);
    impl RmlTableModel for Rows {
        fn row_count(&self) -> usize { self.0 }
        fn col_count(&self) -> usize { 1 }
        fn data(&self, row: usize, _col: usize, _role: &str) -> AbstractValue { AbstractValue::String(format!("row {row}")) }
    }
    let mut engine = rml!(
        import "../rml_components"
        Node {
            id: root
            width: 200
            height: 200
            number changes: 0
            number activated: -1
            signal show_last
            on_show_last: $.list.current = 19.0
            ListView {
                id: list
                width: 100
                height: 100
                model: rows
                model.label: string
                item_height: 20
                pool_size: 7
                tab_stop: true
                on_current_changed: $.root.changes += 1.0
                on_activate: $.root.activated = $.list.current
                Rectangle {
                    id: item
                    string label: $.list.model.label
                    width: 100
                    height: 20
                    MouseArea { anchors: fill  on_click: $.list.choose($.item.row) }
                }
            }
        }
    );
    engine.attach_table_model("rows", Box::new(Rows(20)));
    engine.run_callbacks();
    engine.layout((200.0, 200.0));
    let state = |engine: &RmlEngine| (engine.get_number_property_of_node("list", "current", 0.0), engine.get_number_property_of_node("list", "content_y", 0.0));
    press_key(&mut engine, KeyCode::Tab, false);
    assert_eq!(focused_id(&engine), "list");
    // Nothing to activate yet.
    press_key(&mut engine, KeyCode::Enter, false);
    assert_eq!(num(&engine, "activated"), -1.0);
    press_key(&mut engine, KeyCode::Down, false);
    assert_eq!(state(&engine), (0.0, 0.0));
    press_key(&mut engine, KeyCode::Up, false);
    assert_eq!(state(&engine), (0.0, 0.0));
    // The list scrolls to the row, as little as needed.
    press_key(&mut engine, KeyCode::PageDown, false);
    assert_eq!(state(&engine), (5.0, 20.0));
    press_key(&mut engine, KeyCode::Up, false);
    assert_eq!(state(&engine), (4.0, 20.0));
    press_key(&mut engine, KeyCode::Enter, false);
    assert_eq!(num(&engine, "activated"), 4.0);
    press_key(&mut engine, KeyCode::End, false);
    press_key(&mut engine, KeyCode::Down, false);
    assert_eq!(state(&engine), (19.0, 300.0));
    press_key(&mut engine, KeyCode::Home, false);
    assert_eq!(state(&engine), (0.0, 0.0));
    assert_eq!(num(&engine, "changes"), 5.0);
    // A row the app makes current is shown too.
    emit(&mut engine, "root", "show_last");
    engine.run_callbacks();
    assert_eq!(state(&engine), (19.0, 300.0));
    // A click on a row: the arrows go on from it.
    engine.set_focused_node("");
    engine.layout((200.0, 200.0));
    press(&mut engine, MouseButton::Left, 50.0, 30.0);
    release(&mut engine, MouseButton::Left, 50.0, 30.0);
    assert_eq!((focused_id(&engine).as_str(), state(&engine)), ("list", (16.0, 300.0)));
    press_key(&mut engine, KeyCode::Down, false);
    assert_eq!(state(&engine), (17.0, 300.0));
    // The focus frame fades out where it is, then in around the new row.
    let frame = |engine: &RmlEngine| ["row", "opacity"].map(|prop| engine.get_number_property_of_node("list_focus_frame", prop, -9.0));
    let after = |engine: &mut RmlEngine, seconds: f64| { let now = engine.now(); engine.advance_animations(now + seconds); };
    for _ in 0..3 { after(&mut engine, 1.0); }
    assert_eq!(frame(&engine), [17.0, 1.0]);
    press_key(&mut engine, KeyCode::Up, false);
    after(&mut engine, 0.05);
    let [row, opacity] = frame(&engine);
    assert!(row == 17.0 && opacity > 0.0 && opacity < 1.0, "{row} {opacity}");
    after(&mut engine, 1.0);
    assert_eq!(frame(&engine), [16.0, 0.0]);
    after(&mut engine, 0.05);
    let [row, opacity] = frame(&engine);
    assert!(row == 16.0 && opacity > 0.0 && opacity < 1.0, "{row} {opacity}");
    after(&mut engine, 1.0);
    assert_eq!(frame(&engine), [16.0, 1.0]);
    // Without the animations it is there at once.
    engine.set_animations_enabled(false);
    press_key(&mut engine, KeyCode::Up, false);
    assert_eq!(frame(&engine), [15.0, 1.0]);
    engine.set_focused_node("");
    engine.run_callbacks();
    assert_eq!(frame(&engine), [15.0, 0.0]);
}

/// A table of texts that can be written: the roles `label` and `value`.
struct Texts(Vec<Vec<String>>);

impl RmlTableModel for Texts {
    fn row_count(&self) -> usize { self.0.len() }
    fn col_count(&self) -> usize { self.0[0].len() }
    fn data(&self, row: usize, col: usize, _role: &str) -> AbstractValue { AbstractValue::String(self.0[row][col].clone()) }
    fn set_data(&mut self, row: usize, col: usize, _role: &str, value: AbstractValue) -> bool {
        self.0[row][col] = value.to_string();
        true
    }
}

fn texts(rows: &[&[&str]]) -> Box<Texts> {
    Box::new(Texts(rows.iter().map(|row| row.iter().map(|text| text.to_string()).collect()).collect()))
}

#[test]
fn a_combo_box_is_used_with_the_keyboard() {
    let mut engine = rml!(
        import "../rml_components"
        Node {
            id: root
            number changes: 0
            ComboBox { id: combo  model_name: "langs"  selected: "Go"  on_change: $.root.changes += 1.0 }
            Button { id: next }
        }
    );
    engine.attach_table_model("langs", texts(&[&["Rust"], &["Go"], &["Zig"]]));
    engine.run_callbacks();
    let state = |engine: &RmlEngine| (engine.get_bool_property_of_node("combo", "open", false), text_of(engine, "combo", "selected"));
    let press = |engine: &mut RmlEngine, key| press_key(engine, key, false);
    press(&mut engine, KeyCode::Tab);
    assert_eq!(focused_id(&engine), "combo");
    // Escape leaves the choice as it was.
    for key in [KeyCode::Enter, KeyCode::Down] { press(&mut engine, key); }
    assert!(state(&engine).0);
    press(&mut engine, KeyCode::Escape);
    assert_eq!(state(&engine), (false, "Go".to_string()));
    // It opens on the text selected.
    for key in [KeyCode::Space, KeyCode::Down, KeyCode::Down, KeyCode::Enter] { press(&mut engine, key); }
    assert_eq!(state(&engine), (false, "Zig".to_string()));
    assert_eq!((engine.get_number_property_of_node("combo", "selected_index", -1.0), num(&engine, "changes")), (2.0, 1.0));
    // Tab closes it.
    press(&mut engine, KeyCode::Down);
    assert!(state(&engine).0);
    press(&mut engine, KeyCode::Tab);
    assert_eq!((focused_id(&engine), state(&engine).0), ("next".to_string(), false));
}

#[test]
fn a_slider_is_moved_with_the_keyboard() {
    let mut engine = rml!(
        import "../rml_components"
        Node {
            id: root
            number changes: 0
            Slider { id: slider  min: 10  max: 30  value: 20  on_change: $.root.changes += 1.0 }
            Slider { id: fine  key_step: 0.5  max: 2 }
        }
    );
    engine.run_callbacks();
    let value = |engine: &RmlEngine, id: &str| engine.get_number_property_of_node(id, "value", -1.0);
    press_key(&mut engine, KeyCode::Tab, false);
    assert_eq!(focused_id(&engine), "slider");
    let expected = [(KeyCode::Right, 21.0), (KeyCode::Up, 22.0), (KeyCode::Left, 21.0), (KeyCode::PageDown, 16.0), (KeyCode::PageUp, 21.0), (KeyCode::End, 30.0), (KeyCode::Right, 30.0), (KeyCode::Home, 10.0), (KeyCode::Down, 10.0)];
    for (key, to) in expected {
        press_key(&mut engine, key, false);
        assert_eq!(value(&engine, "slider"), to, "{key:?}");
    }
    // Nothing changed at the ends.
    assert_eq!(num(&engine, "changes"), 7.0);
    press_key(&mut engine, KeyCode::Tab, false);
    press_key(&mut engine, KeyCode::Right, false);
    assert_eq!(value(&engine, "fine"), 0.5);
}

#[test]
fn a_date_is_chosen_with_the_keyboard() {
    let mut engine = rml!(
        import "../rml_components"
        Node { id: root  DatePicker { id: date  _year: 2027  _month: 12  _cursor: 1 } }
    );
    engine.run_callbacks();
    let mut choose = |keys: &[(KeyCode, bool)]| {
        for &(key, shift) in keys.iter().chain(&[(KeyCode::Enter, false)]) { press_key(&mut engine, key, shift); }
        text_of(&engine, "date", "text")
    };
    let [left, right, up, down, page_up, page_down, end] =
        [KeyCode::Left, KeyCode::Right, KeyCode::Up, KeyCode::Down, KeyCode::PageUp, KeyCode::PageDown, KeyCode::End].map(|key| (key, false));
    assert_eq!(choose(&[(KeyCode::Tab, false)]), "01.12.2027");
    assert_eq!(choose(&[right, down]), "09.12.2027");
    assert_eq!(choose(&[end, right]), "01.01.2028");
    assert_eq!(choose(&[left]), "31.12.2027");
    // The last day of a shorter month, of a leap year.
    assert_eq!(choose(&[page_down, page_down]), "29.02.2028");
    assert_eq!(choose(&[(KeyCode::PageUp, true)]), "28.02.2027");
    assert_eq!(choose(&[down]), "07.03.2027");
    assert_eq!(choose(&[up, page_up]), "28.01.2027");
    assert_eq!(choose(&[page_up]), "28.12.2026");
}

// ---------------------------------------------------------------------------
// Animations
// ---------------------------------------------------------------------------

#[test]
fn the_shadow_of_a_rectangle_is_animated_and_read_without_types() {
    let mut engine = rml!(
        Node {
            id: root
            bool raised: false
            Rectangle {
                id: card
                shadow_blur: if $.root.raised { 20.0 } else { 0.0 }
                animate shadow_blur: 100 linear
                shadow_color: if $.root.raised { Color::new(0.0, 0.0, 0.0, 1.0) } else { Color::new(0.0, 0.0, 0.0, 0.0) }
                animate shadow_color: 100 linear
            }
            Rectangle {
                id: same
                shadow_y: $.card.shadow_blur / 2.0
                shadow_color: $.card.shadow_color
            }
        }
    );
    engine.layout((100.0, 100.0));
    engine.advance_animations(1.0);
    engine.set_property_of_node("root", "raised", AbstractValue::Bool(true));
    engine.run_callbacks();
    engine.advance_animations(1.05);
    for (node, prop, expected) in [("card", "shadow_blur", 10.0), ("same", "shadow_y", 5.0)] {
        assert!((engine.get_number_property_of_node(node, prop, -1.0) - expected).abs() < 0.01, "{node}");
    }
    for node in ["card", "same"] {
        assert!((engine.get_color_property_of_node(node, "shadow_color", RED).a - 0.5).abs() < 0.01, "{node}");
    }
}

#[test]
fn an_animated_property_goes_to_the_value_of_its_binding() {
    let mut engine = rml!(
        Node {
            id: root
            bool open: false
            number speed: 100
            on_ready: $.root.open = true

            Rectangle {
                id: menu
                width: if $.root.open { 200.0 } else { 0.0 }
                animate width: $.root.speed linear
                color: if $.root.open { rgb(0, 0, 0) } else { rgb(255, 255, 255) }
                animate color: 50 + 50 ease_in_out
                opacity: 1
                animate opacity: 100 linear
                height: 10

                // Follows the width shown.
                Rectangle { id: inside  width: $.menu.width / 2.0 }
            }
            Repeater {
                id: items
                item_count: 2
                Rectangle { id: item  x: if $.root.open { 10.0 } else { 0.0 }  animate x: 100 linear }
            }
        }
    );
    let number = |engine: &RmlEngine, id: &str, prop: &str| engine.get_number_property_of_node(id, prop, -1.0);
    engine.layout((400.0, 300.0));
    // What `on_ready` changed is not animated.
    assert_eq!(number(&engine, "menu", "width"), 200.0);

    engine.set_property_of_node("root", "open", AbstractValue::Bool(false));
    engine.run_callbacks();
    assert_eq!(number(&engine, "menu", "width"), 200.0);
    engine.advance_animations(0.05);
    assert_eq!(number(&engine, "menu", "width"), 100.0);
    assert_eq!(number(&engine, "inside", "width"), 50.0);
    assert_eq!(engine.get_color_property_of_node("menu", "color", RED).r, 0.5);
    assert_eq!((number(&engine, "item_0", "x"), number(&engine, "item_1", "x")), (5.0, 5.0));
    engine.advance_animations(0.1);
    assert_eq!(number(&engine, "menu", "width"), 0.0);
    assert!(!engine.is_animating());

    // An assignment is animated too.
    engine.assign_property_of_node("menu", "opacity", AbstractValue::Number(0.0));
    engine.advance_animations(0.15);
    assert!((number(&engine, "menu", "opacity") - 0.5).abs() < 0.001);
}

#[test]
fn typed_property_without_value_gets_the_default() {
    let engine = rml!(
        Node {
            id: n
            string name
            number count
            bool flag
            Rectangle { id: child }
        }
    );
    assert_eq!(engine.get_string_property_of_node("n", "name", "?".into()), "");
    assert_eq!(engine.get_number_property_of_node("n", "count", -1.0), 0.0);
    assert!(!engine.get_bool_property_of_node("n", "flag", true));
    assert!(engine.get_node_id("child").is_some());
}

/// An instance's handler of a change or a signal runs after the component's own, instead of
/// replacing it; a `return` in the component's doesn't skip the instance's.
#[test]
fn component_and_instance_handlers_both_run() {
    let mut engine = rml!(
        import "tests/chain_components"
        Node {
            id: root
            number seen: 0
            number pings: 0
            Watched {
                id: w
                on_value_changed: $.root.seen += 1.0
                on_ping: $.root.pings += 1.0
            }
        }
    );
    engine.run_callbacks();
    engine.set_property_of_node("w", "value", AbstractValue::Number(3.0));
    engine.run_callbacks();
    engine.set_property_of_node("w", "value", AbstractValue::Number(-1.0));
    engine.run_callbacks();
    emit(&mut engine, "w", "ping");
    engine.run_callbacks();
    let number = |node: &str, prop: &str| engine.get_number_property_of_node(node, prop, -100.0);
    assert_eq!(number("w", "seen"), 1.0, "the component's: the second change returns early");
    assert_eq!(number("root", "seen"), 2.0, "the instance's: both changes");
    assert_eq!(number("w", "pings"), 1.0);
    assert_eq!(number("root", "pings"), 1.0);
}

// ---------------------------------------------------------------------------
// Analysis of 2026-12-22: nested Repeaters, item ids, model rows, NaN, ListView scroll
// ---------------------------------------------------------------------------

/// A Repeater in the delegate of another: its items are `{id}_{outer}_{inner}`, and their
/// bindings read the nodes of the item around them. It used to panic when created: the
/// inner Repeater looked for the node `inner` instead of `inner_0`.
#[test]
fn nested_repeaters() {
    let mut engine = rml!(
        Node {
            id: root
            number rows: 2
            Repeater {
                id: outer
                item_count: $.root.rows
                Node {
                    id: row
                    number base: 100
                    Repeater {
                        id: inner
                        item_count: 3
                        Rectangle {
                            id: cell
                            width: { $.row.base + $.cell.index }
                            Repeater {
                                id: deep
                                item_count: 2
                                Rectangle { id: dot  width: { $.cell.width + $.row.base + $.dot.index } }
                            }
                        }
                    }
                }
            }
        }
    );
    engine.run_callbacks();
    let width = |engine: &RmlEngine, id: &str| engine.get_number_property_of_node(id, "width", -1.0);
    let count = |engine: &RmlEngine, prefix: &str| {
        engine.get_arena().id_to_node_id.keys().filter(|id| id.starts_with(prefix)).count()
    };
    assert_eq!((count(&engine, "row_"), count(&engine, "inner_"), count(&engine, "cell_"), count(&engine, "dot_")), (2, 2, 6, 12));
    assert_eq!(width(&engine, "cell_1_2"), 102.0);
    assert_eq!(width(&engine, "dot_1_2_1"), 203.0);
    // A change in one outer item reaches its own inner items only.
    engine.set_property_of_node("row_1", "base", AbstractValue::Number(200.0));
    engine.run_callbacks();
    assert_eq!(width(&engine, "cell_1_2"), 202.0);
    assert_eq!(width(&engine, "cell_0_2"), 102.0);
    assert_eq!(width(&engine, "dot_1_2_1"), 403.0);
    // An outer item removed takes its inner items with it.
    engine.set_property_of_node("root", "rows", AbstractValue::Number(1.0));
    engine.run_callbacks();
    assert_eq!((count(&engine, "row_"), count(&engine, "cell_"), count(&engine, "dot_")), (1, 3, 6));
    engine.set_property_of_node("root", "rows", AbstractValue::Number(3.0));
    engine.run_callbacks();
    assert_eq!((count(&engine, "cell_"), count(&engine, "dot_")), (9, 18));
    assert_eq!(width(&engine, "dot_2_0_1"), 100.0 + 100.0 + 1.0);
}

/// A model that refuses a row: `insert_row` and `remove_row` return false.
struct Fixed(Vec<String>);

impl RmlTableModel for Fixed {
    fn row_count(&self) -> usize {
        self.0.len()
    }
    fn col_count(&self) -> usize {
        1
    }
    fn data(&self, row: usize, _col: usize, _role: &str) -> AbstractValue {
        // Indexes without checking: a row the engine thinks it has panics.
        AbstractValue::String(self.0[row].clone())
    }
}

/// A row the model refuses changes nothing: the engine used to create its item anyway, and
/// read a row the model doesn't have.
#[test]
fn a_row_refused_by_the_model_changes_nothing() {
    let mut engine = rml!(
        Node {
            id: root
            Repeater {
                id: names
                model: fixed
                model.name: string
                Rectangle {
                    id: row
                    Text { id: row_label  text: { $.names.model.name.clone() } }
                }
            }
        }
    );
    engine.attach_table_model("fixed", Box::new(Fixed(vec!["a".into(), "b".into()])));
    engine.run_callbacks();
    engine.model_insert_row("fixed", &[("name", AbstractValue::String("c".into()))]);
    engine.run_callbacks();
    assert!(!engine.model_insert_row_at("fixed", 0, &[("name", AbstractValue::String("c".into()))]));
    engine.model_remove_row("fixed", 0);
    engine.run_callbacks();
    assert_eq!(engine.get_children_count_by_id("names"), 2);
    assert_eq!(shown_names(&engine), ["a", "b"]);
}

/// Names shared with the test, which changes them and then says how (`model_rows_*`).
#[derive(Clone, Default)]
struct SharedNames(std::sync::Arc<std::sync::Mutex<Vec<String>>>);

impl RmlTableModel for SharedNames {
    fn row_count(&self) -> usize {
        self.0.lock().unwrap().len()
    }
    fn col_count(&self) -> usize {
        1
    }
    fn data(&self, row: usize, _col: usize, _role: &str) -> AbstractValue {
        AbstractValue::String(self.0.lock().unwrap()[row].clone())
    }
    fn insert_row(&mut self, at: usize, roles: &[(&str, AbstractValue)]) -> bool {
        let name = roles.first().map(|(_, v)| v.to_string()).unwrap_or_default();
        self.0.lock().unwrap().insert(at, name);
        true
    }
    fn remove_row(&mut self, row: usize) -> bool {
        self.0.lock().unwrap().remove(row);
        true
    }
}

/// The rows inserted, removed or changed in the middle of a model: the items show the rows
/// in order, each with its `row`. Only the rows touched are read again (the items before
/// an insertion keep theirs).
#[test]
fn model_rows_changed_in_the_middle() {
    let mut engine = rml!(
        Node {
            id: root
            Repeater {
                id: names
                model: shared
                model.name: string
                Rectangle {
                    id: row
                    Text { id: row_label  text: { format!("{}{}", $.names.model.name, $.row.row) } }
                }
            }
        }
    );
    let names = SharedNames::default();
    *names.0.lock().unwrap() = ["a", "b", "c", "d"].map(String::from).to_vec();
    engine.attach_table_model("shared", Box::new(names.clone()));
    engine.run_callbacks();
    assert_eq!(shown_names(&engine), ["a0", "b1", "c2", "d3"]);

    // Inserted through the engine, before row 1.
    assert!(engine.model_insert_row_at("shared", 1, &[("name", AbstractValue::String("x".into()))]));
    engine.run_callbacks();
    assert_eq!(shown_names(&engine), ["a0", "x1", "b2", "c3", "d4"]);

    // Removed by the app, then said.
    names.0.lock().unwrap().drain(1..3);
    engine.model_rows_removed("shared", 1, 2);
    engine.run_callbacks();
    assert_eq!(shown_names(&engine), ["a0", "c1", "d2"]);

    // Changed in place.
    names.0.lock().unwrap()[1] = "C".into();
    engine.model_rows_changed("shared", 1, 1);
    engine.run_callbacks();
    assert_eq!(shown_names(&engine), ["a0", "C1", "d2"]);

    // Removed through the engine: the items after it are renumbered.
    engine.model_remove_row("shared", 0);
    engine.run_callbacks();
    assert_eq!(shown_names(&engine), ["C0", "d1"]);

    // Said wrong (more rows than the model lost): read again entirely.
    names.0.lock().unwrap().push("e".into());
    engine.model_rows_removed("shared", 0, 1);
    engine.run_callbacks();
    assert_eq!(shown_names(&engine), ["C0", "d1", "e2"]);
}

/// A property set again to NaN does not change: its watchers are not called again.
#[test]
fn nan_set_again_is_no_change() {
    let mut engine = rml!(
        Node {
            id: root
            number k: 0
            number hits: 0
            number b: { $.root.k * 0.0 + f32::NAN }
            on_b_changed: $.root.hits += 1.0
        }
    );
    engine.run_callbacks();
    let before = engine.get_number_property_of_node("root", "hits", -1.0);
    engine.set_property_of_node("root", "k", AbstractValue::Number(1.0));
    engine.run_callbacks();
    assert_eq!(engine.get_number_property_of_node("root", "hits", -1.0), before);
    assert_ne!(AbstractValue::Number(f32::NAN), AbstractValue::Number(1.0));
}

/// A ListView scrolled to the bottom that loses rows scrolls back up to its new bottom:
/// it used to keep its offset, a gap under the last row.
#[test]
fn list_view_scrolled_to_the_bottom_follows_rows_removed() {
    let mut engine = rml!(
        import "../rml_components"
        Node {
            id: root
            width: 200
            height: 200
            ListView {
                id: list
                width: 100
                height: 100
                model: shared
                model.name: string
                item_height: 20
                pool_size: 7
                Rectangle { id: item  string label: $.list.model.name  width: 100  height: 20 }
            }
        }
    );
    let names = SharedNames::default();
    *names.0.lock().unwrap() = (0..20).map(|i| i.to_string()).collect();
    engine.attach_table_model("shared", Box::new(names));
    engine.run_callbacks();
    engine.layout((200.0, 200.0));
    engine.run_callbacks();
    let content_y = |engine: &RmlEngine| engine.get_number_property_of_node("list", "content_y", -1.0);
    engine.set_property_of_node("list", "content_y", AbstractValue::Number(300.0));
    engine.virtual_list_scroll("list", 300.0);
    engine.run_callbacks();
    assert_eq!(content_y(&engine), 300.0);
    for _ in 0..5 {
        engine.model_remove_row("shared", 0);
    }
    engine.run_callbacks();
    // 15 rows of 20 in a view of 100.
    assert_eq!(content_y(&engine), 200.0);
    for _ in 0..13 {
        engine.model_remove_row("shared", 0);
    }
    engine.run_callbacks();
    assert_eq!(content_y(&engine), 0.0);
}

/// `$.instance.node.prop`: a node of a component instance by its path, read, written and
/// followed by a binding; `$.this.node.prop` inside the component. A property of the same
/// name as a node comes first.
#[test]
fn node_paths_in_component_instances() {
    let mut engine = rml!(
        import "tests/path_components"
        Node {
            id: root
            number header_h: $.p.header.height * 2.0
            string title: $.p.header.title.text.clone()
            number body: $.p.body
            number length: 0
            signal rename
            on_rename: {
                $.p.header.title.text = "renamed".to_string();
                $.p.header.height += 1.0;
                $.root.length = $.p.title_length();
            }
            Panel { id: p }
        }
    );
    engine.run_callbacks();
    let num = |engine: &RmlEngine, prop: &str| engine.get_number_property_of_node("root", prop, -1.0);
    assert_eq!(num(&engine, "header_h"), 40.0);
    assert_eq!(engine.get_string_property_of_node("root", "title", String::new()), "title");
    assert_eq!(num(&engine, "body"), 7.0);
    emit(&mut engine, "root", "rename");
    engine.run_callbacks();
    assert_eq!(engine.get_string_property_of_node("p_header_title", "text", String::new()), "renamed");
    assert_eq!(engine.get_string_property_of_node("root", "title", String::new()), "renamed");
    assert_eq!(num(&engine, "header_h"), 42.0);
    assert_eq!(num(&engine, "length"), 7.0);
}

/// The same id in different branches (`p { status }`, `q { status }`): each node gets its own
/// id for the engine, and the `$` syntax finds them by their path in the tree, through the
/// nodes in between (`Column`); `$.status` alone is the nearest one to the code.
#[test]
fn same_id_in_different_branches_by_path() {
    let mut engine = rml!(
        Node {
            id: root
            number sum: $.p.status.value + $.q.status.value
            number deep: $.root.q.status.value
            signal bump
            on_bump: {
                $.root.p.status.value = $.p.status.value + 5.0;
                $.q.status.value += 1.0;
            }
            Node {
                id: p
                number seen: $.status.value
                Node { id: status  number value: 1 }
            }
            Node {
                id: q
                Column {
                    Node { id: status  number value: 10 }
                    Text { id: label  text: format!("{}", $.status.value) }
                }
            }
        }
    );
    engine.run_callbacks();
    let num = |engine: &RmlEngine, node: &str, prop: &str| engine.get_number_property_of_node(node, prop, -1.0);
    assert_eq!((num(&engine, "p_status", "value"), num(&engine, "q_status", "value")), (1.0, 10.0));
    assert_eq!(num(&engine, "root", "sum"), 11.0);
    assert_eq!(num(&engine, "root", "deep"), 10.0);
    assert_eq!(num(&engine, "p", "seen"), 1.0, "`$.status` in p: p's");
    emit(&mut engine, "root", "bump");
    engine.run_callbacks();
    assert_eq!((num(&engine, "p_status", "value"), num(&engine, "q_status", "value")), (6.0, 11.0));
    assert_eq!(num(&engine, "root", "sum"), 17.0);
    assert_eq!(num(&engine, "p", "seen"), 6.0);
    assert_eq!(engine.get_string_property_of_node("label", "text", String::new()), "11", "`$.status` in q: q's");
}

/// A component instance with the same id in two branches: its nodes and its functions
/// follow the id it gets (`a_panel_header`, `a_panel_title_length`).
#[test]
fn same_instance_id_in_different_branches() {
    let mut engine = rml!(
        import "tests/path_components"
        Node {
            id: root
            string titles: format!("{} {}", $.a.panel.header.title.text, $.b.panel.header.title.text)
            number length: 0
            signal rename
            on_rename: {
                $.b.panel.header.title.text = "longer".to_string();
                $.root.length = $.b.panel.title_length() + $.a.panel.title_length();
            }
            Node { id: a  Panel { id: panel } }
            Node { id: b  Panel { id: panel } }
        }
    );
    engine.run_callbacks();
    assert_eq!(engine.get_string_property_of_node("root", "titles", String::new()), "title title");
    emit(&mut engine, "root", "rename");
    engine.run_callbacks();
    assert_eq!(engine.get_string_property_of_node("root", "titles", String::new()), "title longer");
    assert_eq!(engine.get_number_property_of_node("root", "length", -1.0), 11.0);
    assert!(engine.get_node_id("a_panel_header_title").is_some());
}

/// `parent` and `this` in a path: `$.root.n1.n2.parent.n3` goes up from `n2` to `n1`, then
/// down to its `n3`; `$.this.n5.parent.parent.n0` from the node the code is in.
#[test]
fn parent_and_this_in_paths() {
    let mut engine = rml!(
        Node {
            id: root
            number up: $.root.n1.n2.parent.n3.value
            number back: $.n1.n2.parent.value
            Node {
                id: n1
                number value: 1
                Node { id: n2  number value: 2 }
                Node { id: n3  number value: 3 }
            }
            Node {
                id: m
                number value: 4
                Node { id: n0  number value: 40 }
                Node {
                    id: n4
                    number seen: $.this.n5.parent.parent.n0.value
                    signal bump
                    on_bump: $.this.n5.parent.parent.n0.value += 1.0
                    Node { id: n5 }
                }
            }
            // The same id in two branches, then up and down again.
            Node { id: p  number value: 7  Node { id: status } }
            Node { id: q  number value: 8  Node { id: status } }
            number pq: $.p.status.parent.value * 10.0 + $.q.status.parent.value
        }
    );
    engine.run_callbacks();
    let num = |engine: &RmlEngine, node: &str, prop: &str| engine.get_number_property_of_node(node, prop, -1.0);
    assert_eq!(num(&engine, "root", "up"), 3.0);
    assert_eq!(num(&engine, "root", "back"), 1.0);
    assert_eq!(num(&engine, "n4", "seen"), 40.0);
    assert_eq!(num(&engine, "root", "pq"), 78.0);
    emit(&mut engine, "n4", "bump");
    engine.run_callbacks();
    assert_eq!(num(&engine, "n0", "value"), 41.0);
    assert_eq!(num(&engine, "n4", "seen"), 41.0);
}

/// A path into a component instance: `$.root.b1.icon.tint` is the node `icon` of the
/// Button `b1` (its `root_btn_template_icon`), wherever it is in the component, though the
/// Button has a property `icon` too: what follows (`tint`) is a property of the node.
/// `$.b1.icon` alone, or followed by a method, is the property. (No icon name: an icon
/// needs a window for its texture.)
#[test]
fn paths_into_component_instances() {
    let mut engine = rml!(
        import "../rml_components"
        Node {
            id: root
            color tint: $.root.b1.icon.tint
            bool shown: $.form.b2.icon.visible
            number size: $.form.b2.icon.size
            string name: $.root.b1.icon.clone()
            number name_len: $.b1.icon.len() as f32
            signal grow
            on_grow: $.form.b2.icon.size = 30.0
            Button { id: b1  text: "Save" }
            Node { id: form  Column { Button { id: b2  text: "Copy" } } }
        }
    );
    engine.run_callbacks();
    let num = |engine: &RmlEngine, prop: &str| engine.get_number_property_of_node("root", prop, -1.0);
    let content = engine.get_color_property_of_node("b1", "content_color", BLACK);
    assert_eq!(engine.get_color_property_of_node("root", "tint", BLACK), content);
    assert!(!engine.get_bool_property_of_node("root", "shown", true));
    assert_eq!(num(&engine, "size"), 0.0);
    assert_eq!(engine.get_string_property_of_node("root", "name", "?".into()), "");
    assert_eq!(num(&engine, "name_len"), 0.0);
    emit(&mut engine, "root", "grow");
    engine.run_callbacks();
    assert_eq!(num(&engine, "size"), 30.0);
    assert_eq!(engine.get_number_property_of_node("b2_icon", "size", -1.0), 30.0);
}

// doc:begin test-engine
/// `$.n.x = 5` takes the numbers of Rust (integers too), a `string` property text of any
/// kind; `$.form.send()` calls the fn written in `form`.
#[test]
fn assigned_values_of_any_number_type_and_text() {
    let mut engine = rml!(
        Node {
            id: root
            number n: 0
            number m: 0
            string s: ""
            signal go
            on_go: {
                let count: usize = 3;
                let name = String::from("ab");
                $.root.n = 5;
                $.root.n += count;
                $.root.m = &count;
                $.root.s = "x";
                $.root.s += 'y';
                $.root.s += &name;
                $.form.send();
            }
            Node { id: form  number sent: 0  fn send() { $.form.sent += 1; } }
        }
    );
    engine.run_callbacks();
    emit(&mut engine, "root", "go");
    engine.run_callbacks();
    assert_eq!(engine.get_number_property_of_node("root", "n", -1.0), 8.0);
    assert_eq!(engine.get_number_property_of_node("root", "m", -1.0), 3.0);
    assert_eq!(engine.get_string_property_of_node("root", "s", String::new()), "xyab");
    assert_eq!(engine.get_number_property_of_node("form", "sent", -1.0), 1.0);
}
// doc:end test-engine

/// A component in a delegate: its functions act on the nodes of the item they are called in.
#[test]
fn component_functions_in_a_delegate_act_on_their_item() {
    let mut engine = rml!(
        import "tests/delegate_components"
        Node {
            id: root
            Repeater {
                id: rep
                model: names_model
                model.name: string
                Node {
                    id: cell
                    number got: 0
                    signal hit
                    on_hit: { $.cell_counter.bump(); $.cell.got = $.cell_counter.add(10.0); }
                    Counter { id: cell_counter }
                    Repeater {
                        id: inner
                        model: names_model
                        model.name: string
                        Node {
                            id: dot
                            signal hit
                            on_hit: { $.dot_counter.bump(); $.cell_counter.bump(); }
                            Counter { id: dot_counter  step: 5 }
                        }
                    }
                }
            }
        }
    );
    engine.attach_table_model("names_model", Box::new(Names(vec!["a".to_string(), "b".to_string()])));
    engine.run_callbacks();
    let count = |engine: &RmlEngine, id: &str| engine.get_number_property_of_node(id, "count", -1.0);

    emit(&mut engine, "cell_1", "hit");
    engine.run_callbacks();
    assert_eq!(count(&engine, "cell_counter_1"), 11.0);
    assert_eq!(engine.get_number_property_of_node("cell_1", "got", -1.0), 11.0);
    assert_eq!(count(&engine, "cell_counter_0"), 0.0);

    // The component's own handler calls its function.
    emit(&mut engine, "cell_counter_0", "hit");
    engine.run_callbacks();
    assert_eq!(count(&engine, "cell_counter_0"), 1.0);

    // Nested: the inner item's counter, and the counter of the outer item around it.
    emit(&mut engine, "dot_0_1", "hit");
    engine.run_callbacks();
    assert_eq!(count(&engine, "dot_counter_0_1"), 5.0);
    assert_eq!(count(&engine, "dot_counter_0_0"), 0.0);
    assert_eq!(count(&engine, "dot_counter_1_1"), 0.0);
    assert_eq!(count(&engine, "cell_counter_0"), 2.0);
    assert_eq!(count(&engine, "cell_counter_1"), 11.0);
}

/// Outside a delegate, an item is read by its place: `$.rep.childrens[i].prop`.
#[test]
fn items_of_a_delegate_read_from_outside_by_their_place() {
    let mut engine = rml!(
        Node {
            id: root
            number second: $.rep.childrens[1].size
            Repeater {
                id: rep
                model: names_model
                model.name: string
                Node { id: cell  number size: $.cell.index * 10.0 + 1.0 }
            }
        }
    );
    engine.attach_table_model("names_model", Box::new(Names(vec!["a".to_string(), "b".to_string()])));
    engine.run_callbacks();
    assert_eq!(engine.get_number_property_of_node("root", "second", -1.0), 11.0);
}

#[test]
fn what_opens_over_a_list_view_hides_the_mouse_from_its_rows() {
    // The rows behind the list of a ComboBox were hovered: its panel let the moves through,
    // and the area of the ListView for the wheel, with a z_index, was over it.
    let mut engine = rml!(
        import "../rml_components"

        Node {
            id: root
            width: 400
            height: 400
            number entered: 0
            number item_entered: 0

            Rectangle {
                id: panel
                z_index: 1
                visible: false
                width: 200
                height: 200
                MouseShield { anchors: fill }
                MouseArea { anchors: fill  on_mouse_enter: $.root.item_entered += 1.0 }
            }
            ListView {
                id: list
                width: 400
                height: 300
                model: "rows"
                model.label: string
                item_height: 30
                Rectangle {
                    id: row_box
                    width: 400
                    height: 30
                    MouseArea { anchors: fill  on_mouse_enter: $.root.entered += 1.0 }
                }
            }
        }
    );
    let labels = (0..50).map(|i| format!("item {i}")).collect();
    engine.attach_table_model("rows", Box::new(rml_core::LabelModel(labels)));
    let show = |engine: &mut RmlEngine, shown: bool| {
        engine.set_property_of_node("panel", "visible", AbstractValue::Bool(shown));
        for _ in 0..3 {
            engine.run_callbacks();
            engine.layout((400.0, 400.0));
        }
    };
    let hovered = |engine: &RmlEngine| engine.get_number_property_of_node("list", "hovered", 0.0);

    show(&mut engine, true);
    move_to(&mut engine, 50.0, 100.0);
    assert_eq!((num(&engine, "entered"), hovered(&engine)), (0.0, -1.0));
    assert_eq!(num(&engine, "item_entered"), 1.0, "what the panel shows is hovered");
    // Beside it, then once it is hidden.
    move_to(&mut engine, 300.0, 100.0);
    assert_eq!((num(&engine, "entered"), hovered(&engine)), (1.0, 3.0));
    show(&mut engine, false);
    move_to(&mut engine, 50.0, 130.0);
    assert_eq!((num(&engine, "entered"), hovered(&engine)), (2.0, 4.0));
}
