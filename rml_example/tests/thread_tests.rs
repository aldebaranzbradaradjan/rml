// ThreadRunner and `mutex` properties (docs/THREADS.md). No window: a "frame" is
// `poll_threads` + `run_callbacks`, what `process_events` does for the threads.

use std::time::{Duration, Instant};

use rml_core::prelude::*;
use rml_macros::rml;

fn frame(engine: &mut RmlEngine) {
    engine.poll_threads();
    engine.run_callbacks();
}

/// Frames until `cond` holds, for at most 5 s.
fn until(engine: &mut RmlEngine, what: &str, cond: impl Fn(&RmlEngine) -> bool) {
    let start = Instant::now();
    loop {
        frame(engine);
        if cond(engine) {
            return;
        }
        assert!(start.elapsed() < Duration::from_secs(5), "timeout waiting for: {what}");
        std::thread::sleep(Duration::from_millis(1));
    }
}

fn string(engine: &RmlEngine, node: &str, prop: &str) -> String {
    engine.get_string_property_of_node(node, prop, String::new())
}
fn number(engine: &RmlEngine, node: &str, prop: &str) -> f32 {
    engine.get_number_property_of_node(node, prop, -1.0)
}
fn boolean(engine: &RmlEngine, node: &str, prop: &str) -> bool {
    engine.get_bool_property_of_node(node, prop, false)
}
fn set(engine: &mut RmlEngine, node: &str, prop: &str, value: impl Into<AbstractValue>) {
    engine.set_property_of_node(node, prop, value.into());
}

#[test]
fn commands_and_answers() {
    let mut engine = rml!(
        Node {
            id: root
            number answers: 0
            bool stop: false
            bool done: false
            on_ready: $.radar.start()
            on_stop_changed: $.radar.cancel()

            ThreadRunner {
                id: radar
                mutex string state
                mutex string command
                mutex string result
                signal sended
                on_sended: $.root.answers += 1.0
                on_done: $.root.done = true

                run: {
                    $.radar.state = "Radar connected".to_string();
                    while $.radar.wait() {
                        let mut command = $.radar.command.lock();
                        if command.is_empty() { continue; }
                        let answer = format!("OK-{}", *command);
                        command.clear();
                        drop(command);
                        $.radar.result = answer;
                        $.radar.sended();
                    }
                    Ok(())
                }
            }
        }
    );
    frame(&mut engine);
    assert!(boolean(&engine, "radar", "running"));
    until(&mut engine, "connected", |e| string(e, "radar", "state") == "Radar connected");

    for (n, command) in ["IDENT", "TIME", "TIME"].iter().enumerate() {
        set(&mut engine, "radar", "command", *command);
        until(&mut engine, "answer", |e| number(e, "root", "answers") == (n + 1) as f32);
        assert_eq!(string(&engine, "radar", "result"), format!("OK-{command}"));
        until(&mut engine, "command cleared", |e| string(e, "radar", "command").is_empty());
    }

    set(&mut engine, "root", "stop", true);
    until(&mut engine, "end", |e| !boolean(e, "radar", "running"));
    assert!(boolean(&engine, "root", "done"));
    assert_eq!(string(&engine, "radar", "error"), "");
}

#[derive(Debug)]
struct LinkError;
impl std::fmt::Display for LinkError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "radar unplugged")
    }
}
impl std::error::Error for LinkError {}

fn open_link() -> Result<(), LinkError> {
    Err(LinkError)
}

#[test]
fn error_and_panic_end_the_run() {
    let mut engine = rml!(
        Node {
            id: root
            string message: ""
            number which: 0
            on_which_changed: $.job.start()

            ThreadRunner {
                id: job
                mutex number which
                on_error: $.root.message = error.clone()
                run: {
                    if $.job.which == 1.0 {
                        open_link()?;
                    }
                    if $.job.which == 2.0 {
                        panic!("oops");
                    }
                    Ok(())
                }
            }
        }
    );
    frame(&mut engine);
    assert!(!boolean(&engine, "job", "running"), "not started");

    set(&mut engine, "job", "which", 1.0);
    set(&mut engine, "root", "which", 1.0);
    frame(&mut engine);
    until(&mut engine, "error", |e| !boolean(e, "job", "running"));
    assert_eq!(string(&engine, "root", "message"), "radar unplugged");
    assert_eq!(string(&engine, "job", "error"), "radar unplugged");

    set(&mut engine, "job", "which", 2.0);
    set(&mut engine, "root", "which", 2.0);
    frame(&mut engine);
    until(&mut engine, "panic", |e| !boolean(e, "job", "running"));
    assert_eq!(string(&engine, "root", "message"), "panic: oops");
}

