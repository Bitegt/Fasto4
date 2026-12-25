// Предпросмотр интерфейса на компьютере: cargo run --example preview -- <папка>
fn main() -> eframe::Result {
    let dir: std::path::PathBuf = std::env::args().nth(1).unwrap_or(".".into()).into();
    let options = eframe::NativeOptions {
        viewport: eframe::egui::ViewportBuilder::default().with_inner_size([412.0, 820.0]),
        ..Default::default()
    };
    eframe::run_native("Fasto4", options, Box::new(move |cc| {
        Ok(Box::new(fasto4::ui::Fasto4::new(&cc.egui_ctx, dir.join(".data"), dir,
            std::sync::Arc::new(|| Err(std::io::Error::other("только на Android"))))))
    }))
}
