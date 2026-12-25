use std::{fs, io::{Read, Seek, SeekFrom}, path::{Path, PathBuf}, process::Child, sync::mpsc, thread, time::Duration};
use eframe::egui::{self, vec2, Align2, Color32, FontId, Rect, RichText, Rounding, Sense, Stroke};
use crate::{fx, pad::Pad, runner, screen::Screen};
use std::sync::{Arc, atomic::{AtomicU64, Ordering}};

const ACCENT: Color32 = Color32::from_rgb(91, 140, 255);
const BG: Color32 = Color32::from_rgb(9, 10, 14);
const CARD: Color32 = Color32::from_rgb(23, 26, 35);
const DIM: Color32 = Color32::from_rgb(150, 140, 152);

const SIZES: [(usize, usize); 3] = [(1280, 720), (960, 540), (800, 600)];

#[derive(PartialEq, Clone, Copy)]
enum Tab { Files, Favorites, Recent, Settings, Log }

// Строки клавиатуры: символы и коды клавиш X11.
const KEYS: [(&str, u8); 4] = [("1234567890", 10), ("qwertyuiop", 24), ("asdfghjkl", 38), ("zxcvbnm", 52)];

pub struct Fasto4 {
    data: PathBuf,
    dir: PathBuf,
    files: Vec<PathBuf>,
    search: String,
    logo: egui::TextureHandle,
    screen: Screen,
    pad: Pad,
    gamepad: bool,
    tab: Tab,
    favorites: Vec<PathBuf>,
    recent: Vec<PathBuf>,
    size: usize,
    zoom: f32,
    keyboard: bool,
    shift: bool,
    playing: bool,
    child: Option<Child>,
    job: Option<mpsc::Receiver<Result<(), String>>>,
    status: String,
    source: runner::Source,
    total: Arc<AtomicU64>,
    done: Arc<AtomicU64>,
    profile: usize,
    fps: u64,
}

impl Fasto4 {
    pub fn new(ctx: &egui::Context, data: PathBuf, dir: PathBuf, source: runner::Source) -> Self {
        let mut v = egui::Visuals::dark();
        v.panel_fill = BG;
        v.extreme_bg_color = CARD;
        v.selection.stroke = Stroke::new(1.0_f32, ACCENT);
        for w in [&mut v.widgets.inactive, &mut v.widgets.hovered, &mut v.widgets.active] {
            w.rounding = Rounding::same(16.0);
            w.weak_bg_fill = CARD;
        }
        ctx.set_visuals(v);
        ctx.style_mut(|s| {
            s.spacing.button_padding = vec2(14.0, 9.0);
            s.spacing.item_spacing = vec2(10.0, 10.0);
        });
        let img = image::load_from_memory(include_bytes!("../assets/logo.png")).unwrap().to_rgba8();
        let size = [img.width() as usize, img.height() as usize];
        let logo = ctx.load_texture("logo",
            egui::ColorImage::from_rgba_unmultiplied(size, &img), egui::TextureOptions::LINEAR);
        let mut app = Self {
            screen: Screen::new(&data, SIZES[0]), tab: Tab::Files, favorites: load(&data, "favorites"),
            recent: load(&data, "recent"), size: 0, zoom: ctx.zoom_factor(), keyboard: false, shift: false, data, dir, files: vec![], search: String::new(), logo,
            pad: Pad::default(), gamepad: true, playing: false, child: None, job: None, status: "Готов к запуску".into(),
            source, total: Default::default(), done: Default::default(), profile: 1, fps: 30,
        };
        if let Ok(s) = fs::read_to_string(app.data.join("settings")) {
            let mut it = s.split_whitespace();
            app.size = it.next().and_then(|v| v.parse().ok()).filter(|v| *v < SIZES.len()).unwrap_or(0);
            app.zoom = it.next().and_then(|v| v.parse().ok()).unwrap_or(1.0_f32).clamp(0.8, 1.4);
            ctx.set_zoom_factor(app.zoom);
            app.profile = it.next().and_then(|v| v.parse().ok()).filter(|v| *v < 3).unwrap_or(1);
            app.fps = it.next().and_then(|v| v.parse().ok()).filter(|v| [30, 60].contains(v)).unwrap_or(30);
        }
        app.refresh();
        app
    }

