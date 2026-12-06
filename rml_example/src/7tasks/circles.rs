use macroquad::prelude::*;
use rml_core::prelude::*;
use rml_macros::rml;

fn window_conf() -> Conf {
    Conf {
        window_title: "7GUIs – 6. Circle Drawer".to_owned(),
        window_width: 580,
        window_height: 500,
        window_resizable: false,
        platform: miniquad::conf::Platform {
            linux_backend: miniquad::conf::LinuxBackend::WaylandWithX11Fallback,
            ..Default::default()
        },
        ..Default::default()
    }
}

#[derive(Clone, Copy)]
struct Circle {
    x: f32,
    y: f32,
    r: f32,
}

const CANVAS_X: f32 = 10.0;
const CANVAS_Y: f32 = 52.0;
const CANVAS_W: f32 = 560.0;
const CANVAS_H: f32 = 390.0;

fn push_history(circles: &[Circle], history: &mut Vec<Vec<Circle>>, idx: &mut usize) {
    history.truncate(*idx + 1);
    history.push(circles.to_vec());
    *idx = history.len() - 1;
}

#[macroquad::main(window_conf)]
async fn main() {
    let mut engine = rml!(
        import "components"

        Node {
            id: root
            anchors: fill
            // Transparent: the circles are drawn before the RML UI, under it.
            color: rgba(0, 0, 0, 0)

            Palette { id: palette }

            bool has_click: false
            number click_x: 0
            number click_y: 0
            bool action_undo: false
            bool action_redo: false
            bool adj_active: false
            number adj_radius: 30

            Row {
                id: btn_bar
                number x: 10
                number y: 10
                spacing: 8

                Button {
                    id: undo_btn
                    width: 80
                    height: 32
                    text: "Undo"
                    base_color: rgba(100, 100, 120, 255)
                    on_click: { $.root.action_undo = true; }
                }

                Button {
                    id: redo_btn
                    width: 80
                    height: 32
                    text: "Redo"
                    base_color: rgba(100, 100, 120, 255)
                    on_click: { $.root.action_redo = true; }
                }

                Text {
                    id: hint_text
                    anchors: vertical_center
                    text: "Left-click: add/select   Right-click: adjust"
                    font_size: 12
                    color: rgba(100, 100, 100, 255)
                }
            }

            Node {
                id: canvas_node
                number x: 10
                number y: 52
                number width: 560
                number height: 390

                MouseArea {
                    id: canvas_ma
                    anchors: fill
                    on_click: {
                        let (mx, my) = macroquad::input::mouse_position();
                        $.root.click_x = mx - $.canvas_node.computed_x;
                        $.root.click_y = my - $.canvas_node.computed_y;
                        $.root.has_click = true;
                    }
                }
            }

            Rectangle {
                id: adj_dialog
                visible: { $.root.adj_active }
                number x: 150
                number y: 170
                number width: 280
                number height: 170
                color: rgba(240, 240, 250, 255)
                border_width: 1
                border_color: rgba(100, 100, 180, 255)
                radius: 8

                // Takes the clicks on the dialog: they don't reach the canvas below.
                MouseArea {
                    id: adj_block_ma
                    anchors: fill
                }

                Text {
                    id: adj_title
                    anchors: horizontal_center | top
                    top_margin: 12
                    font_size: 15
                    text: "Adjust Diameter"
                    color: rgba(50, 50, 50, 255)
                }

                Text {
                    id: adj_value_lbl
                    anchors: horizontal_center | top
                    top_margin: 36
                    font_size: 13
                    text: { format!("Diameter: {:.0} px", $.root.adj_radius * 2.0) }
                    color: rgba(60, 60, 60, 255)
                }

                Rectangle {
                    id: adj_track
                    number x: 20
                    number y: 72
                    number width: 240
                    number height: 10
                    color: rgba(200, 200, 200, 255)
                    radius: 5

                    Rectangle {
                        id: adj_fill
                        number x: 0
                        number y: 0
                        number height: 10
                        number width: { ($.root.adj_radius / 100.0_f32) * 240.0_f32 }
                        color: rgba(70, 130, 180, 255)
                        radius: 5
                    }

                    MouseArea {
                        id: adj_track_ma
                        anchors: fill
                        on_click: {
                            let (mx, _) = macroquad::input::mouse_position();
                            let tx = $.adj_track.computed_x;
                            let tw = $.adj_track.computed_width;
                            let rel = ((mx - tx) / tw).clamp(0.01_f32, 1.0_f32);
                            $.root.adj_radius = rel * 100.0;
                        }
                    }
                }

                Button {
                    id: adj_ok_btn
                    anchors: horizontal_center | top
                    top_margin: 118
                    width: 80
                    height: 32
                    text: "OK"
                    base_color: rgba(70, 130, 180, 255)
                    on_click: { $.root.adj_active = false; }
                }
            }
        }
    );

    let font = load_ttf_font("./LiberationSerif-Regular.ttf").await.unwrap();
    engine.add_font("liberation".to_string(), font);
    engine.set_default_font("liberation");

    let mut circles: Vec<Circle> = Vec::new();
    let mut history: Vec<Vec<Circle>> = vec![vec![]];
    let mut history_idx = 0usize;
    let mut selected: Option<usize> = None;
    let mut adj_was_active = false;

    loop {
        engine.process_events();

        // Handle left-click on canvas
        if engine.get_bool_property_of_node("root", "has_click", false) {
            engine.set_property_of_node("root", "has_click", AbstractValue::Bool(false));
            let lx = engine.get_number_property_of_node("root", "click_x", 0.0);
            let ly = engine.get_number_property_of_node("root", "click_y", 0.0);

            let hit = circles
                .iter()
                .enumerate()
                .find(|(_, c)| (lx - c.x).hypot(ly - c.y) <= c.r)
                .map(|(i, _)| i);

            match hit {
                Some(i) => {
                    selected = Some(i);
                }
                None => {
                    circles.push(Circle {
                        x: lx,
                        y: ly,
                        r: 30.0,
                    });
                    selected = Some(circles.len() - 1);
                    push_history(&circles, &mut history, &mut history_idx);
                }
            }
        }

        // Handle right-click to open adjust dialog
        if is_mouse_button_pressed(MouseButton::Right) {
            let (mx, my) = mouse_position();
            let lx = mx - CANVAS_X;
            let ly = my - CANVAS_Y;
            if (0.0..CANVAS_W).contains(&lx) && (0.0..CANVAS_H).contains(&ly) {
                let hit = circles
                    .iter()
                    .enumerate()
                    .find(|(_, c)| (lx - c.x).hypot(ly - c.y) <= c.r)
                    .map(|(i, _)| i);
                if let Some(i) = hit {
                    selected = Some(i);
                    engine.set_property_of_node(
                        "root",
                        "adj_radius",
                        AbstractValue::Number(circles[i].r),
                    );
                    engine.set_property_of_node("root", "adj_active", AbstractValue::Bool(true));
                }
            }
        }

        // If dialog is active, live-update selected circle radius
        let adj_active = engine.get_bool_property_of_node("root", "adj_active", false);
        if adj_active {
            if let Some(i) = selected {
                if i < circles.len() {
                    let new_r = engine.get_number_property_of_node("root", "adj_radius", 30.0);
                    circles[i].r = new_r;
                }
            }
        }
        // Dialog just closed → push to history
        if adj_was_active && !adj_active {
            push_history(&circles, &mut history, &mut history_idx);
        }
        adj_was_active = adj_active;

        // Handle undo
        if engine.get_bool_property_of_node("root", "action_undo", false) {
            engine.set_property_of_node("root", "action_undo", AbstractValue::Bool(false));
            if history_idx > 0 {
                history_idx -= 1;
                circles = history[history_idx].clone();
                selected = None;
            }
        }

        // Handle redo
        if engine.get_bool_property_of_node("root", "action_redo", false) {
            engine.set_property_of_node("root", "action_redo", AbstractValue::Bool(false));
            if history_idx + 1 < history.len() {
                history_idx += 1;
                circles = history[history_idx].clone();
                selected = None;
            }
        }

        // Draw
        clear_background(engine.palette_color("background", Color::from_rgba(239, 241, 245, 255)));

        // Canvas background (manual, so circles appear on top)
        draw_rectangle(CANVAS_X, CANVAS_Y, CANVAS_W, CANVAS_H, WHITE);
        draw_rectangle_lines(
            CANVAS_X,
            CANVAS_Y,
            CANVAS_W,
            CANVAS_H,
            1.0,
            Color::from_rgba(200, 200, 200, 255),
        );

        // Circles
        for (i, c) in circles.iter().enumerate() {
            let sx = CANVAS_X + c.x;
            let sy = CANVAS_Y + c.y;
            if selected == Some(i) {
                draw_circle(sx, sy, c.r, Color::from_rgba(180, 200, 240, 200));
                draw_circle_lines(sx, sy, c.r, 2.0, Color::from_rgba(60, 100, 180, 255));
            } else {
                draw_circle_lines(sx, sy, c.r, 1.5, Color::from_rgba(80, 80, 80, 255));
            }
        }

        // RML UI on top (buttons bar + dialog)
        rml_core::draw::draw_root(&mut engine);

        next_frame().await
    }
}
