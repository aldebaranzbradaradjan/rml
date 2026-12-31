<!-- A prompt for an LLM that writes rml_drive scenarios. Give it whole, then the inputs its
last section lists. How to get them: docs/SCENARIOS.md, "Writing scenarios with an LLM". -->

# Write the test scenarios of an RML app

You write the visual tests of an app made with RML, a QML-like GUI toolkit in Rust. A test
is a **scenario**: a TOML file listing the steps of a journey through the app (clicks, text
typed, keys, wheel turns) and **captures** of the window at the moments that matter. A
tool, `rml_drive`, plays each scenario on the real app and compares each capture with a
reference a person accepted, or with the same capture made by another version of the app.
A capture that differs fails the test.

Together, your scenarios should reach every screen of the app and set off each of its
behaviors, so that any change in what the app shows or does makes a capture differ. You get
the app's code and what the app published of a screen (see "Your inputs", at the end).

## How a scenario is played

- Each scenario starts the app afresh, alone in a virtual X screen, without a window
  manager. The window has the size its code sets, at scale 1: the app's logical pixels are
  pixels. It has the keyboard focus; the pointer starts outside it, nothing is hovered.
- The runner moves the real pointer and presses real keys (xdotool): the app receives what
  a person's mouse and keyboard would send. A click goes to what takes the mouse at that
  point, on top: a menu or a dialog over a button gets the click, not the button.
- Before each step, the runner reads what the app published of its last frame (the state,
  below) and finds the step's target in it. A step whose target isn't shown stops the
  scenario: the test fails at that step.
- After each step, the runner waits for the app to draw 3 frames, so that the step's effect
  is on screen. Steps wait for frames, not for a time.
- A capture saves the window, or a region of it. Each run compares it with the reference,
  pixel by pixel, except in the regions masked (what changes by itself).

## The state: what the app shows

When the environment variable `RML_DRIVE_STATE` names a file, an RML app writes to it what
it draws, each time that changes. An excerpt, from the 7GUIs CRUD app (the fields are
separated by tabs):

```
rml-drive 1
frame 2
window 540 460 1
node	root		Node	0	0 0 540 460	0 0 540 460	
node	name_input	root	Rectangle	0	20 118 200 32	20 118 200 32	
node	name_input_input	name_input	TextEdit	1	28 118 184 32	28 118 184 32	First name
node	name_input_focus_area	name_input	MouseArea	1	20 118 200 32	20 118 200 32	
node	crud_row_0	crud_list	Rectangle	0	20 165 500 32	20 165 500 32	
node	crud_row_text_0	crud_row_0	Text	0	30 172 74 19	30 172 74 19	Hans, Emil
node	crud_row_ma_0	crud_row_0	MouseArea	1	20 165 500 32	20 165 500 32	
node	create_btn	btn_row	Rectangle	0	110 400 100 36	110 400 100 36	
node	generated_id_21	create_btn	Row	0	137 409 46 19	137 409 46 19	
node	generated_id_22	generated_id_21	Text	0	137 409 46 19	137 409 46 19	Create
node	generated_id_24	create_btn	MouseArea	1	110 400 100 36	110 400 100 36	
```

- `window`: the window's width and height, and its scale.
- Then a line per node drawn: `node`, its id, its parent's id, its type, whether it takes
  the mouse (`1` or `0`), its box as drawn (`x y width height`, in the window, on the
  pixels it covers), the part of its box shown, its text.
- The root comes first, then the nodes in drawing order: a node is drawn over those before
  it, so what comes last is on top (a dialog, a menu).
- Only what is drawn is listed: a node with `visible: false`, and all it contains, is absent
  until something shows it.
- Taking the mouse is `1` for a MouseArea or a TextEdit that is enabled. It doesn't say
  what a click does: a button that looks disabled may take the click and ignore it (its
  handler checks a condition).
- The part shown is the box clipped by the ancestors (a list, a scroll view). When it is
  empty (a width or a height of 0), the node can't be a target: a row scrolled out of its
  list.
- The text is the one of a Text or a TextEdit, the placeholder for an empty TextEdit
  (nothing for the other types), with `\t`, `\n`,
  `\r` and `\\` escaped.

