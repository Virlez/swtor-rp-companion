#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]
fn main() -> eframe::Result<()> {
    use nexus_rp::desktop::{App, LaunchMode};
    let mode = match std::env::args().nth(1).as_deref() {
        Some("--demo") => LaunchMode::Demo,
        Some("--community") => LaunchMode::Community,
        _ => LaunchMode::Alpha,
    };
    let options = eframe::NativeOptions {
        viewport: eframe::egui::ViewportBuilder::default()
            .with_icon(
                eframe::icon_data::from_png_bytes(include_bytes!("../../assets/nexus.png"))
                    .expect("Icône Nexus invalide"),
            )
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
        Box::new(move |cc| Ok(Box::new(App::new(cc, mode)?))),
    )
}
