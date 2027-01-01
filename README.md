# RML – Rustic Markup Language
A lightweight QML-like toolkit written in Rust

## Version
0.1.3

## Documentation
The guide, in French, through the examples: [docs/GUIDE.md](docs/GUIDE.md). The components: [docs/COMPONENTS.md](docs/COMPONENTS.md); the examples: [docs/EXAMPLES.md](docs/EXAMPLES.md); the `$` syntax: [docs/DOLLAR_SYNTAX.md](docs/DOLLAR_SYNTAX.md). `cargo run -p rml_doc` regenerates the components, the examples and the code of the guide.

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
            color: DARKGRAY // color properties expect a Color return type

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
                color: Color::new(0.52, 0.0, ($.root.counter/20.0).min(1.0), 1.0)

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
                text: format!("Counter: {}", $.root.counter)
                // Font is not typed as string
                font: "noto_sans"

                // But they are string properties anyway.
                // It's important to type the properties if they will be used somewhere with the dollar sugar syntax
                // in other case, the engine will just use the property as needed without type checking.
                // Because internally, properties are stored as AbstractValue enum, and can be retyped at runtime.
                
                color: invert_color($.background_panel.color, 1.0)
                font_size: compute_font_size() // <= a binding: evaluated now, and again whenever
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

* The icons and the fonts of the system (feature `system` of rml_core, on by default; `default-features = false` leaves them out, about 1.5 MB less); `ThemeSystemSelector`: the themes of the system (light, dark, the color schemes of KDE) and those built in ✅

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