You may also get what `rml_drive inspect` prints of the same screen: the same nodes in
tables, with, for each node taking the mouse, the target to aim at it. And a picture of the
screen.

## From the code to the ids

The app's tree is written in `rml! { ... }`, in Rust, and its components in `.rml` files, in
the same syntax.

- `id: create_btn` gives a node the id `create_btn`. The ids written in the code are what
  scenarios aim at.
- A node without an id gets one from the macro, `generated_id_<n>`, which changes when the
  code changes: **never aim at one**. Aim at the nearest node with an id and the same box
  (`create_btn` rather than its MouseArea `generated_id_24`), or at a text.
- A component instance (`TextField { id: name_input }`) is the component's tree, the
  component's root id replaced by the instance's at the start of all its ids: the text edited
  of `TextField.rml` is `text_field_root_input`, so the one of `name_input` is
  `name_input_input`. The instance's id is the component's root node: aim at it to click
  the component. An instance without an id has generated ids in all its parts: aim at them
  by text.
- In a `Repeater`, the ids of each delegate end with the index of its item: `id: crud_row`
  gives `crud_row_0`, `crud_row_1`... The indexes follow the model: after a filter or a
  deletion, `crud_row_0` shows another item. To aim at an item, use its text.
- `ListView` and `TableView` are virtual: they draw a pool of delegates, reused as the list
  scrolls, and `_<n>` numbers a delegate of the pool, not an item. To aim at an item, use
  its text.
- `visible: <expression>` decides whether a node is drawn: menus, dialogs, popups and pages
  are in the tree from the start, hidden, and the expression says what shows them.
  `enabled: false` on a MouseArea lets the mouse through it.
- What the app does starts in a handler: `on_click`, `on_mouse_down`, `on_mouse_up`,
  `on_mouse_move`, `on_mouse_enter` and `on_mouse_leave` (hover), `on_mouse_wheel`,
  `on_key_down`, `on_key_pressed`, `on_char_input`, `on_submit` (Return in a TextField),
  `on_text_changed`, the components' own (`on_value_changed`, `on_change`, `on_confirm`,
  `on_cancel`), a Timer's `on_tick`; or in the Rust loop around `draw_root`, which may read
  properties at each frame (a filter typed, an action a handler asked for).

The parts of the usual components, for an instance `x` (when the component files are
given, they are the truth):

| component | aim at |
|---|---|
| Button | `x`; its label and its MouseArea have no ids |
| TextField | `x`, to give it the focus before typing; `x_input`, the TextEdit in it, with its text (the `placeholder` when empty); a right click opens `x_ctx_menu`, with `x_ctx_menu_cut`, `x_ctx_menu_copy`, `x_ctx_menu_paste` |
| CheckBox | `x`, `x_box` |
| ComboBox | `x`, to open it; `x_lbl`, the choice shown; `x_item_<i>`, the choices, once open |
| Slider | `x_thumb`, to drag to `{ id = "x", point = [0.75, 0.5] }` |
| Popup | `x`, over the whole window: a click outside the dialog lands on it; `x_box`, the dialog; `x_title`; `x_cancel_bg` and `x_confirm_bg`, its buttons |
| ListView, TableView | `x`, to scroll over it; `x_vsb`, `x_hsb`, the scrollbars |
| Scrollbar | `x_thumb`, `x_track_ma` |
| DatePicker | `x_prev`, `x_next`, the months; a day: `{ id = "x_cell_lbl_*", text = "12", up = 1 }` |
| FpsCounter | shows `FPS: <n>`: mask `{ text = "FPS: *", up = 1 }` |

## The format

```toml
# What the scenario covers, and what it relies on, for whoever reads it.
app = "7guis_crud"                   # the app's binary
description = "Create a name, select it, delete it"

steps = [
  { capture = "start" },
  { click = "name_input" },
  { type = "Ada" },
  { click = "surname_input" },
  { type = "Lovelace" },
  { click = "create_btn" },
  { capture = "created" },
  { click = { text = "Lovelace, Ada" } },
  { capture = "selected" },
  { click = "delete_btn" },
  { capture = "deleted" },
]
```

