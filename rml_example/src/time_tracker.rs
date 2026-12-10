use macroquad::prelude::*;
use rml_core::prelude::*;
use rml_macros::rml;

fn window_conf() -> Conf {
    Conf {
        window_title: "Suivi du temps".to_owned(),
        window_width: 640,
        window_height: 480,
        window_resizable: true,
        platform: miniquad::conf::Platform {
            linux_backend: miniquad::conf::LinuxBackend::WaylandWithX11Fallback,
            ..Default::default()
        },
        ..Default::default()
    }
}

// ── Models ────────────────────────────────────────────────────────────────────
// Both files are in the current directory: a line per row, the fields separated by tabs (a
// description can hold commas and semicolons; a TextField takes no tab or line break).

struct Task {
    activity: String,
    category: String,
    tag: String,
}

/// The tasks, a line each in taches.csv. The file is written again at each change.
struct TaskModel {
    todos: Vec<Task>,
}

/// A line of temps.csv: the time spent on a task.
struct CsvLine {
    activity: String,
    start: String,
    end: String,
    minutes: String,
    category: String,
    description: String,
    tags: String,
}

/// The lines added to temps.csv since the app started. A line added is appended to the
/// file, and kept only if it was written.
#[derive(Default)]
struct CsvModel {
    todos: Vec<CsvLine>,
}

impl TaskModel {
    fn load() -> Self {
        let text = std::fs::read_to_string("taches.csv").unwrap_or_default();
        let todos = (text.lines().filter(|line| !line.is_empty()))
            .map(|line| {
                let mut fields = line.split('\t').map(String::from);
                let mut next = || fields.next().unwrap_or_default();
                Task { activity: next(), category: next(), tag: next() }
            })
            .collect();
        TaskModel { todos }
    }

    fn save(&self) {
        let text: String = (self.todos.iter())
            .map(|task| format!("{}\t{}\t{}\n", task.activity, task.category, task.tag))
            .collect();
        if let Err(e) = std::fs::write("taches.csv", text) {
            eprintln!("taches.csv: {e}");
        }
    }
}

impl RmlTableModel for TaskModel {
    fn row_count(&self) -> usize {
        self.todos.len()
    }

    fn col_count(&self) -> usize {
        1
    }

    fn data(&self, row: usize, _: usize, role: &str) -> AbstractValue {
        let task = &self.todos[row];
        let text = match role {
            "activity" => &task.activity,
            "category" => &task.category,
            "tag" => &task.tag,
            _ => return AbstractValue::Null,
        };
        AbstractValue::String(text.clone())
    }

    fn set_data(&mut self, row: usize, _: usize, role: &str, value: AbstractValue) -> bool {
        let task = &mut self.todos[row];
        let text = match role {
            "activity" => &mut task.activity,
            "category" => &mut task.category,
            "tag" => &mut task.tag,
            _ => return false,
        };
        *text = value.to_string();
        self.save();
        true
    }

    fn insert_row(&mut self, at: usize, roles: &[(&str, AbstractValue)]) -> bool {
        let value = |role: &str| roles.iter().find(|(name, _)| *name == role).map(|(_, value)| value.to_string());
        let task = Task {
            activity: value("activity").unwrap_or_default(),
            category: value("category").unwrap_or_default(),
            tag: value("tag").unwrap_or_default(),
        };
        self.todos.insert(at.min(self.todos.len()), task);
        self.save();
        true
    }

    fn remove_row(&mut self, row: usize) -> bool {
        self.todos.remove(row);
        self.save();
        true
    }
}

impl RmlTableModel for CsvModel {
    fn row_count(&self) -> usize {
        self.todos.len()
    }

    fn col_count(&self) -> usize {
        1
    }

    fn data(&self, row: usize, _: usize, role: &str) -> AbstractValue {
        let line = &self.todos[row];
        let text = match role {
            "activity" => &line.activity,
            "start" => &line.start,
            "end" => &line.end,
            "minutes" => &line.minutes,
            "category" => &line.category,
            "description" => &line.description,
            "tags" => &line.tags,
            _ => return AbstractValue::Null,
        };
        AbstractValue::String(text.clone())
    }

