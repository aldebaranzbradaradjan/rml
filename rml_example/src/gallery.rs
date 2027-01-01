use macroquad::prelude::*;
use rml_core::prelude::*;
use rml_macros::rml;

struct ComboModel {
    labels: Vec<String>,
}

impl RmlTableModel for ComboModel {
    fn row_count(&self) -> usize {
        self.labels.len()
    }
    fn col_count(&self) -> usize {
        1
    }
    fn data(&self, row: usize, _col: usize, role: &str) -> AbstractValue {
        match role {
            "label" => AbstractValue::String(self.labels[row].clone()),
            _ => AbstractValue::Null,
        }
    }
}

/// The rows of the ListView: a name and a number.
struct Items(Vec<(String, f32)>);

impl RmlTableModel for Items {
    fn row_count(&self) -> usize {
        self.0.len()
    }
    fn col_count(&self) -> usize {
        1
    }
    fn data(&self, row: usize, _col: usize, role: &str) -> AbstractValue {
        match role {
            "name" => AbstractValue::String(self.0[row].0.clone()),
            "amount" => AbstractValue::Number(self.0[row].1),
            _ => AbstractValue::Null,
        }
    }
}

/// The cells of the Sheet: texts, written by its editor.
struct Cells(Vec<Vec<String>>);

impl RmlTableModel for Cells {
    fn row_count(&self) -> usize {
        self.0.len()
    }
    fn col_count(&self) -> usize {
        self.0[0].len()
    }
    fn data(&self, row: usize, col: usize, role: &str) -> AbstractValue {
        match role {
            "value" => AbstractValue::String(self.0[row][col].clone()),
            _ => AbstractValue::Null,
        }
    }
    fn set_data(&mut self, row: usize, col: usize, role: &str, value: AbstractValue) -> bool {
        if role != "value" {
            return false;
        }
        self.0[row][col] = value.to_string();
        true
    }
}

/// The points of the Graph: a month per row, its name in column 0, then two series.
struct Months;

impl RmlTableModel for Months {
    fn row_count(&self) -> usize {
        12
    }
    fn col_count(&self) -> usize {
        3
    }
    fn data(&self, row: usize, col: usize, role: &str) -> AbstractValue {
        if role != "value" {
            return AbstractValue::Null;
        }
        let names = [
            "jan", "fév", "mar", "avr", "mai", "juin", "juil", "août", "sep", "oct", "nov", "déc",
        ];
        let m = row as f32;
        match col {
            0 => AbstractValue::String(names[row].to_string()),
            1 => AbstractValue::Number((40.0 + 18.0 * (m * 0.6).sin()).round()),
            2 => AbstractValue::Number((25.0 + 10.0 * (m * 0.9 + 1.0).cos()).round()),
            _ => AbstractValue::Null,
        }
    }
    fn header_data(&self, section: usize, horizontal: bool, _role: &str) -> AbstractValue {
        match (horizontal, section) {
            (true, 1) => AbstractValue::String("Ventes".to_string()),
            (true, 2) => AbstractValue::String("Retours".to_string()),
            _ => AbstractValue::Null,
        }
    }
}

// ── Window ────────────────────────────────────────────────────────────────────

fn window_conf() -> Conf {
    // Without the frame of the system: BorderlessWindow draws it.
    rml_core::window::conf(Conf {
        window_title: "RML Gallery".to_owned(),
        window_width: 920,
        // The title bar takes its share of the height.
        window_height: 750,
        window_resizable: true,
        high_dpi: true,
        // X11 (XWayland on a Wayland desktop): only it can remove the frame of the system.
        ..Default::default()
    })
}

