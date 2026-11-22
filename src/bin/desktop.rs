#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]
fn main() -> eframe::Result<()> {
    let demo = std::env::args().any(|a| a == "--demo");
    let options = eframe::NativeOptions {
        viewport: eframe::egui::ViewportBuilder::default()
            .with_transparent(true)
            .with_decorations(false)
            .with_inner_size([1080., 760.])
            .with_min_inner_size([650., 520.])
            .with_window_level(eframe::egui::WindowLevel::AlwaysOnTop),
        ..Default::default()
    };
    eframe::run_native(
        "Nexus · Compagnon RP",
        options,
        Box::new(move |cc| Ok(Box::new(nexus_rp::desktop::App::new(cc, demo)?))),
    )
}