#[test]
fn interface_write_waits_for_the_lock() {
    let mut engine = rml!(
        Node {
            id: root
            on_ready: $.w.start()
            ThreadRunner {
                id: w
                mutex string command: "first"
                mutex bool holding
                mutex bool release
                run: {
                    let mut command = $.w.command.lock();
                    $.w.holding = true;
                    while !$.w.release {
                        std::thread::sleep(std::time::Duration::from_millis(1));
                    }
                    *command = "from the thread".to_string();
                    Ok(())
                }
            }
        }
    );
    until(&mut engine, "holding", |e| boolean(e, "w", "holding"));
    // The thread holds `command`: the write of the interface waits for it, without blocking.
    set(&mut engine, "w", "command", "from the interface");
    assert_eq!(string(&engine, "w", "command"), "from the interface");
    set(&mut engine, "w", "release", true);
    until(&mut engine, "end", |e| !boolean(e, "w", "running"));
    frame(&mut engine);
    // Written after the lock was taken: it wins over the write of the thread.
    assert_eq!(string(&engine, "w", "command"), "from the interface");
    assert_eq!(engine.shared_prop("w", "command").get(), AbstractValue::String("from the interface".into()));
}

#[test]
fn reading_a_property_held_by_the_same_thread_fails() {
    let mut engine = rml!(
        Node {
            id: root
            on_ready: $.w.start()
            ThreadRunner {
                id: w
                mutex string command
                run: {
                    let _guard = $.w.command.lock();
                    let _again = $.w.command;
                    Ok(())
                }
            }
        }
    );
    until(&mut engine, "end", |e| !boolean(e, "w", "running"));
    let error = string(&engine, "w", "error");
    assert!(error.contains("holds its lock"), "{error}");
}

#[test]
fn removing_the_node_cancels_the_run() {
    let mut engine = rml!(
        Node {
            id: root
            mutex bool ended
            bool show: true
            Loader {
                id: page
                active: $.root.show
                ThreadRunner {
                    id: w
                    on_ready: $.w.start()
                    run: {
                        while $.w.wait() {}
                        $.root.ended = true;
                        Ok(())
                    }
                }
            }
        }
    );
    frame(&mut engine);
    assert!(boolean(&engine, "w", "running"));
    set(&mut engine, "root", "show", false);
    until(&mut engine, "ended", |e| boolean(e, "root", "ended"));
}

#[test]
fn two_threads_talk_through_a_node() {
    let mut engine = rml!(
        Node {
            id: root
            on_ready: { $.ponger.start(); $.pinger.start(); }
            Node {
                id: bus
                mutex number ping
                mutex number pong
                mutex bool done
            }
            ThreadRunner {
                id: pinger
                run: {
                    for n in 1..=50 {
                        $.bus.ping = n as f32;
                        while $.bus.pong != n as f32 {
                            if !$.pinger.wait() { return Ok(()); }
                        }
                    }
                    $.bus.done = true;
                    Ok(())
                }
            }
            ThreadRunner {
                id: ponger
                run: {
                    while $.ponger.wait() {
                        let ping = $.bus.ping;
                        if ping != $.bus.pong { $.bus.pong = ping; }
                    }
                    Ok(())
                }
            }
        }
    );
    until(&mut engine, "done", |e| boolean(e, "bus", "done"));
    assert_eq!(number(&engine, "bus", "pong"), 50.0);
}

#[test]
fn restart_ignores_the_end_of_the_run_before() {
    let mut engine = rml!(
        Node {
            id: root
            number runs: 0
            number dones: 0
            on_runs_changed: $.w.start()
            ThreadRunner {
                id: w
                mutex number counter
                on_done: $.root.dones += 1.0
                run: {
                    while $.w.wait() {}
                    $.w.counter += 1.0;
                    Ok(())
                }
            }
        }
    );
    frame(&mut engine);
    set(&mut engine, "root", "runs", 1.0);
    frame(&mut engine);
    set(&mut engine, "root", "runs", 2.0); // cancels the first run, starts a second
    until(&mut engine, "first run ended", |e| number(e, "w", "counter") == 1.0);
    for _ in 0..20 {
        frame(&mut engine);
        std::thread::sleep(Duration::from_millis(1));
    }
    assert!(boolean(&engine, "w", "running"), "the second run still runs");
    assert_eq!(number(&engine, "root", "dones"), 0.0, "the end of the first run is ignored");
}

