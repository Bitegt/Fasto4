//! Экранный геймпад с мультитачем: кнопки превращаются в клавиши и мышь X11.
use std::collections::{HashMap, HashSet};
use eframe::egui::{self, pos2, vec2, Align2, Color32, FontId, Pos2, Rect, Stroke, TouchPhase, Vec2};
use crate::screen::Screen;

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum Out { Key(u8), Mouse(u8) }

#[derive(Clone, Copy)]
enum Kind {
    Button(&'static str, Out),
    /// Клавиши: вверх, влево, вниз, вправо.
    Stick([u8; 4]),
    Look,
}

struct Control { kind: Kind, center: Pos2, radius: f32 }

#[derive(Default)]
pub struct Pad {
    /// палец -> (элемент или None для мыши, позиция)
    touches: HashMap<u64, (Option<usize>, Pos2)>,
    held: HashSet<Out>,
}

fn layout(a: Rect) -> Vec<Control> {
    let u = a.height().min(a.width() * 0.6) / 10.0;
    let at = |x: f32, y: f32| pos2(
        if x >= 0.0 { a.left() + x * u } else { a.right() + x * u },
        if y >= 0.0 { a.top() + y * u } else { a.bottom() + y * u });
    let c = |kind, x, y, r: f32| Control { kind, center: at(x, y), radius: r * u };
    use Kind::*;
    use Out::*;
    vec![
        c(Stick([25, 38, 39, 40]), 2.2, -5.0, 1.5),
        c(Stick([111, 113, 116, 114]), 4.6, -1.7, 1.2),
        c(Look, -4.6, -1.7, 1.3),
        c(Button("A", Key(65)), -2.0, -3.8, 0.65),
        c(Button("B", Key(37)), -0.9, -4.9, 0.65),
        c(Button("X", Key(27)), -3.1, -4.9, 0.65),
        c(Button("Y", Key(26)), -2.0, -6.0, 0.65),
        c(Button("LB", Mouse(3)), 1.2, 1.2, 0.8),
        c(Button("RB", Mouse(1)), -1.2, 1.2, 0.8),
        c(Button("SEL", Key(23)), 3.2, 0.9, 0.55),
        c(Button("START", Key(9)), -3.2, 0.9, 0.55),
    ]
}

/// Отклонение стика от центра, каждая ось в пределах -1..1.
fn tilt(c: &Control, p: Pos2) -> Vec2 {
    let v = (p - c.center) / c.radius;
    if v.length() > 1.0 { v.normalized() } else { v }
}

impl Pad {
    pub fn release(&mut self, screen: &mut Screen) {
        self.touches.clear();
        self.apply(HashSet::new(), screen);
    }

    fn apply(&mut self, now: HashSet<Out>, screen: &mut Screen) {
        for o in self.held.difference(&now) {
            match *o { Out::Key(k) => screen.send(3, k, 0, 0), Out::Mouse(b) => screen.send(5, b, 0, 0) }
        }
        for o in now.difference(&self.held) {
            match *o { Out::Key(k) => screen.send(2, k, 0, 0), Out::Mouse(b) => screen.send(4, b, 0, 0) }
        }
        self.held = now;
    }

    pub fn update(&mut self, ui: &egui::Ui, screen: &mut Screen, area: Rect, image: Rect, scale: f32, visible: bool) {
        let controls = if visible { layout(area) } else { Vec::new() };
        let events = ui.input(|i| i.events.clone());
        for event in events {
            let egui::Event::Touch { id, phase, pos, .. } = event else { continue };
            let to_x = |p: Pos2| {
                let v = (p - image.min) / scale;
                (v.x as i16, v.y as i16)
            };
            match phase {
                TouchPhase::Start if area.contains(pos) => {
                    let hit = controls.iter().position(|c| c.center.distance(pos) <= c.radius * 1.15);
                    // мышью управляет только один палец
                    if hit.is_none() && (!image.contains(pos) || self.touches.values().any(|t| t.0.is_none())) {
                        continue;
                    }
                    if hit.is_none() {
                        let (x, y) = to_x(pos);
                        screen.send(6, 0, x, y);
                        screen.send(4, 1, x, y);
                    }
                    self.touches.insert(id.0, (hit, pos));
                }
                TouchPhase::Move => {
                    if let Some(t) = self.touches.get_mut(&id.0) {
                        t.1 = pos;
                        if t.0.is_none() {
                            let (x, y) = to_x(pos);
                            screen.send(6, 0, x, y);
                        }
                    }
                }
                TouchPhase::End | TouchPhase::Cancel => {
                    if let Some((None, _)) = self.touches.remove(&id.0) {
                        screen.send(5, 1, 0, 0);
                    }
                }
                _ => {}
            }
        }

        let mut now = HashSet::new();
        for &(hit, p) in self.touches.values() {
            let Some(c) = hit.and_then(|i| controls.get(i)) else { continue };
            let v = tilt(c, p);
            match c.kind {
                Kind::Button(_, o) => { now.insert(o); }
                Kind::Stick([up, left, down, right]) => {
                    for (on, key) in [(v.y < -0.35, up), (v.x < -0.35, left), (v.y > 0.35, down), (v.x > 0.35, right)] {
                        if on { now.insert(Out::Key(key)); }
                    }
                }
                // detail = 1: относительное движение мыши
                Kind::Look => screen.send(6, 1, (v.x * 14.0) as i16, (v.y * 14.0) as i16),
            }
        }
        self.apply(now, screen);

        let p = ui.painter();
        let line = Stroke::new(1.5_f32, Color32::from_white_alpha(90));
        for (i, c) in controls.iter().enumerate() {
            let touch = self.touches.values().find(|t| t.0 == Some(i));
            let fill = if touch.is_some() {
                Color32::from_rgba_unmultiplied(91, 140, 255, 130)
            } else {
                Color32::from_black_alpha(90)
            };
            p.circle(c.center, c.radius, fill, line);
            match c.kind {
                Kind::Button(name, _) => {
                    p.text(c.center, Align2::CENTER_CENTER, name, FontId::proportional(c.radius * 0.65), Color32::WHITE);
                }
                _ => {
                    let knob = touch.map_or(Vec2::ZERO, |t| tilt(c, t.1)) * c.radius * 0.6;
                    p.circle_filled(c.center + knob, c.radius * 0.4, Color32::from_white_alpha(110));
                    if matches!(c.kind, Kind::Look) {
                        p.text(c.center + vec2(0.0, -c.radius * 0.7), Align2::CENTER_CENTER, "мышь",
                            FontId::proportional(11.0), Color32::WHITE);
                    }
                }
            }
        }
    }
}
