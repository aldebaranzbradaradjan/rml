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
        high_dpi: true,
        ..Default::default()
    }
}

#[macroquad::main(window_conf)]
async fn main() {
    let mut engine = rml!(
        import "components" as UI

        Node {
            id: root
            anchors: fill
            color: DARKGRAY

            UI::Button {
                anchors: center | bottom
                text: "Increment!"
                font: "liberation"

                on_click: {
                    $.root.childrens[0].text = format!("Clicked !");
                    println!("button text {}", $.repeater_example.childrens[0].text);
                    $.repeater_example.childrens[0].text = format!("Reset fils");
                    println!("button text {}", $.root.childrens[0].text);
                }
            }

            Column {
                id: column
                anchors: center

                Repeater {
                    id: repeater_example
                    item_count: 3

                    UI::Button {
                        base_color: rgba(220, 60, 60, 255)
                        text: { format!("Item {}", $.this.index) }
                        font: "liberation"

                        on_click: {
                            println!("Runtime generated button {} clicked!", $.this.id);
                            println!("Test {}", $.repeater_example.childrens[0].id);
                            println!("This button index: {}", $.this.index);
                            println!("Parent child count: {}", $.parent.children_count);
                            println!("This child count: {}", $.this.children_count);
                            println!("Root child count: {}", $.root.children_count);

                            $.this.text = format!("Clicked ! {}", $.this.index);
                            $.root.childrens[0].text = format!("TESTOFTHEDEVIL {}", $.this.index);
                        }
                    }
                }

            }

            Row {
                anchors: center | top

                Repeater {
                    item_count: 5

                    Rectangle {
                        width: 25
                        height: 25
                        color: RED
                    }
                }
            }

        }
    );

    let font = load_ttf_font("./LiberationSerif-Regular.ttf")
        .await
        .unwrap();
    engine.add_font("liberation".to_string(), font);

    loop {
        engine.process_events();
        clear_background(BLACK);
        rml_core::draw::draw_root(&mut engine);
        next_frame().await
    }
}
