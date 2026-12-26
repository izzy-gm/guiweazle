#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() -> eframe::Result {
    let icon = eframe::icon_data::from_png_bytes(include_bytes!("../assets/icon-256.png")).unwrap_or_default();
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default().with_title("GUIWeazle").with_app_id("guiweazle").with_inner_size([1120.0, 780.0]).with_min_inner_size([900.0, 640.0]).with_icon(icon),
        centered: true,
        ..Default::default()
    };
    eframe::run_native("GUIWeazle", options, Box::new(|cc| Ok(Box::new(guiweazle::ui::App::new(cc)))))
}