* Implement rapid setter / getter $ macro ( $.draggable.x = new_x; ) there is some limitations but it's a start ✅ The whole `$` syntax: [docs/DOLLAR_SYNTAX.md](docs/DOLLAR_SYNTAX.md)
* Paths in the tree of nodes: `$.root.p.status.value`, `$.p.status.value` (`status` the node under `p` with that id, at any depth: the Rows and Columns in between are left out; two such nodes are an error, unless one is inside the other, `b { b }`, where `$.a.b` is the outer one). The same id may be written in different branches (`p { status }`, `q { status }`), not among siblings: the engine names them `p_status` and `q_status`, `$.p.status` and `$.q.status` tell them apart, and `$.status` alone is the nearest one to the code. `parent` goes up one node anywhere in a path (`$.root.n1.n2.parent.n3.value`, `$.this.n5.parent.parent.n0.value`). Into a component instance by the names of its component: `$.root.b1.icon.tint` is the node `root_btn_template_icon` of the Button `b1`, wherever it is in the Button (`$.icon` alone doesn't look into instances). A property of the same name as a node comes first, unless what follows belongs to the node (`$.b1.icon.tint`: the Button also has a property `icon`). Read, written, followed by bindings, in the `run` of a ThreadRunner too ✅

* Rework the rapid access syntax to get rid of the need for the :f32 :string etc syntax ✅

* Adding optionnal typing for properties, used to handle the $ syntax but may be forced in futur ✅

* Better functions declaration (ability to return values) ✅

* Better text node (with font support) ✅

* Add a Texture node type (only png) ✅

* Minimal implementation of Repeater ✅

* Implement `$.this` and `$.parent` notations ✅

* Continue Repeater (add delete items, allow the node in a repeater to be listed as children of the repeater parent) ✅

* Implement a child access system (`$.this.children_count`, `$.this.children[i].computed_y`) ✅

* Implement TextEdit based on the KeyEvent system ✅

* Implement Timer (integrate in signals logic) ✅

* Positioning items: Column and Row ✅

* Stretched children in a Row or Column: those with a `stretch` share what the others and the `spacing` leave of its width (height), in proportion to their `stretch`, each between its `min_width` and `max_width` (`min_height`, `max_height`); their own `width` (`height`) is ignored. The Row's width comes from `width` or its anchors: `Row { width: 600  spacing: 8  TextField { stretch: 1 }  TextField { stretch: 2 }  Button { stretch: 1  min_width: 80 }  Rectangle { width: 50 } }`. A stretched node's size is in `computed_width` (`computed_height`), as with anchors ✅

* A child of a Row keeps its anchors across it, as in QML: `top`, `bottom`, `vertical_center` (the default), `top | bottom` or `fill` for its full height, with their margins; the Row places it along, and ignores its anchors along. The same across a Column: `left`, `right`, `horizontal_center` (the default), `left | right` ✅
* Margins of a node anchored on both sides of an axis (`left | right`, `top | bottom`) make it smaller, as those of `fill` do ✅
* A component file finds the components of its own imports first, then those of its directory, then those of its user: `Popup` uses the `Button` next to it, even when imported with an alias ✅
* `rendering` of a Text: `smooth` (the default), each character on whole pixels, or `super`, each character drawn at twice its size then halved ✅
* `Sheet` component (`rml_components/Sheet.rml`): an editable spreadsheet over a table model, with column titles and row numbers; with `resizable_columns: true`, the user drags the edge of a title to resize its column (`column_widths: "200,,90"`, also on `TableView`); with `fit_columns: true`, the columns take the width of the sheet and keep to it, each as wide as its texts, `fill_column` taking what is left (a click on the corner turns it on or off); used by the Cells example and the time tracker ✅

* `Polyline`: a line through `points` (`"x,y x,y …"`, in its box), `color` and `line_width`, antialiased; a pair that is no two numbers (`-`) leaves a gap; with a `fill_color`, the part of its box under the line is filled ✅

* `Graph` component (`rml_components/Graph.rml`): a chart of a table model, a row per point of the X axis (its label in column 0), a column per series (its name in the horizontal header), the values in role `value`, their text in role `display`: `Graph { model: "hours"  kind: "line"  unit: "h" }`. `kind`: `bar`, `stacked`, `line` or `area`; a legend whose series hide on a click (`hidden`); the values of the point under the mouse in a tooltip; `visible_count` points from `first`, scrolled by the wheel or a drag, zoomed with Ctrl + wheel or + and -; a point selected by a click or the arrows (`selected`, signal `select`); `show_end` to show the last points. The reading of the model and the scale are in `rml_core::chart`; example `graph`, and the chart of the time tracker ✅

* A Repeater given an `item_count` and no model has as many items as its `item_count`, which may be a binding: those past it are removed, the missing ones created, the others kept ✅

* `elide: right` (`left`, `middle`) on a Text with a width: one line, cut with « … » where it doesn't fit, as QML's `elide`. Without it, a Text with a width breaks its text into lines ✅
* A Text with a width and no height takes the height of its lines: a Column, a binding on `computed_height` follow ✅
* `wrap: word` (the default: where Unicode lets a line end, after a space, a hyphen, a slash…, and a word too wide between two characters), `anywhere`, `none` (only at the line breaks) ✅
* `align: left` (`center`, `right`, `justify`: wider spaces, not on the last line of a paragraph) ✅
* `max_lines: 3`: at most 3 lines; with `elide: right`, the last one ends with « … ». With `elide` and a height given, the lines that fit in it. `truncated` (read only): text was left out ✅
* `underline: true`, `strikeout: true`, `letter_spacing: 2` on a Text ✅
* The characters a font lacks are drawn with a font that has them: those of `set_fallback_fonts`, else one of the system (feature `system`). Only for the fonts whose characters are known: loaded from the system, or by `add_font_bytes` (not `add_font`). Color emoji are not drawn (macroquad draws outlines only) ✅
* `bold: true`, `italic: true` on a Text: the bold and italic faces of its font, given by `engine.add_font_face(name, bold, italic, font)`, else found on the system for the fonts loaded from it (`load_system_font`, `load_system_ui_font`, or `set_font_family(name, family)`; feature `system`). Without a face, the bold is drawn thicker and there is no italic; a variable font counts as without faces (macroquad draws its default instance only). Example: `cargo run --bin text_styles` ✅

* `opacity` (0 to 1) on any node: applies to the node and all it contains, multiplied from parent to child. As in QML, it changes neither the layout nor the mouse events (at 0, a button can still be clicked: `visible: false` removes it), and what overlaps inside a translucent node shows through ✅

* Shadow of a Rectangle, as the `box-shadow` of CSS: `shadow_blur`, `shadow_x`, `shadow_y`, `shadow_spread` (it grows the shadow, or shrinks it when negative) and `shadow_color` (black at 31 % by default). It follows `radius` and `opacity`, can be animated, and is drawn under the box, over the nodes before it; nothing is drawn under a translucent box. It takes no place in the layout, the `clip` of an ancestor cuts it, the Rectangle's own doesn't: `Rectangle { radius: 8  shadow_blur: 20  shadow_y: 6 }` ✅

* Gradient of a Rectangle: from `color` to `gradient_color`, along `gradient_angle` in degrees, as in CSS (180, the default, from top to bottom; 135 from top left to bottom right), from corner to corner, or over `gradient_length` pixels around the center when given: its length then stays the same at every angle, for a gradient that turns (`gradient_length: 140` on a disc of 140). It follows `radius` and the border, and both colors can be animated: `Rectangle { color: "#6fb0f0"  gradient_color: "#2f70c0"  gradient_angle: 135 }` ✅

* Inner shadow of a Rectangle, as `box-shadow: inset` in CSS: `inner_shadow_blur`, `inner_shadow_x`, `inner_shadow_y`, `inner_shadow_spread` and `inner_shadow_color`. Drawn over the fill, under the children; one per Rectangle, a child `Rectangle { anchors: fill  color: rgba(0, 0, 0, 0) … }` with the same `radius` gives another. The `FancyButton` component uses both, light from the top left and shade at the bottom right (`fancy` example) ✅

* Blur of what is under a Rectangle, as `backdrop-filter: blur()` in CSS: `backdrop_blur`, seen through its translucent `color`, in its rounded corners. All that is drawn before it in the window counts, also from inside a rounded clip or a layer; it follows `opacity` and can be animated: `Rectangle { radius: 12  backdrop_blur: 20  color: rgba(255, 255, 255, 70) }`. While one is shown, the window is drawn through a texture of its size. It reads nothing outside of the clips around it, nor in the margin of a BorderlessWindow. Popup blurs the window behind it (`backdrop_blur: 0`: not). Blur of a node with all it contains: `layer: true  layer_blur: 8`, its `layer_shadow_*` being that of the blurred shape. Both are given as the blurs of the shadows: twice the standard deviation (half the value in CSS's `blur()`). Example: `cargo run --bin blur` ✅

* The icon of the window in the task bar: the `icon` of BorderlessWindow, an icon of the system by its name, or that of the application, `engine.add_icon("my-app", include_bytes!("logo.svg"))` (SVG or PNG), then `icon: "my-app"`. On X11 and XWayland for now ✅

* The desktop blurred behind a BorderlessWindow, its background then translucent (`blur_opacity`, 0.7); `blur_behind: false` keeps it opaque. The system does it, and sets how strong it is: for now KWin on X11 and XWayland, with its effect « Blur » on. Elsewhere, or when the user turns the effect off, the window is opaque (`blurred` says which) ✅

* Text edited by the user: the engine's `TextEdit` (it replaces `TextInput`) edits, draws and scrolls its text itself: the cursor, the selection (Shift, the mouse, a double click for a word, a triple click for a line), moves by character, word (Ctrl), row, page and to the ends, cut, copy and paste, undo and redo by groups (Ctrl+Z, Ctrl+Shift+Z or Ctrl+Y), `read_only`, `placeholder`. With `multiline: true`, Enter breaks the line and Ctrl+Enter submits, the lines wrap (`wrap: word`, `anywhere` or `none`, then it scrolls sideways), Tab stays in it with `keeps_tab`. Its lines are its own, in step with `text`, or those of a model (`model_name`, one row a line, role `text`), which it edits through `set_data`, `insert_row` and `remove_row`, and whose changes by the application or a thread it follows; `follow: true` keeps it at the end of a text that grows unless the user scrolled up. Only the lines shown are measured: a document of a hundred thousand lines opens at once. The components call `engine.edit_cut(id)`, `edit_copy`, `edit_paste`, `edit_undo`, `edit_redo`, `edit_select_all`, `edit_text`… ✅

* TextField and TextArea on it: TextField on one line; TextArea, without a height, grows with its text from `min_lines` to `max_lines`, then scrolls, with scroll bars; `model: "log"` and `follow: true` make it a log filled by a thread. Example: `cargo run --bin text_area` (a form, a document of 20 000 lines, a log) ✅

* A model says which rows changed: `engine.model_rows_inserted(name, at, count)`, `model_rows_removed`, `model_rows_changed`, `model_insert_row_at`; a shared model posts them from its thread (`add`, `insert`, `remove`, `set`, or `rows_inserted`… on it or on its guard). A view that keeps something of each row (TextEdit) reads them with `engine.model_changes_since(name, generation)` ✅

* The components are lit from above: Button, the check of CheckBox, the Slider, the day chosen in DatePicker, the bars of Graph and the titles of Sheet have a gradient to a darker bottom, by `gradient` in Palette (0.08; `$.palette.gradient = 0.0`: flat). The fields, the cards and the windows stay flat ✅

* Themes in Palette: `preset_dracula()`, `preset_alucard()`, `preset_warm()`, and the light looks of the desktops, `preset_windows10()` (square, flat), `preset_kde_breeze()`, `preset_gnome3()` (Adwaita) and `preset_macos()`: the colors, the radii, the gradient, the sizes of the texts (`font_size_sm`, `font_size_md`) and of the controls: `button_height`, `field_height` (TextField, ComboBox), `item_height` (the rows of the menus and of the list of ComboBox), `check_size`, `slider_thumb`, `slider_track`, `button_padding`, which the components follow unless an instance gives its own. `defaults()` puts the shape and the sizes back. The preset `"system"`, with which Palette starts (an application chooses another in its own `on_ready`, which runs after that of Palette), follows the desktop the application runs on: the preset of its system (KDE, GNOME and the GTK desktops, Windows, macOS), then what the crate `system_look` reads of it: the color scheme of KDE, the accent, the dark mode, the size of its text, and its font, which becomes the default font. `SYSTEM_LOOK=off`: nothing is read (the scenarios set it). `$.palette.preset("macos")` by name (false for an unknown one). The gallery chooses them in its ComboBox ✅

* `animate width: 200` in a node: when its `width` gets a new value (from its binding, or `$.box.width = 50`), it goes there over 200 ms. For the numbers and the colors, with `linear`, `ease_in`, `ease_out` (the default) or `ease_in_out` after the duration: `animate color: 150 linear`. What a node is created with is not animated; another value on the way starts from where the property is; reading the property gives the value shown. An instance replaces the animation of its component (`animate color: 0`: none). `engine.set_animations_enabled(false)` turns them all off, as the scenarios do. Button and CheckBox change color over 100 ms, the focus borders of the components fade in and out, and Popup fades in. See the `animations` example ✅

* An unknown property is a compile error: a property given without a type must be one its node's type has or the engine reads (`rml_types`: `ItemTypeEnum::knows`), or one its component declares; a new one is declared with its type (`number size: 4`). The words of `anchors`, `elide`, `accepted_buttons` and `rendering` must be known too. The error names the closest one: ``Rectangle `r` has no property `raduis` (did you mean `radius`?)`` ✅

* Add tests (normalss test and visual test with diff check) ✅

* Basic data models ✅

* A model's rows from RML code, by the name it is attached with (`engine.attach_table_model("tasks", …)`): `$.tasks.add("activity", text, "tag", tag)`, `$.tasks.get(row, "activity")`, `$.tasks.set(row, "activity", text)` then `$.tasks.notify(row)` to show it, `$.tasks.remove(row)`, `$.tasks.row_count()`. A row is a number; a negative one, like the `-1` of "no row", is no row. `get` gives the role with the type its ListView or Repeater declares (`model.activity: string`). The `engine.model_*` methods remain; this syntax doesn't apply to a name that is also a node's id ✅

* Basic color palette ✅

* Bindings follow what they read at run time: a property, the children of a node, a node created later, including through the functions they call ✅

* Mouse events as in QML: the MouseArea on top takes the presses, releases and clicks of the buttons it accepts (`accepted_buttons`, default `left`); the areas below don't get them. `consume_mouse_down: false` lets them through, and an area for the wheel or the hovering only declares `accepted_buttons: none`. Moves, wheel, enter and leave go to every area under the mouse, unless one stops them (`consume_mouse_wheel: true`...) ✅

* Keyboard: a key event carries the modifiers held when its key went down (`engine.key_modifiers()`), even if released within the same frame. A key handler runs once per frame for each key down: it handles the key of its event (`get_key_event!(engine)`). `engine.is_key_pressed(key)` and `engine.is_key_active(key, engine.now())` (press, then repetition) read the keys of the frame's events, so key handlers run in tests without a window ✅
* Focus: Tab and Shift+Tab go through the TextEdits and the nodes with `tab_stop: true` (Button, CheckBox, ComboBox, Slider, DatePicker), in the order of the tree, skipping what is hidden, disabled or scrolled out; `tab_stop: false` takes a node out with what it contains. A focused node that is no stop, or has `keeps_tab: true`, gets the Tab key itself (Sheet: next cell, Ctrl+Tab leaves it). While a node with `tab_scope: true` is shown (Popup), Tab stays in it. The focused node has its property `focused` true; `engine.set_focused_node(id)` and `engine.focus_next(backwards)` move the focus. A ComboBox opens with Enter, Space or an arrow, the arrows move, Enter chooses, Escape closes. A Slider moves with the arrows (by `key_step`, or a twentieth of its range), Page Up / Down, Home and End; in a DatePicker the arrows move by a day or a week, Page Up / Down by a month (a year with Shift), Enter chooses ✅
* ListView with the keyboard: with `tab_stop: true`, Tab stops at the list; the arrows, Page Up / Down, Home and End move `current` (a row, -1: none) and scroll to it, Enter or Space emits `activate`. The focus frame fades out, then in around the new row. The app follows it with `on_current_changed`, sets it (`$.list.current = row`), and calls `$.list.choose(row)` for a click on a row, so that the arrows go on from there. `tab_stop: $.list.current == $.item.row` on the buttons of a row makes Tab stop at those of the current row only ✅

* A property value without braces is a Rust expression too, as in a block: `height: HDR_H` (a constant), `width: COLS as f32 * CELL_W`, `x: -$.grid.scroll_x`, `text: col_char($.this.index as usize).to_string()`; with `$`, a binding. So is a handler of one statement: `on_mouse_enter: $.cell._h = true`. Braces are needed for several statements only. Only `anchors`, `accepted_buttons` and `rendering` take words (`anchors: top | left`), and `id` and `model` names. `rgb(r, g, b)` and `rgba(r, g, b, a)` are functions of `rml_core::prelude`, usable in code: r, g, b in 0–255, `a` in 0–255 as an integer (`90`), in 0–1 as a decimal (`0.5`) ✅

* As in QML, an assignment in RML code (`$.box.width = 50;`, `+=`...) replaces the binding of the property. The engine's setters (`engine.set_property_of_node`) keep it, and so do the assignments written in a component file: a component updates its own state (a Slider's value, a TextField's text) without removing a binding its user put there ✅

* `system_look`, a crate of its own with no dependency, reusable out of RML: the look of the system a program runs on, which system (on Linux its desktop: KDE, GNOME, Cinnamon, MATE, XFCE, LXQt; Windows, macOS; iOS and Android recognized, not read yet), dark or light, its accent, the color scheme of KDE, the font of its interface and its file, its icon theme; read from `kdeglobals`, the desktop portal (`busctl`, else `gdbus`), `gsettings`, `xfconf-query`, the `settings.ini` of GTK, the registry of Windows, `defaults` on macOS. `cargo run -p system_look --example show` shows what it reads ✅
* Scenarios: an app driven in a virtual X screen (Xvfb, xdotool) through a journey written in TOML (clicks on node ids or texts, text typed, keys, captures), its captures compared with references or between two versions; written by hand or by an LLM from the app's code (`rml_drive`, see [docs/SCENARIOS.md](docs/SCENARIOS.md)) ✅

## Known limitations

* Menus, drop-down lists and dialogs are drawn inside the app's window, on top of the rest (nodes with a `z_index` above 0), as QML draws its popups by default (`Popup.Item`) and as macroquad draws its own `ui::widgets::Popup`. They can't extend past the window's edges the way the system's menus do: those are separate windows, and macroquad (miniquad) opens only one window. The TextField's menu opens at the click and stays in the window: on the other side of the click when it would pass an edge, or pushed back in when it fits on neither side; only a window smaller than the menu cuts it. The ComboBox's list opens below the box wherever it is: near the bottom of the window, it gets cut off.

## Planned Features / TODO (not order by interest)

* Bind a property at runtime ✅ : `engine.bind_property_of_node("box", "width", |engine| ($.root.w * 2.0).into());`
    in a handler replaces the property's previous binding, or binds it again after an assignment removed it (`unbind_property_of_node` removes it).
    Still to do: a `$` syntax for it, like qml Qt.binding : `$.box.width = Rml.binding(...)`

* Add more tests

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