#[test]
fn every_write_of_a_thread_is_seen() {
    let mut engine = rml!(
        Node {
            id: root
            string log: ""
            on_ready: $.w.start()
            Node {
                id: bus
                mutex string said
                on_said_changed: $.root.log += format!("{};", $.bus.said)
            }
            ThreadRunner {
                id: w
                run: {
                    $.bus.said = "Alice: ping 1".to_string();
                    $.bus.said = "Pirate".to_string();
                    $.bus.said = "Bob: pong 2".to_string();
                    $.bus.said = "Pirate".to_string();
                    Ok(())
                }
            }
        }
    );
    until(&mut engine, "end", |e| !boolean(e, "w", "running"));
    frame(&mut engine);
    assert_eq!(string(&engine, "root", "log"), "Alice: ping 1;Pirate;Bob: pong 2;Pirate;");
}

#[test]
fn a_signal_handler_sees_the_state_of_its_emission() {
    let mut engine = rml!(
        Node {
            id: root
            string log: ""
            on_ready: $.w.start()
            ThreadRunner {
                id: w
                mutex string result
                signal sended
                on_sended: $.root.log += format!("{};", $.w.result)
                run: {
                    for answer in ["OK-IDEN", "OK-TIME", "OK-FWRV"] {
                        $.w.result = answer.to_string();
                        $.w.sended();
                    }
                    Ok(())
                }
            }
        }
    );
    until(&mut engine, "end", |e| !boolean(e, "w", "running"));
    frame(&mut engine);
    assert_eq!(string(&engine, "root", "log"), "OK-IDEN;OK-TIME;OK-FWRV;");
}

#[test]
fn signal_call_outside_run() {
    let mut engine = rml!(
        Node {
            id: root
            number pings: 0
            signal ping
            on_ping: $.root.pings += 1.0
            on_ready: { $.root.ping(); $.root.ping(); }
        }
    );
    engine.run_callbacks();
    assert_eq!(number(&engine, "root", "pings"), 2.0);
}

#[test]
fn thread_runner_in_a_component() {
    let mut engine = rml!(
        import "tests/thread_components"
        Node {
            id: root
            bool done: false
            Worker {
                id: first
                target: 5
                on_finished: $.root.done = true
            }
            on_ready: $.first.begin()
        }
    );
    until(&mut engine, "finished", |e| boolean(e, "root", "done"));
    assert_eq!(number(&engine, "first", "count"), 5.0);
}

#[test]
fn a_rust_thread_writes_a_mutex_property() {
    let mut engine = rml!(
        Node {
            id: root
            mutex string status
            number changes: 0
            on_status_changed: $.root.changes += 1.0
        }
    );
    let status = engine.shared_prop("root", "status");
    let handle = std::thread::spawn(move || {
        for s in ["connecting", "connected"] {
            status.set(AbstractValue::String(s.to_string()));
        }
    });
    handle.join().unwrap();
    frame(&mut engine);
    assert_eq!(string(&engine, "root", "status"), "connected");
    assert_eq!(number(&engine, "root", "changes"), 2.0);
}

// ── Shared models ────────────────────────────────────────────────────────────

struct Days(Vec<(String, f32)>);

impl RmlTableModel for Days {
    fn row_count(&self) -> usize {
        self.0.len()
    }
    fn col_count(&self) -> usize {
        1
    }
    fn data(&self, row: usize, _col: usize, role: &str) -> AbstractValue {
        match role {
            "name" => AbstractValue::String(self.0[row].0.clone()),
            "count" => AbstractValue::Number(self.0[row].1),
            _ => AbstractValue::Null,
        }
    }
    fn set_data(&mut self, row: usize, _col: usize, role: &str, value: AbstractValue) -> bool {
        match (role, value) {
            ("name", v) => self.0[row].0 = v.to_string(),
            ("count", AbstractValue::Number(n)) => self.0[row].1 = n,
            _ => return false,
        }
        true
    }
    fn insert_row(&mut self, at: usize, roles: &[(&str, AbstractValue)]) -> bool {
        let mut day = (String::new(), 0.0);
        for (role, value) in roles {
            match (*role, value) {
                ("name", v) => day.0 = v.to_string(),
                ("count", AbstractValue::Number(n)) => day.1 = *n,
                _ => {}
            }
        }
        self.0.insert(at, day);
        true
    }
    fn remove_row(&mut self, row: usize) -> bool {
        self.0.remove(row);
        true
    }
}