    fn refresh(&mut self) {
        self.files = fs::read_dir(&self.dir).into_iter().flatten().flatten()
            .map(|e| e.path())
            .filter(|p| !p.file_name().unwrap_or_default().to_string_lossy().starts_with('.'))
            .filter(|p| p.is_dir() || ext(p) == "exe" || ext(p) == "msi")
            .collect();
        self.files.sort_by_key(|p| (!p.is_dir(), p.clone()));
    }

    fn stop(&mut self) {
        self.pad.release(&mut self.screen);
        if let Some(mut c) = self.child.take() {
            let _ = c.kill();
            let _ = c.wait();
        }
        self.playing = false;
        self.screen = Screen::new(&self.data, SIZES[self.size]);
    }

    fn open(&mut self, path: PathBuf) {
        if path.is_dir() {
            self.dir = path;
            self.search.clear();
            self.refresh();
        } else if !runner::installed(&self.data) {
            self.status = "Сначала установите среду".into();
        } else {
            self.stop();
            match runner::launch(&self.data, &path, SIZES[self.size], self.profile) {
                Ok(c) => {
                    self.child = Some(c);
                    self.playing = true;
                    if path.is_absolute() {
                        self.recent.retain(|p| p != &path);
                        self.recent.insert(0, path);
                        self.recent.truncate(10);
                        save(&self.data, "recent", &self.recent);
                    }
                }
                Err(e) => self.status = format!("Ошибка запуска: {e}"),
            }
        }
    }

