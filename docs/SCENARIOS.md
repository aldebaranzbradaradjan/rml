# Scenarios: apps driven in a virtual screen

A scenario is a TOML file naming an app and the steps of a journey through it: clicks,
text typed, keys, scrolls, and captures at the moments that matter. `rml_drive` plays each
scenario in its own virtual X screen (Xvfb), drives the mouse and the keyboard with xdotool,
captures the window with xwd, and compares the captures with references accepted before,
or with the captures of another build of the apps.

Scenarios are meant to be written by an LLM from the code of an app: steps aim at nodes
by their ids and texts, as written in the `rml!` tree, and `rml_drive inspect` lists what a
screen shows. Many scenarios cover many screens.

## Quick start

Needs Xvfb, xdotool and xwd (Arch: `xorg-server-xvfb xdotool xorg-xwd`; Debian:
`xvfb xdotool x11-apps`). With xmodmap (`xorg-xmodmap`, `x11-xserver-utils`), accents are
typed safely on a busy machine.

```sh
cargo build --bins          # the apps and rml_drive, in target/debug
cd rml_example              # the scenarios and their references are here
../target/debug/rml_drive run tests/scenarios           # play, compare with the references
../target/debug/rml_drive run --bless tests/scenarios   # accept the captures (look at them first)
../target/debug/rml_drive inspect gallery               # what a scenario can aim at
../target/debug/rml_drive inspect tests/scenarios/crud.toml   # the same, after its steps
../target/debug/rml_drive check tests/scenarios         # only read the files
```

As a test of `rml_example` (played only when `RML_SCENARIOS` is set):

```sh
RML_SCENARIOS=1 cargo test -p rml_example --test scenarios
RML_SCENARIOS=bless cargo test -p rml_example --test scenarios
```

The captures go to `target/scenarios/<scenario>/` (to `target/tmp/scenarios/` from the
test):

| file | what |
|---|---|
| `<capture>.png` | the capture, with its masked regions in a text chunk |
| `<capture>.state` | what the app published of that frame: its nodes, boxes, texts |
| `<capture>.diff.png` | when it differs: the capture faded, the pixels that differ in red, the masked regions in blue |
| `error.png`, `error.state` | the screen when a step failed |
| `app.log`, `xvfb.log` | the output of the app and of Xvfb |

