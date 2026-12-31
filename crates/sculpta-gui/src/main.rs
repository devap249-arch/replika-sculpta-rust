//! GUI desktop Sculpta gaya sendiri yang gampang.
//!
//! ```text
//! cargo run -p sculpta-gui                          # jendela GUI
//! cargo run -p sculpta-gui -- --screenshot out/gui.png [--width 1280 --height 800]
//! ```
//!
//! Screenshot headless merender UI egui yang sama via wgpu
//! (SwiftShader di VM tanpa display) — bukti layout, bukan mock.

use sculpta_gui::app::SculptaApp;
use sculpta_gui::headless;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if let Some(i) = args.iter().position(|a| a == "--screenshot") {
        let path = args.get(i + 1).cloned().unwrap_or_else(|| "out/gui.png".into());
        let get = |flag: &str, def: u32| -> u32 {
            args.iter().position(|a| a == flag)
                .and_then(|j| args.get(j + 1))
                .and_then(|v| v.parse().ok())
                .unwrap_or(def)
        };
        match headless::screenshot(std::path::Path::new(&path), get("--width", 1280), get("--height", 800)) {
            Ok(adapter) => println!("screenshot GUI tertulis: {path} (adapter: {adapter})"),
            Err(e) => {
                eprintln!("screenshot gagal: {e}");
                std::process::exit(1);
            }
        }
        return;
    }

    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1280.0, 800.0])
            .with_title("Sculpta — modeling 3D gampang"),
        renderer: eframe::Renderer::Wgpu,
        ..Default::default()
    };
    if let Err(e) = eframe::run_native(
        "Sculpta",
        options,
        Box::new(|_cc| Ok(Box::new(SculptaApp::new_demo()))),
    ) {
        eprintln!("GUI gagal jalan: {e}");
        std::process::exit(1);
    }
}