    fn player(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            if ui.button("⬅ Меню").clicked() { self.pad.release(&mut self.screen); self.playing = false; }
            ui.toggle_value(&mut self.gamepad, "Геймпад");
            ui.toggle_value(&mut self.keyboard, "Клавиатура");
            if ui.button(RichText::new("⏹").color(ACCENT)).clicked() { self.stop(); }
        });
        if self.keyboard { self.keys(ui); }
        self.screen.update(ui.ctx());
        let Some(tex) = self.screen.texture.clone() else {
            ui.centered_and_justified(|ui| ui.spinner());
            return;
        };
        let avail = ui.available_size();
        let (w, h) = (self.screen.w as f32, self.screen.h as f32);
        let scale = (avail.x / w).min(avail.y / h);
        let (area, _) = ui.allocate_exact_size(avail, Sense::click_and_drag());
        let rect = Rect::from_center_size(area.center(), vec2(w, h) * scale);
        let uv = Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0));
        ui.painter().image(tex.id(), rect, uv, Color32::WHITE);
        self.pad.update(ui, &mut self.screen, area, rect, scale, self.gamepad);
    }

    fn tap(&mut self, code: u8) {
        if self.shift { self.screen.send(2, 50, 0, 0); }
        self.screen.send(2, code, 0, 0);
        self.screen.send(3, code, 0, 0);
        if self.shift { self.screen.send(3, 50, 0, 0); self.shift = false; }
    }

    fn keys(&mut self, ui: &mut egui::Ui) {
        let mut pressed = None;
        ui.scope(|ui| {
            ui.spacing_mut().item_spacing = vec2(3.0, 3.0);
            ui.spacing_mut().button_padding = vec2(2.0, 2.0);
            let width = ((ui.available_width() - 27.0) / 10.0).min(56.0);
            for (row, first) in KEYS {
                ui.horizontal(|ui| {
                    for (i, c) in row.chars().enumerate() {
                        let label = if self.shift { c.to_ascii_uppercase() } else { c };
                        if ui.add_sized([width, 34.0], egui::Button::new(label.to_string())).clicked() {
                            pressed = Some(first + i as u8);
                        }
                    }
                });
            }
            ui.horizontal_wrapped(|ui| {
                ui.toggle_value(&mut self.shift, "Shift");
                for (name, code) in [("Пробел", 65), ("⌫", 22), ("Enter", 36), ("Esc", 9), ("Tab", 23),
                    (".", 60), ("-", 20), ("/", 61), ("⬅", 113), ("⬆", 111), ("⬇", 116), ("➡", 114)] {
                    if ui.button(name).clicked() { pressed = Some(code); }
                }
            });
        });
        if let Some(code) = pressed { self.tap(code); }
    }

    fn header(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            ui.image((self.logo.id(), vec2(58.0, 58.0)));
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                ui.label(RichText::new("Fasto4").size(28.0).strong().color(Color32::WHITE));
                ui.label(RichText::new(&self.status).color(DIM));
            });
        });
        if self.job.is_some() {
        } else if !runner::installed(&self.data) {
            if ui.button("Установить среду").clicked() {
                let (tx, rx) = mpsc::channel();
                let (data, source) = (self.data.clone(), self.source.clone());
                self.total = Default::default();
                self.done = Default::default();
                let (total, done) = (self.total.clone(), self.done.clone());
                thread::spawn(move || {
                    let _ = tx.send(runner::install(&data, &source, &total, done).map_err(|e| e.to_string()));
                });
                self.job = Some(rx);
            }
        }
        if self.child.is_some() {
            let b = egui::Button::new(RichText::new("▶ Вернуться к программе").strong()).fill(ACCENT);
            if ui.add_sized([ui.available_width(), 46.0], b).clicked() { self.playing = true; }
        }
    }

    fn list(&mut self, ui: &mut egui::Ui) {
        ui.add(egui::TextEdit::singleline(&mut self.search).hint_text("🔍 Поиск")
            .margin(vec2(14.0, 11.0)).desired_width(f32::INFINITY));
        if self.tab == Tab::Files {
            ui.horizontal(|ui| {
                if ui.button("⬆ Назад").clicked() && self.dir.pop() { self.refresh(); }
                if ui.button("⟳ Обновить").clicked() { self.refresh(); }
            });
            ui.label(RichText::new(self.dir.to_string_lossy()).color(DIM).small());
        }
        let items = match self.tab {
            Tab::Favorites => self.favorites.clone(),
            Tab::Recent => self.recent.clone(),
            _ => self.files.clone(),
        };
        let query = self.search.to_lowercase();
        let (mut chosen, mut star, mut shown) = (None, None, 0);
        egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
            let cols = ((ui.available_width() / 300.0) as usize).max(1);
            let width = (ui.available_width() - 10.0 * (cols as f32 - 1.0)) / cols as f32;
            ui.horizontal_wrapped(|ui| {
            for path in &items {
                let name = path.file_name().unwrap_or_default().to_string_lossy();
                if !name.to_lowercase().contains(&query) { continue }
                shown += 1;
                let (r, resp) = ui.allocate_exact_size(vec2(width, 70.0), Sense::click());
                let star_rect = Rect::from_center_size(r.right_center() - vec2(30.0, 0.0), vec2(48.0, 48.0));
                let p = ui.painter();
                let glow = ui.ctx().animate_bool_with_time(resp.id, resp.hovered() || resp.is_pointer_button_down_on(), 0.18);
                let border = Color32::from_white_alpha(18).lerp_to_gamma(ACCENT, glow);
                p.rect(r.expand(glow * 2.0), 18.0, CARD.lerp_to_gamma(Color32::from_rgb(34, 42, 66), glow), Stroke::new(1.5_f32, border));
                let tile = Rect::from_min_size(r.min + vec2(11.0, 11.0), vec2(48.0, 48.0));
                let (kind, color) = if path.is_dir() {
                    ("Папка", Color32::from_rgb(58, 50, 62))
                } else if ext(path) == "msi" {
                    ("Установщик", Color32::from_rgb(122, 84, 220))
                } else {
                    ("Программа", ACCENT)
                };
                let kind = match bits(path) { Some(b) => format!("{kind} · {b} бит"), None => kind.into() };
                p.rect_filled(tile, 12.0, color);
                let letter: String = name.chars().take(1).flat_map(char::to_uppercase).collect();
                p.text(tile.center(), Align2::CENTER_CENTER, letter, FontId::proportional(24.0), Color32::WHITE);
                let clip = p.with_clip_rect(r.shrink2(vec2(56.0, 0.0)).translate(vec2(-4.0, 0.0)));
                let text = r.min + vec2(72.0, 0.0);
                clip.text(text + vec2(0.0, 25.0), Align2::LEFT_CENTER, &*name, FontId::proportional(17.0), Color32::WHITE);
                clip.text(text + vec2(0.0, 48.0), Align2::LEFT_CENTER, kind, FontId::proportional(13.0), DIM);
                let fav = self.favorites.contains(path);
                let color = if fav { ACCENT } else { DIM };
                p.text(star_rect.center(), Align2::CENTER_CENTER, if fav { "★" } else { "☆" },
                    FontId::proportional(24.0), color);
                if resp.clicked() {
                    if resp.interact_pointer_pos().is_some_and(|q| star_rect.contains(q)) {
                        star = Some(path.clone());
                    } else {
                        chosen = Some(path.clone());
                    }
                }
            }
            });
            if shown == 0 {
                ui.label(RichText::new("Здесь пока пусто").color(DIM));
            }
        });
        if let Some(path) = star {
            if self.favorites.contains(&path) { self.favorites.retain(|p| p != &path); }
            else { self.favorites.push(path); }
            save(&self.data, "favorites", &self.favorites);
        }
        if let Some(path) = chosen {
            if path.is_dir() { self.tab = Tab::Files; }
            self.open(path);
        }
    }

    fn settings(&mut self, ui: &mut egui::Ui) {
        let before = (self.size, self.zoom, self.profile, self.fps);
        ui.heading("Оптимизация");
        ui.horizontal(|ui| {
            for (i, (name, _)) in runner::PROFILES.iter().enumerate() {
                ui.selectable_value(&mut self.profile, i, *name);
            }
        });
        ui.horizontal(|ui| {
            ui.selectable_value(&mut self.fps, 30, "30 кадров (экономия)");
            ui.selectable_value(&mut self.fps, 60, "60 кадров");
        });
        ui.heading("Разрешение окна");
        ui.horizontal(|ui| {
            for (i, (w, h)) in SIZES.iter().enumerate() {
                ui.selectable_value(&mut self.size, i, format!("{w}×{h}"));
            }
        });
        ui.label(RichText::new("Меньше разрешение — быстрее. Применится при запуске.").color(DIM));
        ui.heading("Размер интерфейса");
        ui.horizontal(|ui| {
            for (z, name) in [(0.9_f32, "Мелкий"), (1.1, "Обычный"), (1.3, "Крупный")] {
                ui.selectable_value(&mut self.zoom, z, name);
            }
        });
        if before != (self.size, self.zoom, self.profile, self.fps) {
            ui.ctx().set_zoom_factor(self.zoom);
            let _ = fs::write(self.data.join("settings"), format!("{} {} {} {}", self.size, self.zoom, self.profile, self.fps));
        }
        ui.heading("Инструменты Wine");
        ui.horizontal(|ui| {
            for (tool, name) in [("winecfg", "Настройки"), ("winefile", "Файлы"), ("regedit", "Реестр")] {
                if ui.button(name).clicked() { self.open(tool.into()); }
            }
        });
    }

    fn library(&mut self, ui: &mut egui::Ui) {
        self.header(ui);
        egui::TopBottomPanel::bottom("tabs").frame(egui::Frame::none().inner_margin(4.0)).show_inside(ui, |ui| {
            ui.columns(5, |columns| {
                let tabs = [(Tab::Files, "🗀", "Файлы"), (Tab::Favorites, "★", "Избранное"),
                    (Tab::Recent, "🕓", "Недавние"), (Tab::Settings, "⛭", "Настройки"), (Tab::Log, "🖹", "Лог")];
                for (ui, (tab, icon, name)) in columns.iter_mut().zip(tabs) {
                    let color = if self.tab == tab { ACCENT } else { DIM };
                    let text = RichText::new(format!("{icon}\n{name}")).size(11.0).color(color);
                    ui.vertical_centered(|ui| {
                        if ui.add(egui::Button::new(text).frame(false)).clicked() { self.tab = tab; }
                    });
                }
            });
        });
        egui::CentralPanel::default().frame(egui::Frame::none()).show_inside(ui, |ui| match self.tab {
            Tab::Settings => self.settings(ui),
            Tab::Log => {
                let log = fs::read_to_string(self.data.join("wine.log")).unwrap_or_default();
                if ui.button("Копировать лог").clicked() { ui.ctx().copy_text(log.clone()); }
                egui::ScrollArea::vertical().stick_to_bottom(true).auto_shrink(false).show(ui, |ui| {
                    let mut tail: Vec<&str> = log.lines().rev().take(100).collect();
                    tail.reverse();
                    ui.monospace(if tail.is_empty() { "Лог пуст".into() } else { tail.join("\n") });
                });
            }
            _ => self.list(ui),
        });
    }
}

