// Regression tests for the bugs found by the 2026-12 audit (docs/AUDIT_2026-12.md).
//
// Each test asserts the CORRECT behaviour. Tests for bugs that are not fixed yet are
// marked `#[ignore = "..."]`; run them with `cargo test --test regression_tests -- --ignored`.
// Cases that must fail to compile live in tests/compile_errors/ (trybuild).
// No macroquad window is needed: RmlEngine::new() is a plain struct init.

use rml_core::prelude::*;
use rml_macros::rml;

// ---------------------------------------------------------------------------
// Reactivity
// ---------------------------------------------------------------------------

#[test]
#[ignore = "bug: run_callbacks drains the queue once, a binding chain lags one level per frame (phase 2 #1)"]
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
#[ignore = "bug: `childrens[i]` reads are not registered as binding dependencies (phase 4)"]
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

#[test]
#[ignore = "bug: decompose_color_string unwraps, `color: \"red\"` panics at read time (phase 2 #2)"]
fn string_color_does_not_panic() {
    let engine = rml!(
        Rectangle { id: r  color: "red" }
    );
    let res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        engine.get_color_property_of_node("r", "color", WHITE)
    }));
    assert!(res.is_ok(), "color: \"red\" panics");
}

#[test]
#[ignore = "bug: add_property uses len() as id and reuses a live id after remove_property (phase 2 #9)"]
fn property_ids_never_collide() {
    let mut engine = RmlEngine::new();
    let p0 = engine.add_property(Property::new(AbstractValue::Number(1.0)));
    let p1 = engine.add_property(Property::new(AbstractValue::Number(2.0)));
    engine.remove_property(p0);
    let p2 = engine.add_property(Property::new(AbstractValue::Number(3.0)));
    assert_ne!(p2, p1, "new property reuses the id of a live one");
}

// ---------------------------------------------------------------------------
// Components
// ---------------------------------------------------------------------------

#[test]
fn listview_static_pool_size_is_respected() {
    // `$.x.pool_size` used to be rewritten to engine.virtual_pool_size(x), which is 0
    // inside ListView's on_ready -> the pool was always clamped to 5 rows.
    let engine = rml!(
        import "components"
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
