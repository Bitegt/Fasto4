use std::{fs, os::unix::net::UnixStream, path::{Path, PathBuf}};
use eframe::egui::{self, ColorImage, TextureHandle, TextureOptions};
use x11rb::{protocol::xtest::ConnectionExt, connection::Connection,
    rust_connection::{DefaultStream, RustConnection}};

pub struct Screen {
    pub w: usize,
    pub h: usize,
    root: PathBuf,
    x: Option<RustConnection>,
    last: Vec<u8>,
    pub texture: Option<TextureHandle>,
}

impl Screen {
    pub fn new(data: &Path, (w, h): (usize, usize)) -> Self {
        Self { w, h, root: data.join("runtime/rootfs/tmp"), x: None, last: Vec::new(), texture: None }
    }

    /// Читает кадр из XWD-файла; текстура обновляется только при изменениях.
    pub fn update(&mut self, ctx: &egui::Context) {
        let (w, h) = (self.w, self.h);
        let Ok(file) = fs::read(self.root.join("fb/Xvfb_screen0")) else { return };
        if file.len() < w * h * 4 { return }
        let pixels = &file[file.len() - w * h * 4..];
        if pixels == self.last.as_slice() { return }
        self.last = pixels.to_vec();
        let mut rgba = Vec::with_capacity(w * h * 4);
        for p in pixels.chunks_exact(4) {
            rgba.extend_from_slice(&[p[2], p[1], p[0], 255]);
        }
        let image = ColorImage::from_rgba_unmultiplied([w, h], &rgba);
        match &mut self.texture {
            Some(t) => t.set(image, TextureOptions::LINEAR),
            None => self.texture = Some(ctx.load_texture("screen", image, TextureOptions::LINEAR)),
        }
    }

    /// type: 2/3 клавиша вниз/вверх, 4/5 кнопка, 6 движение.
    pub fn send(&mut self, kind: u8, detail: u8, x: i16, y: i16) {
        if self.x.is_none() {
            self.x = connect(&self.root.join(".X11-unix/X0"));
        }
        let Some(c) = &self.x else { return };
        let root = c.setup().roots[0].root;
        if c.xtest_fake_input(kind, detail, 0, root, x, y, 0).is_err() || c.flush().is_err() {
            self.x = None;
        }
    }
}

fn connect(path: &Path) -> Option<RustConnection> {
    let socket = UnixStream::connect(path).ok()?;
    let (stream, _) = DefaultStream::from_unix_stream(socket).ok()?;
    RustConnection::connect_to_stream(stream, 0).ok()
}