    /// Appended to the file, wherever `engine.model_insert_row` asks for it (at the end).
    fn insert_row(&mut self, _: usize, roles: &[(&str, AbstractValue)]) -> bool {
        use std::io::Write;
        let value = |role: &str| roles.iter().find(|(name, _)| *name == role).map(|(_, value)| value.to_string());
        let line = CsvLine {
            activity: value("activity").unwrap_or_default(),
            start: value("start").unwrap_or_default(),
            end: value("end").unwrap_or_default(),
            minutes: value("minutes").unwrap_or_default(),
            category: value("category").unwrap_or_default(),
            description: value("description").unwrap_or_default(),
            tags: value("tags").unwrap_or_default(),
        };
        let text = format!(
            "{}\t{}\t{}\t{}\t{}\t{}\t{}\n",
            line.activity, line.start, line.end, line.minutes, line.category, line.description, line.tags
        );
        let file = std::fs::OpenOptions::new().create(true).append(true).open("temps.csv");
        match file.and_then(|mut file| file.write_all(text.as_bytes())) {
            Ok(()) => {
                self.todos.push(line);
                true
            }
            Err(e) => {
                eprintln!("temps.csv: {e}");
                false
            }
        }
    }
}

// ── App ───────────────────────────────────────────────────────────────────────