The keys, all optional but `app` and `steps`: `description`; `args`, the app's arguments
(`[]`); `files`, a directory beside the scenario whose copy the app runs in, for an app that
reads and writes files; `mask`, the regions left out of every capture (targets, below); `threshold`, the
difference of a channel above which a pixel differs (`2`, out of 255); `tolerance`, the
percentage of the pixels that may differ (`0`); `settle_frames`, the frames waited after
each step (`3`); `start_frames`, before the first one (`10`). Keep the defaults unless a
comment says why. `screen`, `settle_ms` and `start_ms` are for apps that don't publish
their state: leave them out. Any other key is an error.

A step is a table with one action, and options of that action:

| step | does |
|---|---|
| `{ click = T }` | presses and releases the left button at T; `button = "middle"` or `"right"` for another one |
| `{ right_click = T }`, `{ double_click = T }` | |
| `{ move = T }` | moves the pointer to T (hover) |
| `{ press = T }`, `{ release = T }` | the left button down at T; up at T: a press held (capture it, then release), a drag by hand |
| `{ drag = { from = T, to = T } }` | presses at `from`, moves to `to` in `moves = 8` steps, releases |
| `{ scroll = T, lines = 3 }` | turns the wheel over T: down, or up when `lines` is negative |
| `{ type = "text" }` | types the text (accents and symbols too) where the keyboard focus is: click a TextField first |
| `{ key = "ctrl+a BackSpace" }` | presses and releases keys, one chord after the other (separated by spaces), named as in xdotool: `Return`, `Escape`, `Tab`, `BackSpace`, `Delete`, `Left`, `Right`, `Up`, `Down`, `Home`, `End`, `Page_Up`, `Page_Down`, `F2`, `ctrl+c`, `ctrl+z`, `shift+Left`... |
| `{ key_down = "shift" }`, `{ key_up = "shift" }` | holds a key down; releases it |
| `{ wait_for = T }` | waits until T is shown, 10 s at most, or the step fails: a dialog opening, a text a timer writes |
| `{ wait_frames = 30 }` | waits for frames drawn |
| `{ wait = 500 }` | waits, in milliseconds: only for what depends on time itself |
| `{ capture = "name" }` | captures the window; `region = T` for the part shown of a node (or a `rect`) only; `mask = [T, ...]` for more regions left out of this capture |

`repeat = n` does a click, a right or a double click, a scroll, a text or keys n times.
`note = "..."`, on any step, says why the step is there; it is shown when the step fails.
A capture's name is made of letters, digits, `_` and `-`, and unique in its scenario: it
names files.

A target `T`:

| target | aims at |
|---|---|
| `"create_btn"` | the node with that id: the center of the part of it shown |
| `{ id = "row_*_label" }` | `*` stands for any characters |
| `{ text = "Save" }`, `{ text = "Total: *" }` | the Text or TextEdit showing that text |
| `{ type = "MouseArea" }` | the type, exactly |
| `index = -1` | among the nodes found, in drawing order: `0` the first (the default), `-1` the last, on top |
| `up = 1` | the parent of the node found: `{ text = "OK", up = 1 }` is the button around the label |
| `point = [0.9, 0.5]` | where in the node: fractions of the part shown, `[0.5, 0.5]` by default |
| `offset = [-20, 0]` | pixels added to the point |
| `[120, 40]`, `{ at = [120, 40] }` | a point of the window, in pixels |
| `{ rect = [x, y, w, h] }` | a region of the window, for `mask` and `region` only |

A table finds nodes by `id`, `text` and `type` (one or several), or is an `at` or a `rect`.
A target finding several nodes aims at the first one drawn: add `index`, or a field, when it
matters which. A mask covers all the nodes it finds (each clock of `{ id = "clock_*" }`),
unless `index` chooses one; when it finds none, it masks nothing.

## Writing good scenarios

**Cover the app.** First list, from the code, the screens and states a person can reach
(each page, dialog, menu, popup, list open, empty and full list, error message, selection)
and the behaviors (each handler, each branch of a handler that shows something else). Then
write the journeys that reach them all:
- each feature used the way a person would, to its end: create, then edit, then delete;
- what the app refuses: an empty or invalid input (letters in a number), a value out of
  range, an action without the selection it needs, a return before the departure; capture
  the message, or that nothing changed;
