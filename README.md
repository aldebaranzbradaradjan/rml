# RML – Rustic Markup Language
A lightweight QML-like toolkit written in Rust

## Version
0.1.3

## About
RML is a simple DSL for creating 2D GUIs in Rust.
It rely on macroquad for rendering and input handling.
The DSL is computed by a not so complicated macro in an Arena Tree at build time before being rendered at runtime.
The DSL don't have scripting capabilities, instead it allow to use Rust code in callbacks and functions.
The arena node access is made with engine calls or with sugar $ notation.
I hope to simplify things a bit and make it more readable in the futur.

This project is a small playground to experiment with ideas and learn.
Not intended for production use — just have fun!

## Example
```rust

// This example demonstrates how to use the RML library to create a simple 2D GUI
use rml_core::prelude::*;
use rml_macros::rml;

fn window_conf() -> Conf {
    Conf {
        window_title: "RML Example".to_owned(),
        window_width: 500,
        window_height: 500,
        window_resizable: true,
        fullscreen: false,
        platform: miniquad::conf::Platform {
            linux_backend: miniquad::conf::LinuxBackend::WaylandWithX11Fallback,
            ..Default::default()
        },
        ..Default::default()
    }
}

#[macroquad::main(window_conf)]
async fn main() {

    let mut engine = rml!(
        // Importing components from the components folder with an alias access
        import "../rml_components" as UI

        Node {
            // Id, anchors, margins are special properties, internaly thez are string type
            id: root
            anchors: fill
            
            // Color properties expect a Color return type
            color color: DARKGRAY // color properties expect a Color return type

            // A simple counter stored in the root node it's a typed property
            number counter: 0

            // A custom signal that can be emitted, internally it's a boolean property
            signal clicked

            // The callback, block initializer and functions are all in plain Rust syntax
            // with the addition of the dollar syntax `$` to access nodes and properties
            // more easily, it is also possible to use the full API via the `engine` variable
            on_clicked: {
                // When the signal fires, increment the counter
                $.root.counter = $.root.counter + 1.0; // numbers are f32
                $.label.text = format!("Counter: {}", $.root.counter);
            }

            // A function used inside UI properties
            fn compute_font_size() -> u32 {
                // Dynamic but constant here—just to demonstrate usage
                18 + 6
            }

            // Background panel
            Rectangle {
                id: background_panel
                anchors: fill
                margins: 20
                // color shifts slightly as counter increases
                color color: Color::new(0.52, 0.0, ($.root.counter/20.0).min(1.0), 1.0)

                // Wow such a beautiful texture
                Texture {
                    id: background_texture
                    anchors: fill
                    margins: 20
                    source: "Adriaen"
                    keep_aspect_ratio: true
                    // if not the texture will be stretched to fill the area
                }
            }
            // Text label
            Text {
                id: label
                anchors: center
                // Text property is typed as string
                string text: format!("Counter: {}", $.root.counter)
                // Font is not typed as string
                font: "noto_sans"

                // But they are string properties anyway.
                // It's important to type the properties if they will be used somewhere with the dollar sugar syntax
                // in other case, the engine will just use the property as needed without type checking.
                // Because internally, properties are stored as AbstractValue enum, and can be retyped at runtime.
                
                color color: invert_color($.background_panel.color, 1.0)
                number font_size: compute_font_size() // <= a binding: evaluated now, and again whenever
                // a property it read changes, including the ones read by the functions it calls
            }

            // Button
            UI::Button {
                anchors: center | bottom
                margins: 30
                text: "Increment!"
                font: "noto_sans"

                // Emit a signal handled by the root node
                on_click: emit(engine, "root", "clicked")
            }
        }
    );

    // We add a font to use in the RML
    let font = load_ttf_font("./NotoSans-Regular.ttf")
        .await
        .unwrap();
    engine.add_font("noto_sans".to_string(), font);

    // We add a texture to use in the RML
    let texture = load_texture("./Adriaen_van_Ostade_006.png").await.unwrap();
    engine.add_texture("Adriaen".to_string(), texture);

    set_default_filter_mode(FilterMode::Nearest);

    loop {
        engine.process_events();
        clear_background(BLACK);
        rml_core::draw::draw_root(&mut engine);
        next_frame().await
    }
}

```

## Result example  (main example)
![example result](record_example.gif)

## Current Status: Unstable
This project is under active experimentation.
The parts listed below barely works for some.
⚠️ Code may be incomplete, buggy, or broken — use at your own risk!

## Current Features

* Simple DSL with Rectangle, Text, MouseArea nodes ✅