The options: `--bins <dir>` (the apps' binaries, by default the directory of `rml_drive`),
`--app-dir <dir>` (their working directory, by default the directory of the nearest
`Cargo.toml` above the scenario), `--refs <dir>`, `--out <dir>`, `-j <n>` (scenarios played
at the same time, each on its own screen), `-v` (print each step), `--watch [ms]` (see below).

To watch a scenario being played, `--watch`: the screen is a window of the desktop (Xephyr,
`xorg-server-xephyr` or `xserver-xephyr`, which runs under Wayland too), at most 1400 × 900,
the scenarios one after the other, each step printed and followed by a pause (800 ms, or the
milliseconds given: `--watch 1500`). The captures are taken and compared as usual.

## How it works

- **Screen.** `Xvfb -displayfd` picks a free display and says which one when it accepts
  connections: scenarios played at the same time don't race for a number. `-noreset`: the
  server doesn't reset when its last client leaves (each `xdotool` call is a client), which
  made an app starting at that moment fail. The window is focused; the pointer starts out
  of it, nothing hovered.
- **State.** The app is started with `RML_DRIVE_STATE=<dir>/state`. At each frame
  `draw_root` writes the frame's number to `state.frame`, and, when the tree changed, the
  nodes drawn to `state`: id, parent, type, whether it takes the mouse, its box as drawn
  (on the pixels it covers, so that a mask hides what it paints), the part of it shown
  (clipped by its ancestors), its text (the format is in
  `rml_core/src/drive.rs`). A step finds its target there, and waits for frames, not for a
  time. An app without the state (another toolkit, an RML build before this one) can only
  be aimed at by points, and the steps wait by time (`settle_ms`).
- **Steps.** The mouse is moved, pressed and released with 2 frames between (the frame
  being drawn may have read its events already). One wheel step a frame (macroquad keeps
  the last of a frame), each key held a frame. After each step, `settle_frames` frames.
- **Capture.** The state is read, a frame drawn, the window captured, the state read
  again; when it changed (a frame rate), the capture is taken again.
- **Comparison.** A pixel differs when a channel differs by more than `threshold`; a
  capture differs when more than `tolerance` percent of the pixels compared differ. The
  regions masked in either capture are not compared.

## The format

```toml
# What the scenario covers, for whoever reads it.
app = "7guis_crud"                      # a binary of --bins
description = "Create a name, then delete it"
mask = [{ text = "FPS: *", up = 1 }]    # left out of every capture (what changes by itself)

steps = [
  { capture = "start" },
  { click = "name_input" },
  { type = "Ada" },
  { click = "surname_input" },
  { type = "Lovelace" },
  { click = "create_btn" },
  { capture = "created" },
  { click = { text = "Lovelace, Ada" } },
  { click = "delete_btn" },
  { capture = "deleted" },
]
```

The settings, all optional but `app` and `steps`:

| key | default | |
|---|---|---|
| `app` | | the binary |
| `description` | `""` | |
| `args` | `[]` | arguments of the app |
| `files` | | a directory beside the scenario, with the files the app reads and writes: the app runs in a new copy of it (`<out>/<scenario>/app_files`), not in its crate |
| `mask` | `[]` | regions left out of every capture: nodes or `rect`s |
| `threshold` | `2` | a pixel differs when a channel differs by more (0 to 255) |
| `tolerance` | `0` | the percentage of pixels that may differ |
| `settle_frames` | `3` | frames waited after each step |
| `start_frames` | `10` | frames waited after the window appeared |
| `settle_ms`, `start_ms` | `300`, `10000` | the same, for an app that doesn't publish its frames |
| `screen` | `[1920, 1200]` | the size of the virtual screen |

### Steps

A step does one thing:

| step | |
|---|---|
| `{ click = T }` | click with the left button; `button = "right"` or `"middle"` |
| `{ right_click = T }`, `{ double_click = T }` | |
| `{ move = T }` | move the mouse there (hover) |
| `{ press = T }`, `{ release = T }` | the left button down there, up there |
| `{ drag = { from = T, to = T } }` | press at `from`, move to `to` (`moves = 8` steps), release |
| `{ scroll = T, lines = 3 }` | turn the wheel there: down, up when `lines` is negative |
| `{ type = "text" }` | type a text (a TextField must have the focus: click it first) |
| `{ key = "ctrl+a BackSpace" }` | keys, one after the other, xdotool names: `Return`, `Tab`, `Escape`, `BackSpace`, `Delete`, `Left`, `Home`, `End`, `Page_Down`, `F2`, `ctrl+c`, `shift+Left`... |
| `{ key_down = "shift" }`, `{ key_up = "shift" }` | a key kept down, released |
| `{ wait = 500 }` | milliseconds |
| `{ wait_frames = 10 }` | frames drawn |
| `{ wait_for = T }` | until the target is shown (a popup opening, a text written by a timer), 10 s at most |
| `{ capture = "name" }` | capture the window; `region = T` for a part of it, `mask = [T, ...]` for more regions left out |

`repeat = n` repeats a click, a scroll, a text or keys. `note = "..."` says what a step is
for; it is shown when the step fails.

### Targets

| target | aims at |
|---|---|
| `"add_btn"` | the node with that id: the center of the part of it shown |
| `[120, 40]` | that point of the window, in pixels |
| `{ id = "row_*_label" }` | `*` stands for any characters |
| `{ text = "Save" }`, `{ text = "Total: *" }` | a Text or TextEdit showing that text |
| `{ type = "MouseArea" }` | by type |
| `index = 2`, `index = -1` | among the nodes found, in drawing order, the third; the last (on top) |
| `up = 1` | the parent of the node found (`{ text = "OK", up = 1 }`: the button around the text) |
| `point = [0.9, 0.5]` | where in the node: fractions of its box (the center by default) |
| `offset = [10, 0]` | pixels added to the point |
| `{ at = [120, 40] }`, `{ rect = [x, y, w, h] }` | a point; a region (for `mask` and `region`) |

Only the nodes shown count: drawn, with a size, not clipped out (a menu closed is not). A target finding several nodes aims at the first one drawn; a
mask covers them all, unless `index` chooses one. The ids of components are prefixed by the id of their instance:
the text edited of `name_input` is `name_input_input`. The nodes of virtual lists are reused:
`vec_row_3` is the fourth row shown, not the fourth item.

## Writing scenarios with an LLM

The prompt is [SCENARIO_PROMPT.md](SCENARIO_PROMPT.md). Give it whole to the LLM, then:

- the name of the app's binary (`7guis_crud`);
- its code: the file of its `rml!` tree, and the `.rml` components it uses;
- what it shows: the file the app writes when `RML_DRIVE_STATE` names one. Either from
  the app on your desktop, the file following the screen as you use the app:

  ```sh
  cd rml_example
  RML_DRIVE_STATE=/tmp/crud.state cargo run --bin 7guis_crud
  ```

  or as `rml_drive` sees it, with a description: `../target/debug/rml_drive inspect
  7guis_crud` (the state and a capture, `state` and `screen.png`, are in
  `target/scenarios/inspect/7guis_crud/`).

Then:

1. For a screen behind other ones (a dialog, a menu, a page), write the steps that open it
   in a scenario, and `rml_drive inspect that.toml`: it plays them, then describes the
   screen (and says where a step failed). Give that to the LLM.
2. `rml_drive check`, then `rml_drive run`. A failed step names its target and why: ids
   that look like the one asked, a node without a size or clipped out, the app that
   stopped (the end of its log). `error.png` shows the screen then. Give the report to the
   LLM: the prompt says how to fix a scenario.
3. Look at the captures: each one must show what its name says. Then `--bless`.

An LLM that runs commands (an agent) can do 1 and 2 itself: the prompt tells it how, and
not to bless. A test keeps the scenarios of this file and of the prompt valid
(`cargo test -p rml_drive`).

## References and versions

The references are `<scenario dir>/snapshots/<scenario>/<capture>.png`
(`rml_example/tests/scenarios/snapshots/`). Like the snapshots of the visual tests, they
are not committed: the pixels depend on the machine (Mesa, fonts). Accept them with
`--bless` on a machine, after looking at them, then compare on the same machine. A
reference no capture uses anymore is reported, and removed by `--bless`.

To compare two versions, build the other one in a worktree and compare its captures (A)
with those of the current build (B):

```sh
git worktree add ../rml_a <commit>
(cd ../rml_a && cargo build --bins)
cd rml_example
../target/debug/rml_drive ab --a ../../rml_a/target/debug tests/scenarios
```

Both builds must publish their state (this version or a later one), unless the
scenarios aim at points only. The captures go to `target/scenarios/a/` and `b/`.

## Deterministic captures

- A frame rate shown, a clock: `mask = [{ text = "FPS: *", up = 1 }]` (the FpsCounter
  component). A region masked in a reference or in the capture is not compared; it goes a
  pixel past the node, as the edges of its glyphs can.
- What depends on the time is fixed in an app driven (`RML_DRIVE_STATE` set): the animations
  are off, the caret of a text field doesn't blink, a key held doesn't repeat (a slow
  machine would hold it longer), and `today()` is 2026-12-15 (the runner sets
  `RML_DRIVE_DATE`). Nothing to mask for these.
- The files an app reads: `files = "data"`, as in `rml_example/timetracker/tests/scenarios`, whose
  test also reads what the app wrote (`RML_SCENARIOS=1 cargo test -p timetracker --test scenarios`).
- What a Timer writes: `{ wait_for = { text = "Vec: 10001 items*" } }` before capturing.
- After a click the pointer stays over the target: the capture shows it hovered.
- The edges of glyphs vary by 1 when the glyph atlas is filled in another order (a frame
  rate draws its digits as they come): hence `threshold = 2`.

## Later: recording a session

The same format can be written by the app while someone uses it: with
`RML_DRIVE_RECORD=<file.toml>`, the engine would write each input as a step, aimed at the
node under the mouse (`nodes_at`: its id, or its text when the id is generated, or a point
in the nearest node with an id), the text typed as `type`, the keys as `key`, and a
`capture` at a key (F12). Recorded sessions and generated ones would then be played and
compared the same way.