- the limits: a slider at both ends, the first and the last items, a text longer than its
  field, a list scrolled to its end;
- the keyboard: Return to submit, Escape to cancel, the shortcuts (`ctrl+a`, `ctrl+c`,
  `ctrl+v`, `ctrl+x`, `ctrl+z`), the arrows, `shift` to select;
- each way of doing the same thing (a button and its key, a menu and its shortcut), and
  each way out of a dialog (confirm, cancel, a click outside);
- hover (`move`), and what a button shows while pressed (`press`, capture, `release`).

**One journey a scenario.** A scenario stops at its first failing step, which hides what
comes after: keep each one short, about 3 to 10 captures. Capture the first screen in one
scenario of the app (`start`), not in each.

**Capture what a step changed**, once it shows: after a click that opens, adds, selects or
is refused; not after each key. Name the capture after what it shows (`menu_open`,
`row_added`, `return_before_departure`), not after the step.

**Aim robustly**, in this order: an id written in the code; a text shown
(`{ text = "Save" }`, or `{ text = "Save", up = 1 }` for the button around it); an id with a
`point`, for a place in a node (`{ id = "canvas", point = [0.2, 0.8] }`); a point of the
window, last. Never a `generated_id_*`, never a delegate's index for a given item.

**Make each capture the same at each run.**
- Mask what changes by itself: a frame rate (`{ text = "FPS: *", up = 1 }`), a clock, a
  time elapsed, an animation made with a Timer, anything random. Not the caret of a text
  field, which doesn't blink in a scenario, nor what `animate` moves (the values change at
  once).
- Wait for what comes later, a text a timer writes, a dialog shown after a delay:
  `{ wait_for = { text = "Saved" } }`, then the capture. A `wait_for` is also a check: it
  fails when its target never shows.
- The pointer stays where the last step left it, and the capture shows what it hovers. That
  is the same at each run; `{ move = [5, 5] }` first when the hover would hide what the
  capture is for.
- Rely on nothing outside the app: the clipboard is empty at the start (copy before
  pasting), there is no other window and no window manager (no resizing), and the time is
  the machine's (mask what shows it). `today()` of RML is 2026-12-15 at each run; a date the
  app reads otherwise is the machine's.

**Say why.** A comment at the top: what the scenario covers, and what it assumes of the app
(the data at the start, the month a calendar opens on). A `note` on a step whose purpose
isn't obvious, and on each step aiming at a node you took from the code without seeing it
in a state.

## Nodes you can't see

The state shows one screen. What an action shows (a menu, a dialog, the next page) isn't in
it: take its ids and texts from the code, and put a `note` on the first step aiming at it,
saying what you expect ("the dialog delete_btn opens"). When the code doesn't tell an id,
aim by text. When you can't write a journey without seeing a screen, say which: the person
can play the steps leading there with `rml_drive inspect <scenario.toml>`, which then
describes the screen, and give it to you.

## Example

The CRUD state above, and this code (condensed):

```rust
TextField { id: prefix_input  placeholder: "surname prefix..." }
TextField { id: name_input  placeholder: "First name" }
TextField { id: surname_input  placeholder: "Last name" }
Repeater { id: crud_list  model: crud_model
    Rectangle { id: crud_row
        Text { id: crud_row_text  text: format!("{}, {}", $.crud_list.model.surname, $.crud_list.model.name) }
        MouseArea { id: crud_row_ma  on_click: { /* selects the row: has_selection, both fields filled */ } } } }
Button { id: create_btn  text: "Create"  on_click: $.root.pending_action = 1.0 }
Button { id: update_btn  text: "Update"  on_click: if $.root.has_selection { $.root.pending_action = 2.0; } }
Button { id: delete_btn  text: "Delete"  on_click: if $.root.has_selection { $.root.pending_action = 3.0; } }
// The loop: 1 adds a row if the surname isn't empty; 2 updates the row selected if the
// surname isn't empty; 3 deletes it. A new filter prefix unselects the row.
```

