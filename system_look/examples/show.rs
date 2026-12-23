//! Shows what is read of the system: `cargo run -p system_look --example show`.

fn main() {
    let start = std::time::Instant::now();
    let look = system_look::read();
    println!("platform: {:?}", look.platform);
    println!("dark:    {:?}", look.dark);
    println!("accent:  {:?}", look.accent);
    match &look.scheme {
        Some(scheme) => println!("scheme:  {scheme:?}"),
        None => println!("scheme:  None"),
    }
    println!("font:    {:?}", look.font);
    println!("icons:   {:?}", look.icon_theme);
    println!("buttons: {:?}", look.buttons);
    println!("title:   {:?}", look.title_bar);
    println!("title font: {:?}, align: {:?}", look.title_font, look.title_align);
    println!("read in {:?}", start.elapsed());
}
