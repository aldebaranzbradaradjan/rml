//! ThreadRunner and `mutex` properties (docs/THREADS.md).
//! - Left: a long computation in a thread, with its progress; the interface stays fluid.
//! - Middle: two threads that talk through the `mutex` properties of a node.
//! - Right: a model written by a thread and by the interface (`attach_shared_model`).

use macroquad::prelude::*;
use rml_core::prelude::*;
use rml_macros::rml;

/// Measures: a name and a value. Shared with a thread, so it must be `Send` (no `Rc`).
struct Samples(Vec<(String, f32)>);

impl RmlTableModel for Samples {
    fn row_count(&self) -> usize {
        self.0.len()
    }
    fn col_count(&self) -> usize {
        1
    }
    fn data(&self, row: usize, _col: usize, role: &str) -> AbstractValue {
        match role {
            "name" => AbstractValue::String(self.0[row].0.clone()),
            "value" => AbstractValue::Number(self.0[row].1),
            _ => AbstractValue::Null,
        }
    }
    fn insert_row(&mut self, at: usize, roles: &[(&str, AbstractValue)]) -> bool {
        let mut sample = (String::new(), 0.0);
        for (role, value) in roles {
            match (*role, value) {
                ("name", v) => sample.0 = v.to_string(),
                ("value", AbstractValue::Number(n)) => sample.1 = *n,
                _ => {}
            }
        }
        self.0.insert(at, sample);
        true
    }
    fn remove_row(&mut self, row: usize) -> bool {
        self.0.remove(row);
        true
    }
}