/// The names the rows of Repeater `days_view` show, in order.
fn shown(engine: &RmlEngine) -> Vec<String> {
    let rows = engine.get_children_str_ids_by_id("days_view").unwrap_or_default();
    rows.iter().map(|row| engine.get_string_property_of_node(row, "label", "?".to_string())).collect()
}

fn days(names: &[&str]) -> Days {
    Days(names.iter().map(|n| (n.to_string(), 0.0)).collect())
}

#[test]
fn a_thread_fills_a_shared_model_its_views_follow() {
    let mut engine = rml!(
        Node {
            id: root
            bool go: false
            on_go_changed: $.filler.start()
            number seen: -1
            Repeater {
                id: days_view
                model: days
                model.name: string
                Node {
                    id: day
                    string label: { $.days_view.model.name.clone() }
                }
            }
            ThreadRunner {
                id: filler
                signal filled
                on_filled: $.root.seen = $.days.row_count() as f32
                run: {
                    for i in 0..50 {
                        $.days.add("name", format!("d{i}"), "count", i as f32);
                    }
                    $.filler.filled();
                    Ok(())
                }
            }
        }
    );
    engine.attach_shared_model("days", days(&[]));
    engine.run_callbacks();
    set(&mut engine, "root", "go", true);
    until(&mut engine, "filled", |e| number(e, "root", "seen") >= 0.0);
    // The handler of the signal sees every row added before it.
    assert_eq!(number(&engine, "root", "seen"), 50.0);
    until(&mut engine, "all shown", |e| shown(e).len() == 50);
    assert_eq!(shown(&engine)[49], "d49");
}

#[test]
fn both_sides_write_a_shared_model() {
    let mut engine = rml!(
        Node {
            id: root
            bool go: false
            on_go_changed: $.writer.start()
            Repeater {
                id: days_view
                model: days
                model.name: string
                Node {
                    id: day
                    string label: { $.days_view.model.name.clone() }
                }
            }
            ThreadRunner {
                id: writer
                run: {
                    for i in 0..200 {
                        $.days.add("name", format!("t{i}"), "count", 0.0);
                        if i % 10 == 0 {
                            std::thread::yield_now();
                        }
                    }
                    Ok(())
                }
            }
        }
    );
    engine.attach_shared_model("days", days(&["a", "b", "c"]));
    engine.run_callbacks();
    set(&mut engine, "root", "go", true);
    frame(&mut engine);
    // Meanwhile the interface removes the first row and renames the next, every frame.
    let mut removed = 0;
    let mut model = engine.shared_model("days");
    while boolean(&engine, "writer", "running") || removed < 3 {
        if model.row_count() > 1 {
            engine.model_remove_row("days", 0);
            engine.model_set_cell("days", 0, 0, "name", AbstractValue::String(format!("ui{removed}")));
            engine.model_notify_cell("days", 0, 0);
            removed += 1;
        }
        frame(&mut engine);
    }
    frame(&mut engine);
    let rows = 203 - removed;
    assert_eq!(model.row_count(), rows);
    let data: Vec<String> = (0..rows).map(|r| model.get(r, "name").to_string()).collect();
    // The views show the data, row for row.
    assert_eq!(shown(&engine), data);
    assert_eq!(data[0], format!("ui{}", removed - 1));
    assert_eq!(data[rows - 1], "t199");
    model = engine.shared_model("days");
    assert_eq!(model.row_count(), rows);
}

#[test]
fn a_guard_in_a_thread_makes_the_interface_wait() {
    let mut engine = rml!(
        Node {
            id: root
            bool go: false
            on_go_changed: $.holder.start()
            Repeater {
                id: days_view
                model: days
                model.name: string
                Node {
                    id: day
                    string label: { $.days_view.model.name.clone() }
                }
            }
            ThreadRunner {
                id: holder
                mutex bool holding
                run: {
                    let mut days = $.days.lock::<Days>();
                    $.holder.holding = true;
                    std::thread::sleep(std::time::Duration::from_millis(150));
                    days.0[0].0 = "changed".to_string();
                    days.0.push(("pushed".to_string(), 1.0));
                    Ok(())
                }
            }
        }
    );
    engine.attach_shared_model("days", days(&["a"]));
    engine.run_callbacks();
    set(&mut engine, "root", "go", true);
    frame(&mut engine);
    until(&mut engine, "holding", |e| boolean(e, "holder", "holding"));
    let start = Instant::now();
    // Read under the lock of the thread: waits for it, then sees its change.
    let name = engine.model_get_cell("days", 0, 0, "name");
    assert!(start.elapsed() >= Duration::from_millis(50), "did not wait: {:?}", start.elapsed());
    assert_eq!(name.to_string(), "changed");
    until(&mut engine, "views follow the guard", |e| shown(e) == ["changed", "pushed"]);
}