* Supports property types: Number, Bool, String, Vec ✅

* Core engine for node arena, event system, properties, and callbacks ✅

* Callbacks, functions (can accept engine context but no return value), and initial values can be defined in Rust directly in the DSL ✅

* Basic anchor system ✅

* Rendering with macroquad ✅

* Lightweight and easy to extend ✅

* Add on_ready event and compute bindings in property initialization ✅

* System events: Keyboard & mouse input & window events ✅

* Load multiple files (e.g., external components) ✅

* Optional scoped IDs: isolate ID usage per file (limited to root node of a file) ✅

* Component ids: in a component file, every id is the root's id or starts with it followed by `_` (`root_slider`, `root_slider_track`); each instance renames them after its own id (`volume`, `volume_track`). Where code needs a node's id, write `$.root_slider.id` rather than the string `"root_slider"`, as in `emit(engine, $.root_slider.id, "change")`: in a Repeater's delegate, the nodes of each item have their own ids, and only `$.x.id` follows them ✅

* Compile errors instead of panics, at the place of the mistake: unknown node or property in `$.x.y` (with a suggestion), property without a type used with `$`, two nodes with the same id, a Repeater without exactly one delegate, a component property redeclared with another type ✅

* `Loader`: creates its child, a page, while `active` (true by default) and removes it otherwise, with its bindings, timers and state: `Loader { id: times_loader  active: $.root.screen == "times"  on_loaded: $.times_page.open()  Times { id: times_page } }`. The page is used by its id, as any node, checked at compile time. Not loaded, its properties read as empty (a binding follows when it is loaded), a write is lost and a function called still runs: in debug, both are reported on stderr; `$.times_loader.loaded` tells. One page per Loader, not in a Repeater's delegate; what must outlive the page belongs outside it ✅

* Translation: `tr("Bonjour {name}", name: $.user.text)`, as Qt's `qsTr`: the text is its own key, shown as it is when not translated, and a binding follows the language (a text assigned by a handler doesn't). The argument `n` chooses the plural. A language is a TOML file, `"Rapports" = "Reports"`, `"{n} lignes" = { one = "{n} line", other = "{n} lines" }`, added with `engine.add_language("en", include_str!("../lang/en.toml"))` and shown with `engine.set_language("en")`; `system_language()` gives the system's. The same text is translated once; where it means something else, `tr("Temps", context: "météo")` has its translation in the section `["@météo"]`. `cargo run -p rml_tr -- --source fr <app dir>` adds the texts the files of `<app dir>/lang` lack, and those of the components it imports to theirs, and reports those not translated or not used anymore (`--check`: only fail). Two plural forms, left to right only ✅

* Custom event definitions ✅

* Implement rapid setter / getter $ macro ( $.draggable.x = new_x; ) there is some limitations but it's a start ✅

* Rework the rapid access syntax to get rid of the need for the :f32 :string etc syntax ✅

* Adding optionnal typing for properties, used to handle the $ syntax but may be forced in futur ✅

* Better functions declaration (ability to return values) ✅

* Better text node (with font support) ✅

* Add a Texture node type (only png) ✅

* Minimal implementation of Repeater ✅

* Implement `$.this` and `$.parent` notations ✅

* Continue Repeater (add delete items, allow the node in a repeater to be listed as children of the repeater parent) ✅

* Implement a child access system (`$.this.children_count`, `$.this.children[i].computed_y`) ✅

* Implement TextInput based on the KeyEvent system ✅

* Implement Timer (integrate in signals logic) ✅

* Positioning items: Column and Row ✅

* Stretched children in a Row or Column: those with a `stretch` share what the others and the `spacing` leave of its width (height), in proportion to their `stretch`, each between its `min_width` and `max_width` (`min_height`, `max_height`); their own `width` (`height`) is ignored. The Row's width comes from `width` or its anchors: `Row { width: 600  spacing: 8  TextField { stretch: 1 }  TextField { stretch: 2 }  Button { stretch: 1  min_width: 80 }  Rectangle { width: 50 } }`. A stretched node's size is in `computed_width` (`computed_height`), as with anchors ✅