What it says: the buttons have ids, their labels and MouseAreas don't. Update and Delete
take the click but check `has_selection`, and the loop refuses an empty surname: refusals
to test. The rows come from a Repeater filtered by the prefix, so their indexes change: aim
at them by text.

A scenario of the refusals (another one covers creating, updating and deleting):

```toml
# 7GUIs CRUD: what the buttons refuse. Create and Update need a surname, Update and Delete
# a row selected; a new filter prefix unselects the row. The list starts with Hans, Emil /
# Max, Mustermann / Roman, Tisch.
app = "7guis_crud"
description = "Create, Update and Delete refused: no surname, no row selected"

steps = [
  { click = "update_btn", note = "no row selected" },
  { click = "delete_btn", note = "no row selected" },
  { capture = "nothing_selected" },
  { click = "name_input" },
  { type = "Ada" },
  { click = "create_btn", note = "no surname" },
  { capture = "no_surname" },

  { click = { text = "Roman, Tisch" } },
  { capture = "selected" },
  { click = "surname_input" },
  { key = "ctrl+a BackSpace" },
  { click = "update_btn", note = "the surname emptied" },
  { capture = "update_refused" },

  { click = "prefix_input" },
  { type = "R" },
  { click = "delete_btn", note = "the new prefix unselected the row" },
  { capture = "delete_refused" },
]
```

## What to answer

1. The screens and behaviors you found in the code, each with the scenario covering it, or
   why none does (what a scenario can't do: a file dialog, another window, a resize).
2. Each scenario in a TOML block, under its file name: `<app>_<journey>.toml`, in
   lowercase, the words separated by `_`.
3. The ids and texts you took from the code without seeing them in a state: what to check
   first when a step fails.

Before answering, check each scenario:
- valid TOML, only the keys above, one action per step, each option with its action;
- no `generated_id_*`, no delegate's index for a given item, a point only where no node
  with an id or a text is;
- each `type` after a click giving the focus to a field;
- each capture after a result, named after it, unique; what changes by itself masked, what
  a timer writes waited for.

## Fixing scenarios

You may get `rml_drive`'s report on scenarios you wrote: fix them. A step that failed reads
`step N (action) [note]: why`, with `error.png`, the screen then, and `error.state`, its
state:
- `no node drawn is id "x" (ids drawn that look like it: ...)`: a wrong id, or a node not
  shown at that step (a menu not open yet, another page shown);
- `...: drawn, but without a size or clipped out`: aim at another node (the TextField rather
  than its TextEdit), or scroll to the node first;
- `N nodes drawn are ...: no index i`: fewer nodes found than the index asks for;
- `still not shown after 10s`: what `wait_for` waits for never came;
- `the app stopped`, with the end of its log, or `the app drew no frame for 20s`: the app
  crashed or froze. Say so: it is a bug of the app, not of the scenario.

A capture that differs from its reference, without a step failing, means the app changed:
the person judges it; don't change the scenario for it.

## If you can run commands

From the directory of the app's crate (`rml_example`), after `cargo build --bins`:
- `../target/debug/rml_drive inspect <app>` describes the first screen, and
  `../target/debug/rml_drive inspect <scenario.toml>` the screen a scenario ends on (or the
  one where a step failed); the state and the capture are in `target/scenarios/inspect/`;
- `../target/debug/rml_drive check <files>` reads scenarios;
- `../target/debug/rml_drive run <files>` plays them. Without references yet, each capture
  is reported as new: look at each one (`target/scenarios/<scenario>/<capture>.png`) and
  check that it shows what its name says. Never `--bless`: the person accepts the
  references.

## Your inputs

After this prompt come:
- `<app>`: the name of the app's binary, the `app` of the scenarios;
- `<source path="...">`: the app's code, a tag per file, and maybe the `.rml` components it
  uses;
- `<state>`: the file the app wrote with `RML_DRIVE_STATE`, or several, each saying how its
  screen was reached.

And maybe: `<inspect>`, what `rml_drive inspect` printed; a picture of the screen;
`<scenarios>`, the scenarios already written for the app, to complete rather than repeat;
`<report>`, rml_drive's report on your scenarios, to fix them.