fn load(data: &Path, name: &str) -> Vec<PathBuf> {
    fs::read_to_string(data.join(name)).unwrap_or_default().lines().map(PathBuf::from).collect()
}

fn save(data: &Path, name: &str, list: &[PathBuf]) {
    let text: Vec<_> = list.iter().map(|p| p.to_string_lossy()).collect();
    let _ = fs::write(data.join(name), text.join("\n"));
}

/// Разрядность из заголовка PE.
fn bits(p: &Path) -> Option<u8> {
    if ext(p) != "exe" { return None }
    let mut f = fs::File::open(p).ok()?;
    let mut head = [0u8; 64];
    f.read_exact(&mut head).ok()?;
    if &head[..2] != b"MZ" { return None }
    let pe = u32::from_le_bytes(head[60..64].try_into().ok()?);
    let mut sig = [0u8; 6];
    f.seek(SeekFrom::Start(pe.into())).ok()?;
    f.read_exact(&mut sig).ok()?;
    match (&sig[..4], u16::from_le_bytes([sig[4], sig[5]])) {
        (b"PE\0\0", 0x14c) => Some(32),
        (b"PE\0\0", 0x8664) => Some(64),
        _ => None,
    }
}

fn ext(p: &Path) -> String {
    p.extension().unwrap_or_default().to_string_lossy().to_lowercase()
}