* A child of a Row keeps its anchors across it, as in QML: `top`, `bottom`, `vertical_center` (the default), `top | bottom` or `fill` for its full height, with their margins; the Row places it along, and ignores its anchors along. The same across a Column: `left`, `right`, `horizontal_center` (the default), `left | right` ✅
* Margins of a node anchored on both sides of an axis (`left | right`, `top | bottom`) make it smaller, as those of `fill` do ✅
* A component file finds the components of its own imports first, then those of its directory, then those of its user: `Popup` uses the `Button` next to it, even when imported with an alias ✅
* `rendering` of a Text: `smooth` (the default), each character on whole pixels, or `super`, each character drawn at twice its size then halved ✅
* `Sheet` component (`rml_components/Sheet.rml`): an editable spreadsheet over a table model, with column titles and row numbers; with `resizable_columns: true`, the user drags the edge of a title to resize its column (`column_widths: "200,,90"`, also on `TableView`); with `fit_columns: true`, the columns take the width of the sheet and keep to it, each as wide as its texts, `fill_column` taking what is left (a click on the corner turns it on or off); used by the Cells example and the time tracker ✅

* `elide: right` (`left`, `middle`) on a Text with a width: one line, cut with « … » where it doesn't fit, as QML's `elide`. Without it, a Text with a width breaks its text into lines ✅

* `opacity` (0 to 1) on any node: applies to the node and all it contains, multiplied from parent to child. As in QML, it changes neither the layout nor the mouse events (at 0, a button can still be clicked: `visible: false` removes it), and what overlaps inside a translucent node shows through ✅

* Shadow of a Rectangle, as the `box-shadow` of CSS: `shadow_blur`, `shadow_x`, `shadow_y`, `shadow_spread` (it grows the shadow, or shrinks it when negative) and `shadow_color` (black at 31 % by default). It follows `radius` and `opacity`, can be animated, and is drawn under the box, over the nodes before it; nothing is drawn under a translucent box. It takes no place in the layout, the `clip` of an ancestor cuts it, the Rectangle's own doesn't: `Rectangle { radius: 8  shadow_blur: 20  shadow_y: 6 }` ✅

* `animate width: 200` in a node: when its `width` gets a new value (from its binding, or `$.box.width = 50`), it goes there over 200 ms. For the numbers and the colors, with `linear`, `ease_in`, `ease_out` (the default) or `ease_in_out` after the duration: `animate color: 150 linear`. What a node is created with is not animated; another value on the way starts from where the property is; reading the property gives the value shown. An instance replaces the animation of its component (`animate color: 0`: none). `engine.set_animations_enabled(false)` turns them all off, as the scenarios do. Button and CheckBox change color over 100 ms, the focus borders of the components fade in and out, and Popup fades in. See the `animations` example ✅

* An unknown property is a compile error: a property given without a type must be one its node's type has or the engine reads (`rml_types`: `ItemTypeEnum::knows`), or one its component declares; a new one is declared with its type (`number size: 4`). The words of `anchors`, `elide`, `accepted_buttons` and `rendering` must be known too. The error names the closest one: ``Rectangle `r` has no property `raduis` (did you mean `radius`?)`` ✅

* Add tests (normalss test and visual test with diff check) ✅

* Basic data models ✅

* A model's rows from RML code, by the name it is attached with (`engine.attach_table_model("tasks", …)`): `$.tasks.add("activity", text, "tag", tag)`, `$.tasks.get(row, "activity")`, `$.tasks.set(row, "activity", text)` then `$.tasks.notify(row)` to show it, `$.tasks.remove(row)`, `$.tasks.row_count()`. A row is a number; a negative one, like the `-1` of "no row", is no row. `get` gives the role with the type its ListView or Repeater declares (`model.activity: string`). The `engine.model_*` methods remain; this syntax doesn't apply to a name that is also a node's id ✅

* Basic color palette ✅

* Bindings follow what they read at run time: a property, the children of a node, a node created later, including through the functions they call ✅

* Mouse events as in QML: the MouseArea on top takes the presses, releases and clicks of the buttons it accepts (`accepted_buttons`, default `left`); the areas below don't get them. `consume_mouse_down: false` lets them through, and an area for the wheel or the hovering only declares `accepted_buttons: none`. Moves, wheel, enter and leave go to every area under the mouse, unless one stops them (`consume_mouse_wheel: true`...) ✅

