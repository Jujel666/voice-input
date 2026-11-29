// Іконки у файли: cargo run --example icons -- <папка>
// app.ico — для інсталятора; on/off/rec/busy.ico — превʼю станів трея.
#[path = "../src/icon.rs"]
mod icon;
fn main() {
    let dir = std::env::args().nth(1).unwrap_or_else(|| ".".into());
    std::fs::write(format!("{dir}/app.ico"), icon::ico(&[16, 20, 24, 32, 40, 48, 64, 256], icon::ON)).unwrap();
    for (name, st) in [("on", icon::ON), ("off", icon::OFF), ("rec", icon::REC), ("busy", icon::BUSY)] {
        std::fs::write(format!("{dir}/{name}.ico"), icon::ico(&[16, 32, 128], st)).unwrap();
    }
}