#[macroquad::main(window_conf)]
async fn main() {
    let mut engine = rml!(
        import "../rml_components"

        // The root isn't painted when the window is transparent: the frame is one of its
        // children (see BorderlessWindow).
        Node {
            id: root
            anchors: fill

            // The page shown: 0 the basics, 1 the data, 2 the effects and the rest.
            number page: 0

            Palette { id: palette }

            // The frame of the window, drawn by the application (rml_core with the feature
            // `borderless`), in the look of the palette's desktop; the content is its children.
            BorderlessWindow {
                id: gallery_window
                blur_behind: $.gallery_behind.checked
                title: "RML Gallery"
                icon: "applications-graphics"

                FpsCounter {
                    anchors: top | right
                    top_margin: 14
                    right_margin: 18
                }

                Text {
                    text: "Component Gallery"
                    anchors: horizontal_center | top
                    top_margin: 20
                    font_size: 28
                    color: $.palette.text
                }

                // ── Preset switcher ───────────────────────────────────────────

                // The themes of the system, then those built in Palette.
                ThemeSystemSelector {
                    id: theme_choice
                    anchors: right | top
                    right_margin: 50
                    top_margin: 58
                    width: 220
                }

                // ── Pages ─────────────────────────────────────────────────────

                Row {
                    anchors: left | top
                    left_margin: 50
                    top_margin: 60
                    spacing: 6

                    Repeater {
                        id: page_tabs
                        item_count: 3
                        Rectangle {
                            id: page_tab
                            width: 130
                            height: 30
                            radius: 15
                            color: if $.root.page == $.this.index { $.palette.accent } else { $.palette.surface }
                            animate color: 120
                            border_width: 1
                            border_color: $.palette.border
                            Text {
                                anchors: center
                                font_size: 14
                                text: ["Base", "Données", "Effets & divers"][($.page_tab.index as usize).min(2)]
                                color: if $.root.page == $.page_tab.index { WHITE } else { $.palette.text }
                            }
                            MouseArea {
                                anchors: fill
                                on_click: $.root.page = $.page_tab.index
                            }
                        }
                    }
                }

                Node {
                    id: page_basics
                    anchors: fill
                    visible: $.root.page == 0.0

                    // ── Row 1 : Button | Card ─────────────────────────────────────

                    Rectangle {
                        id: row1
                        anchors: horizontal_center | top
                        top_margin: 108
                        width: 820
                        height: 140
                        color: rgba(0, 0, 0, 0)

                        Rectangle {
                            id: sec_btn
                            x: 0
                            width: 390
                            height: 140
                            radius: 8
                            color: $.palette.surface
                            border_width: 1
                            border_color: $.palette.border

                            Text {
                                anchors: top | left
                                left_margin: 14
                                top_margin: 10
                                text: "Button"
                                font_size: 12
                                color: $.palette.text_muted
                            }

                            Row {
                                anchors: center
                                spacing: 10

                                Button {
                                    id: btn_normal
                                    width: 110
                                    text: "Normal"
                                    on_click: $.btn_normal.text = "Clicked!".to_string()
                                }

                                Button {
                                    id: btn_danger
                                    width: 110
                                    base_color: $.palette.danger
                                    text: "Danger"
                                }

                                Button {
                                    width: 110
                                    enabled: false
                                    text: "Désactivé"
                                }
                            }
                        }

                        Rectangle {
                            id: sec_card
                            x: 430
                            width: 390
                            height: 140
                            radius: 8
                            color: $.palette.surface
                            border_width: 1
                            border_color: $.palette.border

                            Text {
                                anchors: top | left
                                left_margin: 14
                                top_margin: 10
                                text: "Card"
                                font_size: 12
                                color: $.palette.text_muted
                            }

                            Card {
                                anchors: center
                                width: 320
                                height: 95

                                Text {
                                    anchors: horizontal_center | top
                                    margins: 10
                                    text: "Info Card"
                                    font_size: 18
                                    color: $.palette.text
                                }

                                Text {
                                    anchors: center
                                    text: "Une carte, avec ce qu'on met dedans."
                                    font_size: 15
                                    color: $.palette.text_muted
                                }
                            }
                        }
                    }

                    // ── Row 2 : CheckBox | TextField ──────────────────────────────

                    Rectangle {
                        id: row2
                        anchors: horizontal_center | top
                        top_margin: 262
                        width: 820
                        height: 170
                        color: rgba(0, 0, 0, 0)

                        Rectangle {
                            id: sec_check
                            x: 0
                            width: 390
                            height: 170
                            radius: 8
                            color: $.palette.surface
                            border_width: 1
                            border_color: $.palette.border

                            Text {
                                anchors: top | left
                                left_margin: 14
                                top_margin: 10
                                text: "CheckBox"
                                font_size: 12
                                color: $.palette.text_muted
                            }

                            Column {
                                anchors: center
                                spacing: 10

                                Row {
                                    spacing: 10

                                    CheckBox {
                                        id: chk_a
                                        checked: false
                                        on_change: $.chk_a.checked = !$.chk_a.checked
                                    }

                                    Text {
                                        anchors: vertical_center
                                        text: "Option A"
                                        font_size: 15
                                        color: $.palette.text
                                    }
                                }

                                Row {
                                    spacing: 10

                                    CheckBox {
                                        id: chk_b
                                        checked: true
                                        check_color: $.palette.danger
                                        on_change: $.chk_b.checked = !$.chk_b.checked
                                    }

                                    Text {
                                        anchors: vertical_center
                                        text: "Option B (danger)"
                                        font_size: 15
                                        color: $.palette.text
                                    }
                                }
                            }
                        }

                        Rectangle {
                            id: sec_tf
                            x: 430
                            width: 390
                            height: 170
                            radius: 8
                            color: $.palette.surface
                            border_width: 1
                            border_color: $.palette.border

                            Text {
                                anchors: top | left
                                left_margin: 14
                                top_margin: 10
                                text: "TextField · TextArea"
                                font_size: 12
                                color: $.palette.text_muted
                            }

                            Column {
                                anchors: horizontal_center | top
                                top_margin: 30
                                width: 320
                                spacing: 6

                                TextField {
                                    width: 320
                                    height: 34
                                    placeholder: "Saisir du texte..."
                                }

                                // Grows from two lines to three, then scrolls.
                                TextArea {
                                    width: 320
                                    min_lines: 2
                                    max_lines: 3
                                    placeholder: "Plusieurs lignes (Entrée)..."
                                }
                            }
                        }
                    }

                    // ── Row 3 : Slider | ComboBox ─────────────────────────────────

                    Rectangle {
                        id: row3
                        anchors: horizontal_center | top
                        top_margin: 446
                        width: 820
                        height: 130
                        color: rgba(0, 0, 0, 0)

                        Rectangle {
                            id: sec_slider
                            x: 0
                            width: 390
                            height: 130
                            radius: 8
                            color: $.palette.surface
                            border_width: 1
                            border_color: $.palette.border

                            Text {
                                anchors: top | left
                                left_margin: 14
                                top_margin: 10
                                text: "Slider"
                                font_size: 12
                                color: $.palette.text_muted
                            }

                            Column {
                                anchors: center
                                spacing: 12

                                Slider {
                                    id: gallery_slider
                                    width: 300
                                    value: 0.4
                                    min: 0
                                    max: 1
                                }

                                Text {
                                    anchors: horizontal_center
                                    text: format!("Valeur : {:.2}", $.gallery_slider.value)
                                    font_size: 15
                                    color: $.palette.text_muted
                                }
                            }
                        }

                        Rectangle {
                            id: sec_combo
                            x: 430
                            width: 390
                            height: 130
                            radius: 8
                            color: $.palette.surface
                            border_width: 1
                            border_color: $.palette.border

                            Text {
                                anchors: top | left
                                left_margin: 14
                                top_margin: 10
                                text: "ComboBox"
                                font_size: 12
                                color: $.palette.text_muted
                            }

                            Column {
                                anchors: center
                                spacing: 10

                                ComboBox {
                                    id: gallery_combo
                                    width: 240
                                    placeholder: "Choisir un langage..."
                                    model_name: "gallery_langs"
                                }

                                Text {
                                    anchors: horizontal_center
                                    text: if $.gallery_combo.selected.is_empty() {
                                            "Aucune sélection".to_string()
                                        } else {
                                            format!("Choisi : {}", $.gallery_combo.selected)
                                        }

                                    font_size: 15
                                    color: $.palette.text_muted
                                }
                            }
                        }
                    }

                    // ── Row 4 : Popup ─────────────────────────────────────────────

                    Rectangle {
                        id: sec_popup
                        anchors: horizontal_center | top
                        top_margin: 592
                        width: 820
                        height: 90
                        radius: 8
                        color: $.palette.surface
                        border_width: 1
                        border_color: $.palette.border

                        Text {
                            anchors: top | left
                            left_margin: 14
                            top_margin: 10
                            text: "Popup"
                            font_size: 12
                            color: $.palette.text_muted
                        }

                        Row {
                            anchors: center
                            spacing: 20

                            Button {
                                width: 160
                                text: "Ouvrir le Popup"
                                on_click: $.gallery_popup.popup_open = true
                            }

                            Text {
                                id: popup_result
                                anchors: vertical_center
                                text: "En attente..."
                                font_size: 15
                                color: $.palette.text_muted
                            }
                        }

                        // A layer: a card hollowed out by `cut` Rectangles, under the shadow of the
                        // shape left.
                        Node {
                            anchors: right | vertical_center
                            right_margin: 30
                            width: 150
                            height: 54
                            layer: true
                            layer_shadow_blur: 12
                            layer_shadow_y: 3
                            layer_shadow_color: rgba(0, 0, 0, 120)

                            Rectangle { anchors: fill  radius: 14  color: $.palette.accent }
                            Rectangle { x: 12  y: 12  width: 30  height: 30  radius: 15  cut: true }
                            Rectangle { x: 54  y: 19  width: 120  height: 16  radius: 8  cut: true }
                        }
                    }
                }

                // ── Page 2 : ListView | Sheet, Graph ──────────────────────────

                Node {
                    id: page_data
                    anchors: fill
                    visible: $.root.page == 1.0

                    Rectangle {
                        id: data_row1
                        anchors: horizontal_center | top
                        top_margin: 108
                        width: 820
                        height: 250
                        color: rgba(0, 0, 0, 0)

                        Rectangle {
                            x: 0
                            width: 390
                            height: 250
                            radius: 8
                            color: $.palette.surface
                            border_width: 1
                            border_color: $.palette.border

                            Text {
                                anchors: top | left
                                left_margin: 14
                                top_margin: 10
                                text: "ListView (1000 lignes, virtuelle)"
                                font_size: 12
                                color: $.palette.text_muted
                            }

                            ListView {
                                id: gallery_list
                                x: 14
                                y: 34
                                width: 362
                                height: 202
                                model: gallery_items
                                model.name: string
                                model.amount: number
                                item_height: 30
                                pool_size: 9

                                Row {
                                    id: gallery_item
                                    height: 30
                                    spacing: 10
                                    Text {
                                        anchors: vertical_center
                                        width: 150
                                        font_size: 14
                                        color: $.palette.text
                                        text: $.gallery_list.model.name.clone()
                                    }
                                    Rectangle {
                                        anchors: vertical_center
                                        height: 10
                                        radius: 5
                                        width: $.gallery_list.model.amount * 1.6
                                        color: $.palette.accent
                                        gradient_color: lighter_color($.palette.accent, 0.25)
                                        gradient_angle: 90
                                    }
                                }
                            }
                        }

                        Rectangle {
                            x: 430
                            width: 390
                            height: 250
                            radius: 8
                            color: $.palette.surface
                            border_width: 1
                            border_color: $.palette.border

                            Text {
                                anchors: top | left
                                left_margin: 14
                                top_margin: 10
                                text: "Sheet (double clic pour éditer)"
                                font_size: 12
                                color: $.palette.text_muted
                            }

                            Sheet {
                                x: 14
                                y: 34
                                width: 362
                                height: 202
                                model: gallery_cells
                                cell_width: 80
                                header_width: 32
                            }
                        }
                    }

                    Rectangle {
                        anchors: horizontal_center | top
                        top_margin: 372
                        width: 820
                        height: 270
                        radius: 8
                        color: $.palette.surface
                        border_width: 1
                        border_color: $.palette.border

                        Text {
                            anchors: top | left
                            left_margin: 14
                            top_margin: 10
                            text: "Graph (molette : défiler, Ctrl + molette : zoom, clic sur la légende)"
                            font_size: 12
                            color: $.palette.text_muted
                        }

                        Graph {
                            x: 14
                            y: 34
                            width: 792
                            height: 222
                            model: "gallery_months"
                            kind: "bar"
                        }
                    }
                }

                // ── Page 3 : FancyButton | gradients | Icon, DatePicker, ContextMenu, Flickable

                Node {
                    id: page_effects
                    anchors: fill
                    visible: $.root.page == 2.0

                    Row {
                        anchors: horizontal_center | top
                        top_margin: 108
                        spacing: 20

                        Rectangle {
                            width: 260
                            height: 150
                            radius: 8
                            color: $.palette.surface
                            border_width: 1
                            border_color: $.palette.border

                            Text {
                                anchors: top | left
                                left_margin: 14
                                top_margin: 10
                                text: "FancyButton"
                                font_size: 12
                                color: $.palette.text_muted
                            }

                            Column {
                                anchors: center
                                spacing: 14
                                FancyButton {
                                    id: fancy_a
                                    width: 180
                                    text: "En relief"
                                    on_click: $.fancy_a.text = "Cliqué !".to_string()
                                }
                                FancyButton {
                                    width: 180
                                    text: "Danger"
                                    base_color: $.palette.danger
                                }
                            }
                        }

                        Rectangle {
                            width: 260
                            height: 150
                            radius: 8
                            color: $.palette.surface
                            border_width: 1
                            border_color: $.palette.border

                            Text {
                                anchors: top | left
                                left_margin: 14
                                top_margin: 10
                                text: "Dégradé, ombre interne"
                                font_size: 12
                                color: $.palette.text_muted
                            }

                            Row {
                                anchors: center
                                spacing: 16

                                // A gradient that turns: a length that stays the same.
                                Rectangle {
                                    id: turning
                                    width: 64
                                    height: 64
                                    radius: 32
                                    color: $.palette.accent
                                    gradient_color: lighter_color($.palette.accent, 0.35)
                                    gradient_length: 64
                                    gradient_angle: 0
                                    Timer {
                                        interval: 0
                                        running: $.root.page == 2.0
                                        on_tick: $.turning.gradient_angle += 90.0 * $.this.frame_time
                                    }
                                }
                                // Pressed in: the shadow inside, from the top left.
                                Rectangle {
                                    width: 64
                                    height: 64
                                    radius: 12
                                    color: $.palette.background
                                    inner_shadow_x: 3
                                    inner_shadow_y: 3
                                    inner_shadow_blur: 6
                                    inner_shadow_color: rgba(0, 0, 0, 90)
                                }
                                // From corner to corner, at 135°.
                                Rectangle {
                                    width: 64
                                    height: 64
                                    radius: 12
                                    color: rgba(255, 196, 120, 255)
                                    gradient_color: rgba(230, 90, 130, 255)
                                    gradient_angle: 135
                                    inner_shadow_x: -2
                                    inner_shadow_y: -2
                                    inner_shadow_blur: 4
                                    inner_shadow_color: rgba(120, 30, 60, 110)
                                }
                            }
                        }

                        Rectangle {
                            width: 260
                            height: 150
                            radius: 8
                            color: $.palette.surface
                            border_width: 1
                            border_color: $.palette.border

                            Text {
                                anchors: top | left
                                left_margin: 14
                                top_margin: 10
                                text: "Icon (thème du système)"
                                font_size: 12
                                color: $.palette.text_muted
                            }

                            Row {
                                anchors: center
                                spacing: 14
                                visible: ::rml_core::SYSTEM
                                Icon { name: "document-save"  size: 32 }
                                Icon { name: "edit-delete"  size: 32 }
                                Icon { name: "folder"  size: 32 }
                                Icon { name: "window-close"  size: 24  tint: $.palette.text }
                            }
                            Text {
                                anchors: center
                                visible: !::rml_core::SYSTEM
                                font_size: 13
                                color: $.palette.text_muted
                                text: "rml_core sans la feature system"
                            }
                        }
                    }

                    Row {
                        anchors: horizontal_center | top
                        top_margin: 278
                        spacing: 20

                        Rectangle {
                            width: 400
                            height: 340
                            radius: 8
                            color: $.palette.surface
                            border_width: 1
                            border_color: $.palette.border

                            Text {
                                anchors: top | left
                                left_margin: 14
                                top_margin: 10
                                text: if $.gallery_date.text.is_empty() {
                                        "DatePicker".to_string()
                                    } else {
                                        format!("DatePicker : {}", $.gallery_date.text)
                                    }
                                font_size: 12
                                color: $.palette.text_muted
                            }

                            DatePicker {
                                id: gallery_date
                                anchors: horizontal_center
                                y: 44
                            }
                        }

                        Column {
                            spacing: 20

                            Rectangle {
                                id: ctx_section
                                width: 400
                                height: 160
                                radius: 8
                                color: $.palette.surface
                                border_width: 1
                                border_color: $.palette.border
                                string chosen: "Clic droit dans la zone."

                                Text {
                                    anchors: top | left
                                    left_margin: 14
                                    top_margin: 10
                                    text: "ContextMenu"
                                    font_size: 12
                                    color: $.palette.text_muted
                                }

                                Rectangle {
                                    id: ctx_zone
                                    x: 14
                                    y: 34
                                    width: 220
                                    height: 110
                                    radius: 6
                                    color: $.palette.background
                                    border_width: 1
                                    border_color: $.palette.border
                                    Text {
                                        anchors: center
                                        font_size: 14
                                        color: $.palette.text
                                        text: $.ctx_section.chosen.clone()
                                    }
                                    MouseArea {
                                        anchors: fill
                                        accepted_buttons: right
                                        on_click: $.gallery_menu.visible = true
                                    }
                                }

                                ContextMenu {
                                    id: gallery_menu
                                    x: 250
                                    y: 34
                                    on_cut_chosen: $.ctx_section.chosen = "Couper".to_string()
                                    on_copy_chosen: $.ctx_section.chosen = "Copier".to_string()
                                    on_paste_chosen: $.ctx_section.chosen = "Coller".to_string()
                                }
                            }

                            Rectangle {
                                width: 400
                                height: 160
                                radius: 8
                                color: $.palette.surface
                                border_width: 1
                                border_color: $.palette.border

                                Text {
                                    anchors: top | left
                                    left_margin: 14
                                    top_margin: 10
                                    text: "Flickable (molette, barres)"
                                    font_size: 12
                                    color: $.palette.text_muted
                                }

                                Flickable {
                                    id: gallery_flick
                                    x: 14
                                    y: 34
                                    width: 372
                                    height: 112
                                    content_width: 600
                                    content_height: 400

                                    Repeater {
                                        item_count: 48
                                        Rectangle {
                                            id: flick_tile
                                            x: ($.this.index % 8.0) * 74.0 - $.gallery_flick.content_x
                                            y: ($.this.index / 8.0).floor() * 66.0 - $.gallery_flick.content_y
                                            width: 66
                                            height: 58
                                            radius: 6
                                            // A checkerboard of two shades.
                                            color: if (($.flick_tile.index % 8.0) + ($.flick_tile.index / 8.0).floor()) % 2.0 == 0.0 {
                                                    $.palette.accent
                                                } else {
                                                    darker_color($.palette.accent, 0.15)
                                                }
                                            gradient_color: lighter_color($.palette.accent, 0.2)
                                            gradient_angle: 135
                                            Text {
                                                anchors: center
                                                font_size: 13
                                                color: WHITE
                                                text: format!("{}", $.flick_tile.index + 1.0)
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }

                    // The blurs: a node blurred with what it contains, and a glass over the page.
                    Rectangle {
                        anchors: horizontal_center | top
                        top_margin: 632
                        width: 820
                        height: 72
                        radius: 8
                        color: $.palette.surface
                        border_width: 1
                        border_color: $.palette.border

                        Text {
                            anchors: top | left
                            left_margin: 14
                            top_margin: 10
                            text: format!("Flou : {:.0}", $.gallery_blur.value)
                            font_size: 12
                            color: $.palette.text_muted
                        }
                        Slider {
                            id: gallery_blur
                            anchors: left | bottom
                            left_margin: 14
                            bottom_margin: 10
                            width: 220
                            max: 40
                            value: 12
                        }
                        Node {
                            x: 270
                            anchors: vertical_center
                            width: 170
                            height: 40
                            layer: true
                            layer_blur: $.gallery_blur.value / 3.0
                            Rectangle { anchors: fill  radius: 10  color: $.palette.accent }
                            Text { anchors: center  font_size: 17  color: WHITE  text: "layer_blur" }
                        }
                        // The desktop through the window, where the system blurs it.
                        CheckBox {
                            id: gallery_behind
                            checked: true
                            x: 470
                            anchors: vertical_center
                            on_change: $.gallery_behind.checked = !$.gallery_behind.checked
                        }
                        Text {
                            x: 502
                            anchors: vertical_center
                            font_size: 13
                            color: $.palette.text
                            text: if $.gallery_behind.checked && !$.gallery_window.blurred { "Bureau flou : pas disponible" } else { "Bureau flou derrière" }
                        }
                    }

                    Rectangle {
                        id: gallery_glass
                        x: 620
                        y: 560
                        width: 230
                        height: 96
                        radius: 16
                        backdrop_blur: $.gallery_blur.value
                        color: { let c = $.palette.surface; Color::new(c.r, c.g, c.b, 0.35) }
                        border_width: 1
                        border_color: rgba(255, 255, 255, 120)
                        shadow_blur: 18
                        shadow_y: 5

                        Text { anchors: center  font_size: 15  align: center  color: $.palette.text  text: "backdrop_blur\nà déplacer à la souris" }

                        MouseArea {
                            id: gallery_glass_area
                            anchors: fill
                            // What is under the glass doesn't see the mouse; the wheel still
                            // scrolls it.
                            consume_mouse_enter: true
                            consume_mouse_leave: true
                            consume_mouse_move: true
                            consume_mouse_down: true
                            consume_mouse_up: true
                            consume_mouse_click: true
                            // Where the mouse took it.
                            number grip_x: 0
                            number grip_y: 0
                            bool is_dragging: false
                            on_mouse_down: {
                                let (x, y) = engine.get_mouse_position();
                                $.gallery_glass_area.grip_x = x - $.gallery_glass.x;
                                $.gallery_glass_area.grip_y = y - $.gallery_glass.y;
                                $.gallery_glass_area.is_dragging = true;
                            }
                            on_mouse_move: if $.gallery_glass_area.is_dragging {
                                // It stays on the page.
                                let (x, y) = engine.get_mouse_position();
                                let most_x = ($.page_effects.computed_width - $.gallery_glass.width).max(0.0);
                                let most_y = ($.page_effects.computed_height - $.gallery_glass.height).max(0.0);
                                $.gallery_glass.x = (x - $.gallery_glass_area.grip_x).clamp(0.0, most_x);
                                $.gallery_glass.y = (y - $.gallery_glass_area.grip_y).clamp(0.0, most_y);
                            }
                        }
                    }
                }

                Popup {
                    id: gallery_popup
                    visible: $.gallery_popup.popup_open
                    bool popup_open: false
                    title: "Confirmation"
                    on_confirm: {
                        $.gallery_popup.popup_open = false;
                        $.popup_result.text = "Confirmé".to_string();
                    }
                    on_cancel: {
                        $.gallery_popup.popup_open = false;
                        $.popup_result.text = "Annulé".to_string();
                    }
                }
            }
        }
    );

    engine.attach_table_model(
        "gallery_langs",
        Box::new(ComboModel {
            labels: ["Rust", "C++", "Go", "Python", "Zig"]
                .iter()
                .map(|s| s.to_string())
                .collect(),
        }),
    );

    engine.attach_table_model(
        "gallery_items",
        Box::new(Items(
            (1..=1000)
                .map(|i| (format!("Élément {i}"), ((i * 37) % 100) as f32))
                .collect(),
        )),
    );
    engine.attach_table_model(
        "gallery_cells",
        Box::new(Cells(
            (0..30)
                .map(|r| {
                    (0..8)
                        .map(|c| {
                            if r < 4 && c < 3 {
                                format!("{}", (r + 1) * (c + 2))
                            } else {
                                String::new()
                            }
                        })
                        .collect()
                })
                .collect(),
        )),
    );
    engine.attach_table_model("gallery_months", Box::new(Months));

    let font = load_ttf_font_from_bytes(include_bytes!("../NotoSans-Regular.ttf")).unwrap();
    engine.add_font("noto_sans".to_string(), font);
    engine.set_default_font("noto_sans");

    loop {
        engine.process_events();
        // The window clears itself: transparent around the frame, the palette's background
        // in it.
        rml_core::draw::draw_root(&mut engine);
        next_frame().await
    }
}