* Keyboard: a key event carries the modifiers held when its key went down (`engine.key_modifiers()`), even if released within the same frame. A key handler runs once per frame for each key down: it handles the key of its event (`get_key_event!(engine)`). `engine.is_key_pressed(key)` and `engine.is_key_active(key, engine.now())` (press, then repetition) read the keys of the frame's events, so key handlers run in tests without a window ✅
* Focus: Tab and Shift+Tab go through the TextInputs and the nodes with `tab_stop: true` (Button, CheckBox, ComboBox, Slider, DatePicker), in the order of the tree, skipping what is hidden, disabled or scrolled out; `tab_stop: false` takes a node out with what it contains. A focused node that is no stop, or has `keeps_tab: true`, gets the Tab key itself (Sheet: next cell, Ctrl+Tab leaves it). While a node with `tab_scope: true` is shown (Popup), Tab stays in it. The focused node has its property `focused` true; `engine.set_focused_node(id)` and `engine.focus_next(backwards)` move the focus. A ComboBox opens with Enter, Space or an arrow, the arrows move, Enter chooses, Escape closes. A Slider moves with the arrows (by `key_step`, or a twentieth of its range), Page Up / Down, Home and End; in a DatePicker the arrows move by a day or a week, Page Up / Down by a month (a year with Shift), Enter chooses ✅
* ListView with the keyboard: with `tab_stop: true`, Tab stops at the list; the arrows, Page Up / Down, Home and End move `current` (a row, -1: none) and scroll to it, Enter or Space emits `activate`. The focus frame fades out, then in around the new row. The app follows it with `on_current_changed`, sets it (`$.list.current = row`), and calls `$.list.choose(row)` for a click on a row, so that the arrows go on from there. `tab_stop: $.list.current == $.item.row` on the buttons of a row makes Tab stop at those of the current row only ✅

* A property value without braces is a Rust expression too, as in a block: `height: HDR_H` (a constant), `width: COLS as f32 * CELL_W`, `x: -$.grid.scroll_x`, `text: col_char($.this.index as usize).to_string()`; with `$`, a binding. So is a handler of one statement: `on_mouse_enter: $.cell._h = true`. Braces are needed for several statements only. Only `anchors`, `accepted_buttons` and `rendering` take words (`anchors: top | left`), and `id` and `model` names. `rgb(r, g, b)` and `rgba(r, g, b, a)` are functions of `rml_core::prelude`, usable in code: r, g, b in 0–255, `a` in 0–255 as an integer (`90`), in 0–1 as a decimal (`0.5`) ✅

* As in QML, an assignment in RML code (`$.box.width = 50;`, `+=`...) replaces the binding of the property. The engine's setters (`engine.set_property_of_node`) keep it, and so do the assignments written in a component file: a component updates its own state (a Slider's value, a TextField's text) without removing a binding its user put there ✅

* Scenarios: an app driven in a virtual X screen (Xvfb, xdotool) through a journey written in TOML (clicks on node ids or texts, text typed, keys, captures), its captures compared with references or between two versions; written by hand or by an LLM from the app's code (`rml_drive`, see [docs/SCENARIOS.md](docs/SCENARIOS.md)) ✅

## Known limitations

* Menus, drop-down lists and dialogs are drawn inside the app's window, on top of the rest (nodes with a `z_index` above 0), as QML draws its popups by default (`Popup.Item`) and as macroquad draws its own `ui::widgets::Popup`. They can't extend past the window's edges the way the system's menus do: those are separate windows, and macroquad (miniquad) opens only one window. The TextField's menu opens at the click and stays in the window: on the other side of the click when it would pass an edge, or pushed back in when it fits on neither side; only a window smaller than the menu cuts it. The ComboBox's list opens below the box wherever it is: near the bottom of the window, it gets cut off.

## Planned Features / TODO (not order by interest)

* Bind a property at runtime ✅ : `engine.bind_property_of_node("box", "width", |engine| ($.root.w * 2.0).into());`
    in a handler replaces the property's previous binding, or binds it again after an assignment removed it (`unbind_property_of_node` removes it).
    Still to do: a `$` syntax for it, like qml Qt.binding : `$.box.width = Rml.binding(...)`

* Add more tests

* Refactor TextInput to dehardcode visual and only have a pure functionnal component

* Implement a full ui lib based on the rml buitin components

* Layout & positioning:
    * Layout system
    * Positioning items: Grid

* Data models:
    * function based model
    * Support for sorting, and filtering

* Extend import logic (multiple imports per file, global import at root node)

* Implement all tasks from : https://eugenkiss.github.io/7guis/tasks/ 

* Implement a ternary operator ? I yes like this :
 ```rml
  $.root.status_msg = match? $.root.is_return
    : format!("Booked return: {} → {}", $.t1_input.text, $.t2_input.text)
    : format!("Booked one-way on {}", $.t1_input.text);
```

* Rename to CML (Cute Markup Language) or RTML (Rustic Markup Language - Rust Toy Markup Language - Real Tiny Markup Language ? Real Time Markup Language ??) or MML (Macroquad Markup Language) or RMML / RTMML / RT2ML (Rustic Macroquad Markup Language)

## License

Licensed under the MIT License.
Feel free to use, modify, and play around!