#[test]
fn the_interface_locks_and_replaces_a_shared_model() {
    let mut engine = rml!(
        Node {
            id: root
            bool go: false
            on_go_changed: $.reader.start()
            number total: 0
            bool sum: false
            bool reset: false
            on_sum_changed: {
                let days = $.days.lock::<Days>();
                $.root.total = days.0.iter().map(|d| d.1).sum::<f32>();
            }
            on_reset_changed: $.days.replace(Days(vec![("new".to_string(), 7.0)]))
            Repeater {
                id: days_view
                model: days
                model.name: string
                model.count: number
                Node {
                    id: day
                    string label: { $.days_view.model.name.clone() }
                }
            }
            ThreadRunner {
                id: reader
                mutex number first
                run: {
                    $.reader.first = $.days.get(0, "count");
                    Ok(())
                }
            }
        }
    );
    engine.attach_shared_model("days", Days(vec![("a".into(), 2.0), ("b".into(), 3.0)]));
    engine.run_callbacks();
    set(&mut engine, "root", "sum", true);
    frame(&mut engine);
    assert_eq!(number(&engine, "root", "total"), 5.0);
    set(&mut engine, "root", "reset", true);
    until(&mut engine, "replaced", |e| shown(e) == ["new"]);
    set(&mut engine, "root", "go", true);
    frame(&mut engine);
    until(&mut engine, "read", |e| number(e, "reader", "first") == 7.0);
}

#[test]
fn a_binding_on_the_row_count_of_a_shared_model_follows_it() {
    let mut engine = rml!(
        Node {
            id: root
            bool go: false
            on_go_changed: $.adder.start()
            string shown: format!("{}", $.days.row_count())
            Repeater {
                id: days_view
                model: days
                model.name: string
                Node {
                    id: day
                    string label: { $.days_view.model.name.clone() }
                }
            }
            ThreadRunner {
                id: adder
                run: {
                    for i in 0..300 {
                        $.days.add("name", format!("t{i}"), "count", 0.0);
                        if $.days.row_count() > 30 {
                            $.days.remove(0);
                        }
                        std::thread::sleep(std::time::Duration::from_micros(200));
                    }
                    Ok(())
                }
            }
        }
    );
    engine.attach_shared_model("days", days(&[]));
    engine.run_callbacks();
    set(&mut engine, "root", "go", true);
    frame(&mut engine);
    let mut frames = 0;
    while boolean(&engine, "adder", "running") {
        if frames % 3 == 0 && engine.model_row_count("days") > 2 {
            engine.model_remove_row("days", 1);
        }
        frame(&mut engine);
        frames += 1;
    }
    // Once the thread is done, the text, the views and the data agree.
    frame(&mut engine);
    let rows = engine.model_row_count("days");
    assert_eq!(string(&engine, "root", "shown"), rows.to_string());
    assert_eq!(shown(&engine).len(), rows);
}

/// A `mutex` property written in `run` through a path of nodes (`$.p.status.value` is
/// `$.p_status.value`).
#[test]
fn run_writes_through_a_node_path() {
    let mut engine = rml!(
        Node {
            id: root
            on_ready: $.job.start()
            Node {
                id: p
                Node { id: p_status  mutex number value: 0 }
            }
            ThreadRunner {
                id: job
                run: {
                    $.p.status.value = $.p.status.value + 5.0;
                    Ok(())
                }
            }
        }
    );
    frame(&mut engine);
    until(&mut engine, "the run", |e| !boolean(e, "job", "running"));
    assert_eq!(number(&engine, "p_status", "value"), 5.0);
}

/// The same id in two branches, written in `run` by its path.
#[test]
fn run_writes_by_a_tree_path() {
    let mut engine = rml!(
        Node {
            id: root
            on_ready: $.job.start()
            Node {
                id: p
                Node { id: status  mutex number value: 0 }
            }
            Node {
                id: q
                Node { id: status  mutex number value: 100 }
            }
            ThreadRunner {
                id: job
                run: {
                    $.root.p.status.value = $.p.status.value + 5.0;
                    $.q.status.value = $.q.status.value + 1.0;
                    Ok(())
                }
            }
        }
    );
    frame(&mut engine);
    until(&mut engine, "the run", |e| !boolean(e, "job", "running"));
    assert_eq!(number(&engine, "p_status", "value"), 5.0);
    assert_eq!(number(&engine, "q_status", "value"), 101.0);
}
