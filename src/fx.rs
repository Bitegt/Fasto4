//! Анимации: крутящийся вентилятор и экран загрузки.
use eframe::egui::{self, pos2, vec2, Align2, Color32, FontId, Rect, Rounding, Stroke};

pub fn loading(ui: &egui::Ui, logo: egui::TextureId, progress: Option<f32>, text: &str) {
    let r = ui.max_rect();
    let p = ui.painter();
    let t = ui.input(|i| i.time) as f32;
    let c = r.center() - vec2(0.0, 40.0);
    let size = (r.height() * 0.38).min(190.0);
    let pulse = 1.0 + 0.04 * (t * 3.0).sin();
    for i in (1..=6).rev() {
        p.circle_filled(c, size * 0.5 * pulse + i as f32 * 7.0, Color32::from_rgba_unmultiplied(91, 140, 255, 7));
    }
    let rect = Rect::from_center_size(c, vec2(size, size));
    egui::Image::new((logo, rect.size())).rounding(size / 2.0).rotate(t * 3.5, vec2(0.5, 0.5)).paint_at(ui, rect);
    // неподвижная середина с буквами GT
    let k = 0.16;
    let hub = Rect::from_center_size(c, vec2(size, size) * k * 2.0);
    egui::Image::new((logo, hub.size()))
        .uv(Rect::from_min_max(pos2(0.5 - k, 0.5 - k), pos2(0.5 + k, 0.5 + k)))
        .rounding(size * k).paint_at(ui, hub);
    let bar = Rect::from_center_size(c + vec2(0.0, size * 0.5 + 62.0), vec2((r.width() * 0.5).min(340.0), 8.0));
    p.rect_filled(bar, Rounding::same(4.0), Color32::from_white_alpha(20));
    let w = bar.width();
    let (from, to) = match progress {
        Some(v) => (0.0, w * v.clamp(0.0, 1.0)),
        None => {
            let x = (t * 0.7).fract() * w * 1.3;
            ((x - w * 0.3).max(0.0), x.min(w))
        }
    };
    let fill = Rect::from_x_y_ranges(bar.left() + from..=bar.left() + to, bar.y_range());
    p.rect(fill, Rounding::same(4.0), Color32::from_rgb(91, 140, 255), Stroke::NONE);
    p.text(bar.center() + vec2(0.0, 30.0), Align2::CENTER_CENTER, text, FontId::proportional(16.0), Color32::WHITE);
    ui.ctx().request_repaint();
}
