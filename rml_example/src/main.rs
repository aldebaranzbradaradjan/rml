// This example demonstrates how to use the RML library to create a simple 2D GUI
use rml_core::prelude::*;
use rml_macros::rml;


fn window_conf() -> Conf {
    Conf {
        window_title: "RML Example".to_owned(),
        window_width: 500,
        window_height: 500,
        high_dpi: true,
        ..Default::default()
    }
}

#[macroquad::main(window_conf)]
async fn main() {

    let mut engine = rml!(
        import "../rml_components" as Components

        Node {
            id: root
            anchors: fill
            color: DARKGRAY

            Texture {
                id: background_texture
                anchors: fill
                margins: 10
                source: "Adriaen"
                keep_aspect_ratio: true
            }

            Column {
                id: column
                anchors: center

                Components::Button {
                    number counter: 0
                    top_margin: 0
                    text: format!("Counter: {}", $.this.counter)
                    on_click: { $.this.counter += 1.0; println!("Clicked ! {}", $.this.counter); }
                    font: "noto_sans"
                }

                Components::Button {
                    number counter: 0
                    top_margin: 0
                    text: format!("Counter: {}", $.this.counter)
                    on_click: $.this.counter += 1.0
                    font: "noto_sans"
                }
            }
        }
    );
    
    let font = load_ttf_font_from_bytes(include_bytes!("../NotoSans-Regular.ttf")).unwrap();
    engine.add_font("noto_sans".to_string(), font);

    let texture = Texture2D::from_file_with_format(include_bytes!("../Adriaen_van_Ostade_006.png"), None);
    engine.add_texture("Adriaen".to_string(), texture);

    loop {
        engine.process_events();
        rml_core::draw::draw_root(&mut engine);
        next_frame().await
    }
}