impl eframe::App for Fasto4 {
    fn update(&mut self, ctx: &egui::Context, _: &mut eframe::Frame) {
        if let Some(Ok(result)) = self.job.as_ref().map(|j| j.try_recv()) {
            self.job = None;
            self.status = match result {
                Ok(()) => "Среда установлена".into(),
                Err(e) => format!("Ошибка установки: {e}"),
            };
            self.refresh();
        }
        if let Some(Ok(Some(code))) = self.child.as_mut().map(|c| c.try_wait()) {
            self.stop();
            self.status = format!("Программа завершилась: {code}");
        }
        let frame = egui::Frame::none().fill(BG)
            .inner_margin(egui::Margin { left: 16.0, right: 16.0, top: 36.0, bottom: 12.0 });
        egui::CentralPanel::default().frame(frame).show(ctx, |ui| {
            let time = ctx.input(|i| i.time);
            if self.job.is_some() {
                let total = self.total.load(Ordering::Relaxed);
                let part = (total > 0).then(|| self.done.load(Ordering::Relaxed) as f32 / total as f32);
                let text = match part {
                    Some(v) => format!("Устанавливаю среду… {:.0}%", v.min(1.0) * 100.0),
                    None => "Устанавливаю среду…".into(),
                };
                fx::loading(ui, self.logo.id(), part, &text);
            } else if time < 1.6 {
                fx::loading(ui, self.logo.id(), Some(time as f32 / 1.4), "Fasto4");
            } else {
                // плавное появление после заставки
                ui.set_opacity(((time - 1.6) / 0.4).min(1.0) as f32);
                if time < 2.0 { ctx.request_repaint(); }
                if self.playing { self.player(ui) } else { self.library(ui) }
            }
        });
        ctx.request_repaint_after(Duration::from_millis(if self.playing { 1000 / self.fps } else { 500 }));
    }
}