fn window_conf() -> Conf {
    Conf {
        window_title: "Threads".to_owned(),
        window_width: 1280,
        window_height: 480,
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
        import "../rml_components"

        Node {
            id: root
            anchors: fill

            Palette { id: palette }

            // ── 1. A computation in a thread ─────────────────────────────────────
            Card {
                id: simple
                x: 20
                y: 20
                width: 400
                height: 440

                string status: "Counts the primes below 10 000 000, in a thread."

                Text { x: 20  y: 20  font_size: 20  color: $.palette_color("text", BLACK)  text: "A computation in a thread" }
                Text {
                    x: 20
                    y: 60
                    font_size: 15
                    color: $.palette_color("text", BLACK)
                    text: if $.primes.running {
                        format!("{:.0} % — {} primes found", $.primes.progress * 100.0, $.primes.found)
                    } else {
                        $.simple.status.clone()
                    }
                }

                Rectangle {
                    id: gauge
                    x: 20
                    y: 95
                    width: 360
                    height: 20
                    radius: 10
                    clip: true
                    color: $.palette_color("surface_hover", Color::from_rgba(230, 230, 232, 255))
                    Rectangle {
                        height: 20
                        width: $.primes.progress * 360.0
                        color: $.palette_color("accent", Color::from_rgba(74, 144, 217, 255))
                    }
                }

                Button {
                    x: 20
                    y: 135
                    width: 120
                    text: if $.primes.running { "Cancel" } else { "Start" }
                    on_click: if $.primes.running { $.primes.cancel() } else { $.primes.start() }
                }

                // Still moves while the thread computes.
                Text { x: 20  y: 210  font_size: 15  color: $.palette_color("text", BLACK)  text: "The interface stays fluid:" }
                Slider { x: 20  y: 240  width: 360  value: 0.5 }

                // doc:begin thread-primes
                ThreadRunner {
                    id: primes
                    mutex number progress
                    mutex number found
                    on_done: $.simple.status = format!("{} primes below 10 000 000.", $.primes.found)
                    on_error: $.simple.status = format!("Stopped: {error}.")

                    run: {
                        let limit = 10_000_000u32;
                        let mut found = 0;
                        for n in 2..limit {
                            if $.primes.cancelled() {
                                return Err("cancelled".into());
                            }
                            if (2..).take_while(|d| d * d <= n).all(|d| n % d != 0) {
                                found += 1;
                            }
                            if n % 50_000 == 0 {
                                $.primes.progress = n as f32 / limit as f32;
                                $.primes.found = found as f32;

                                $.bus.said = format!("Pirate: pingpong");  // doc:hide
                            }
                        }
                        $.primes.progress = 1.0;
                        $.primes.found = found as f32;
                        Ok(())
                    }
                }
                // doc:end thread-primes
            }

            // ── 2. Two threads talk ──────────────────────────────────────────────
            Card {
                id: talk
                x: 440
                y: 20
                width: 400
                height: 440

                // The last messages, shown below.
                string log: ""

                Text { x: 20  y: 20  font_size: 20  color: $.palette_color("text", BLACK)  text: "Two threads talk" }
                Text {
                    x: 20
                    y: 60
                    font_size: 15
                    color: $.palette_color("text", BLACK)
                    text: "Alice and Bob throw a ball through a node."
                }

                // What they share: whose turn it is, the ball, what was said.
                // doc:begin thread-bus
                Node {
                    id: bus
                    mutex string turn: "alice"
                    mutex number ball
                    mutex string said
                    on_said_changed: {
                        let mut lines: Vec<String> = $.talk.log.lines().map(str::to_string).collect();
                        lines.push($.bus.said.clone());
                        let start = lines.len().saturating_sub(8);
                        $.talk.log = lines[start..].join("\n");
                    }
                }
                // doc:end thread-bus

                Row {
                    x: 20
                    y: 100
                    spacing: 20
                    Rectangle {
                        width: 170
                        height: 50
                        radius: 8
                        color: if $.bus.turn == "alice" && $.alice.running { rgba(255, 200, 120, 255) } else { rgba(235, 235, 238, 255) }
                        animate color: 150
                        Text { anchors: center  font_size: 16  color: rgba(40, 40, 50, 255)  text: "Alice" }
                    }
                    Rectangle {
                        width: 170
                        height: 50
                        radius: 8
                        color: if $.bus.turn == "bob" && $.bob.running { rgba(150, 210, 255, 255) } else { rgba(235, 235, 238, 255) }
                        animate color: 150
                        Text { anchors: center  font_size: 16  color: rgba(40, 40, 50, 255)  text: "Bob" }
                    }
                }

                Text { x: 20  y: 170  font_size: 15  color: $.palette_color("text", BLACK)  text: format!("Ball: {}", $.bus.ball) }
                Text { x: 20  y: 200  font_size: 15  color: $.palette_color("text", BLACK)  text: $.talk.log.clone() }

                Button {
                    x: 20
                    y: 380
                    width: 120
                    text: if $.alice.running { "Stop" } else { "Start" }
                    on_click: {
                        if $.alice.running {
                            $.alice.cancel();
                            $.bob.cancel();
                        } else {
                            $.bus.turn = "alice".to_string();
                            $.bus.ball = 0.0;
                            $.talk.log = String::new();
                            $.alice.start();
                            $.bob.start();
                        }
                    }
                }

                // Each waits for its turn, then throws the ball to the other.
                // doc:begin thread-alice
                ThreadRunner {
                    id: alice
                    run: {
                        loop {
                            while $.bus.turn != "alice" {
                                if !$.alice.wait() { return Ok(()); }
                            }
                            std::thread::sleep(std::time::Duration::from_millis(500));
                            if $.alice.cancelled() { return Ok(()); }
                            $.bus.ball += 1.0;
                            $.bus.said = format!("Alice: ping {}", $.bus.ball);
                            $.bus.turn = "bob".to_string();
                        }
                    }
                }
                // doc:end thread-alice
                ThreadRunner {
                    id: bob
                    run: {
                        loop {
                            while $.bus.turn != "bob" {
                                if !$.bob.wait() { return Ok(()); }
                            }
                            std::thread::sleep(std::time::Duration::from_millis(500));
                            if $.bob.cancelled() { return Ok(()); }
                            $.bus.ball += 1.0;
                            $.bus.said = format!("Bob: pong {}", $.bus.ball);
                            $.bus.turn = "alice".to_string();
                        }
                    }
                }
            }
            // ── 3. A model written by both sides ─────────────────────────────────
            Card {
                id: shared
                x: 860
                y: 20
                width: 400
                height: 440

                Text { x: 20  y: 20  font_size: 20  color: $.palette_color("text", BLACK)  text: "A shared model" }
                Text {
                    x: 20
                    y: 60
                    font_size: 15
                    color: $.palette_color("text", BLACK)
                    text: format!("{} / 30 samples — the thread keeps the last 30", $.samples.row_count())
                }

                ListView {
                    id: sample_list
                    x: 20
                    y: 90
                    width: 360
                    height: 270
                    model: samples
                    model.name: string
                    model.value: number
                    item_height: 30
                    pool_size: 11

                    Row {
                        id: sample_row
                        height: 30
                        spacing: 10
                        Text {
                            width: 200
                            font_size: 15
                            color: $.palette_color("text", BLACK)
                            text: $.sample_list.model.name.clone()
                        }
                        Button {
                            width: 30
                            height: 26
                            text: "×"
                            on_click: $.samples.remove($.sample_row.row)
                        }
                        Rectangle {
                            y: 8
                            height: 14
                            radius: 4
                            width: $.sample_list.model.value
                            color: $.palette_color("accent", Color::from_rgba(74, 144, 217, 255))
                        }
                    }
                }

                Row {
                    x: 20
                    y: 380
                    spacing: 10
                    Button {
                        width: 120
                        text: if $.sampler.running { "Stop" } else { "Start" }
                        on_click: if $.sampler.running { $.sampler.cancel() } else { $.sampler.start() }
                    }
                    // Several rows at once, under the lock: the thread waits meanwhile.
                    Button {
                        width: 150
                        text: "Keep 50 and more"
                        on_click: {
                            let mut samples = $.samples.lock::<Samples>();
                            samples.0.retain(|s| s.1 >= 50.0);
                        }
                    }
                }

                // Adds a sample every 400 ms; past 30, removes the oldest.
                // doc:begin shared-sampler
                ThreadRunner {
                    id: sampler
                    run: {
                        let mut seed = 12345u32;
                        for n in 1.. {
                            std::thread::sleep(std::time::Duration::from_millis(400));
                            if $.sampler.cancelled() {
                                return Ok(());
                            }
                            seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12_345);
                            let value = (seed >> 16) % 100;
                            $.samples.add("name", format!("Sample {n}: {value}"), "value", value as f32);
                            if $.samples.row_count() > 30 {
                                $.samples.remove(0);
                            }
                        }
                        Ok(())
                    }
                }
                // doc:end shared-sampler
            }
        }
    );

    // doc:begin shared-attach
    engine.attach_shared_model("samples", Samples(Vec::new()));
    // doc:end shared-attach

    let font = load_ttf_font_from_bytes(include_bytes!("../NotoSans-Regular.ttf")).unwrap();
    engine.add_font("noto_sans".to_string(), font);
    engine.set_default_font("noto_sans");

    loop {
        engine.process_events();
        clear_background(engine.palette_color("background", Color::from_rgba(239, 241, 245, 255)));
        rml_core::draw::draw_root(&mut engine);
        next_frame().await
    }
}