// The time spent on tasks. A task (activité, catégorie, étiquette) is chosen in the list,
// START starts the clock, STOP asks what was done and adds the session to temps.csv. The
// tasks are kept in taches.csv. Both files are in the current directory.
#[macroquad::main(window_conf)]
async fn main() {
    let mut engine = rml!(
        import "components"

        Node {
            id: root
            anchors: fill

            Palette { id: palette }

            // The task chosen (a row of the model `tasks`), and the one edited.
            number selected: -1
            string selected_label: ""
            number editing: -1
            // The session: its task, its start and its end.
            bool running: false
            bool stopping: false
            string session_activity: ""
            string session_category: ""
            string session_tag: ""
            string session_label: ""
            string start: ""
            string end: ""
            string elapsed: "00:00:00"
            string status: "Les sessions sont ajoutées à temps.csv."

            fn now_text() -> String {
                chrono::Local::now().format("%Y-%m-%d %H:%M:%S").to_string()
            }

            fn seconds_between(start: &str, end: &str) -> i64 {
                let parse = |time: &str| chrono::NaiveDateTime::parse_from_str(time, "%Y-%m-%d %H:%M:%S");
                match (parse(start), parse(end)) {
                    (Ok(start), Ok(end)) => (end - start).num_seconds().max(0),
                    _ => 0,
                }
            }

            fn clock_text(seconds: i64) -> String {
                format!("{:02}:{:02}:{:02}", seconds / 3600, seconds / 60 % 60, seconds % 60)
            }

            // Choose task `row` (-1: none), shown by its fields filled in.
            fn select(row: f32) {
                let fields = [$.tasks.get(row, "activity"), $.tasks.get(row, "category"), $.tasks.get(row, "tag")];
                $.root.selected = row;
                $.root.selected_label = fields.into_iter().filter(|field| !field.is_empty()).collect::<Vec<_>>().join(" · ");
            }

            fn add_task() {
                if !$.new_activity.text.trim().is_empty() {
                    $.tasks.add(
                        "activity", $.new_activity.text,
                        "category", $.new_category.text,
                        "tag", $.new_tag.text,
                    );
                    select($.tasks.row_count() as f32 - 1.0);
                    $.new_activity.text = String::new();
                    $.new_category.text = String::new();
                    $.new_tag.text = String::new();
                }
                $.new_activity.focus()
            }

            fn edit_task(row: f32) {
                $.edit_activity.text = $.tasks.get(row, "activity");
                $.edit_category.text = $.tasks.get(row, "category");
                $.edit_tag.text = $.tasks.get(row, "tag");
                $.root.editing = row;
                $.edit_activity.focus()
            }

            fn update_task() {
                if $.edit_activity.text.trim().is_empty() {
                    return;
                }
                let row = $.root.editing;
                $.tasks.set(row, "activity", $.edit_activity.text);
                $.tasks.set(row, "category", $.edit_category.text);
                $.tasks.set(row, "tag", $.edit_tag.text);
                $.tasks.notify(row);
                select($.root.selected);
                $.root.editing = -1.0;
                engine.set_focused_node("");
            }

            fn delete_task(row: f32) {
                $.tasks.remove(row);
                if $.root.selected == row {
                    select(-1.0);
                } else if $.root.selected > row {
                    select($.root.selected - 1.0);
                }
            }

            fn start_stop() {
                if $.root.running {
                    // The session ends now: the popup asks what was done.
                    $.root.end = now_text();
                    $.root.elapsed = clock_text(seconds_between(&$.root.start, &$.root.end));
                    $.root.stopping = true;
                    $.description.text = String::new();
                    $.description.focus();
                } else if $.root.selected >= 0.0 {
                    $.root.session_activity = $.tasks.get($.root.selected, "activity");
                    $.root.session_category = $.tasks.get($.root.selected, "category");
                    $.root.session_tag = $.tasks.get($.root.selected, "tag");
                    $.root.session_label = $.root.selected_label;
                    $.root.start = now_text();
                    $.root.elapsed = clock_text(0);
                    $.root.running = true;
                }
            }

            // Add the session to the model `sessions`: a line of temps.csv.
            fn save_session() {
                let minutes = (seconds_between(&$.root.start, &$.root.end) + 30) / 60;
                let saved = $.sessions.row_count();
                $.sessions.add(
                    "activity", $.root.session_activity,
                    "start", $.root.start,
                    "end", $.root.end,
                    "minutes", minutes.to_string(),
                    "category", $.root.session_category,
                    "description", $.description.text,
                    "tags", $.root.session_tag,
                );
                if $.sessions.row_count() > saved {
                    $.root.status = format!("Ajouté à temps.csv : {}, {} min.", $.root.session_label, minutes);
                    $.root.running = false;
                    $.root.stopping = false;
                    engine.set_focused_node("");
                } else {
                    $.root.status = "Impossible d'écrire dans temps.csv.".to_string();
                }
            }

            // The popup closed without saving: the clock goes on.
            fn resume() {
                $.root.stopping = false;
                engine.set_focused_node("");
            }

            Row {
                id: add_row
                x: 20
                y: 16
                spacing: 8

                TextField { id: new_activity  width: 150  height: 36  placeholder: "Activité"  on_submit: add_task() }
                TextField { id: new_category  width: 150  height: 36  placeholder: "Catégorie"  on_submit: add_task() }
                TextField { id: new_tag  width: 150  height: 36  placeholder: "Étiquette"  on_submit: add_task() }
                Button { id: add_btn  width: 110  height: 36  text: "Ajouter"  on_click: add_task() }
            }

            Rectangle {
                id: task_frame
                x: 20
                y: 64
                width: $.root.computed_width - 40.0
                height: $.root.computed_height - 184.0
                color: $.palette_color("surface", Color::from_rgba(255, 255, 255, 255))
                border_width: 1
                border_color: $.palette_color("border", Color::from_rgba(209, 211, 220, 255))
                radius: 4

                Text {
                    id: no_task
                    visible: $.task_list._total_rows == 0.0
                    anchors: center
                    font_size: 15
                    color: $.palette_color("text_muted", Color::from_rgba(128, 128, 144, 255))
                    text: "Ajoute une tâche : activité, catégorie, étiquette."
                }

                ListView {
                    id: task_list
                    x: 1
                    y: 1
                    width: $.task_frame.computed_width - 2.0
                    height: $.task_frame.computed_height - 2.0
                    model: tasks
                    model.activity: string
                    model.category: string
                    model.tag: string
                    item_height: 36
                    pool_size: ($.task_frame.computed_height / 36.0).ceil() + 2.0

                    Rectangle {
                        id: task_row
                        width: $.task_list.computed_width
                        height: 36
                        color: if $.root.selected == $.task_row.row { Color::from_rgba(74, 144, 217, 50) }
                            else { Color::from_rgba(0, 0, 0, 0) }

                        MouseArea {
                            id: task_row_area
                            anchors: fill
                            on_click: select($.task_row.row)
                        }

                        Text { id: task_activity  x: 12  anchors: vertical_center  font_size: 15  color: $.palette_color("text", Color::from_rgba(28, 28, 34, 255))  text: $.task_list.model.activity.clone() }
                        Text { id: task_category  x: 220  anchors: vertical_center  font_size: 15  color: $.palette_color("text", Color::from_rgba(28, 28, 34, 255))  text: $.task_list.model.category.clone() }
                        Text { id: task_tag  x: 400  anchors: vertical_center  font_size: 15  color: $.palette_color("text", Color::from_rgba(28, 28, 34, 255))  text: $.task_list.model.tag.clone() }

                        // Left of the list's scrollbar.
                        Button {
                            id: task_edit_btn
                            anchors: right | vertical_center
                            right_margin: 56
                            width: 30
                            height: 26
                            text: "E"
                            on_click: edit_task($.task_row.row)
                        }
                        Button {
                            id: task_delete_btn
                            anchors: right | vertical_center
                            right_margin: 20
                            width: 30
                            height: 26
                            text: "X"
                            base_color: $.palette_color("danger", Color::from_rgba(217, 68, 68, 255))
                            on_click: delete_task($.task_row.row)
                        }
                    }
                }
            }

            Rectangle {
                id: session_panel
                x: 20
                y: $.root.computed_height - 108.0
                width: $.root.computed_width - 40.0
                height: 68
                radius: 8
                color: $.palette_color("surface", Color::from_rgba(255, 255, 255, 255))
                border_width: 1
                border_color: $.palette_color("border", Color::from_rgba(209, 211, 220, 255))

                Text {
                    id: session_label
                    x: 16
                    y: 14
                    font_size: 15
                    color: $.palette_color("text", Color::from_rgba(28, 28, 34, 255))
                    text: if $.root.running { $.root.session_label.clone() }
                        else if $.root.selected >= 0.0 { $.root.selected_label.clone() }
                        else { "Choisis une tâche dans la liste.".to_string() }
                }
                Text {
                    id: session_start
                    x: 16
                    y: 40
                    font_size: 13
                    color: $.palette_color("text_muted", Color::from_rgba(128, 128, 144, 255))
                    text: if $.root.running { format!("depuis {}", $.root.start.get(11..16).unwrap_or("")) } else { String::new() }
                }
                Text {
                    id: clock
                    anchors: right | vertical_center
                    right_margin: 172
                    font_size: 28
                    color: $.palette_color("text", Color::from_rgba(28, 28, 34, 255))
                    text: $.root.elapsed
                }
                Button {
                    id: start_stop_btn
                    anchors: right | vertical_center
                    right_margin: 14
                    width: 140
                    height: 44
                    text: if $.root.running { "STOP".to_string() } else { "START".to_string() }
                    base_color: if $.root.running { $.palette_color("danger", Color::from_rgba(217, 68, 68, 255)) }
                        else { $.palette_color("success", Color::from_rgba(61, 173, 104, 255)) }
                    enabled: $.root.running || $.root.selected >= 0.0
                    on_click: start_stop()
                }
            }

            Text {
                id: status
                x: 20
                y: $.root.computed_height - 30.0
                font_size: 13
                color: $.palette_color("text_muted", Color::from_rgba(128, 128, 144, 255))
                text: $.root.status
            }

            Timer {
                id: tick
                interval: 0.5
                running: $.root.running && !$.root.stopping
                on_tick: $.root.elapsed = clock_text(seconds_between(&$.root.start, &now_text()))
            }

            Popup {
                id: edit_popup
                visible: $.root.editing >= 0.0
                title: "Modifier la tâche"
                box_width: 560
                on_confirm: update_task()
                on_cancel: {
                    $.root.editing = -1.0;
                    engine.set_focused_node("");
                }

                Row {
                    id: edit_row
                    anchors: horizontal_center | top
                    top_margin: $.edit_popup.box_top + 70.0
                    spacing: 8

                    TextField { id: edit_activity  width: 168  height: 36  placeholder: "Activité"  on_submit: update_task() }
                    TextField { id: edit_category  width: 168  height: 36  placeholder: "Catégorie"  on_submit: update_task() }
                    TextField { id: edit_tag  width: 168  height: 36  placeholder: "Étiquette"  on_submit: update_task() }
                }
            }

            Popup {
                id: stop_popup
                visible: $.root.stopping
                title: "Description"
                box_width: 460
                confirm_label: "Enregistrer"
                on_confirm: save_session()
                on_cancel: resume()

                Text {
                    id: stop_summary
                    anchors: horizontal_center | top
                    top_margin: $.stop_popup.box_top + 52.0
                    font_size: 13
                    color: $.palette_color("text_muted", Color::from_rgba(128, 128, 144, 255))
                    text: format!("{} — {}", $.root.session_label, $.root.elapsed)
                }
                TextField {
                    id: description
                    anchors: horizontal_center | top
                    top_margin: $.stop_popup.box_top + 78.0
                    width: 420
                    height: 36
                    placeholder: "Ce qui a été fait"
                    on_submit: save_session()
                    on_cancel: resume()
                }
            }
        }
    );

    engine.attach_table_model("tasks", Box::new(TaskModel::load()));
    engine.attach_table_model("sessions", Box::new(CsvModel::default()));

    let font = load_ttf_font("./NotoSans-Regular.ttf").await.unwrap();
    engine.add_font("noto_sans".to_string(), font);
    engine.set_default_font("noto_sans");

    loop {
        engine.process_events();
        clear_background(engine.palette_color("background", Color::from_rgba(239, 241, 245, 255)));
        rml_core::draw::draw_root(&mut engine);
        next_frame().await
    }
}
