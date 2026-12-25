use std::{fs, io::{self, Read}, path::{Path, PathBuf}, process::{Child, Command, Stdio}};

use std::sync::{Arc, atomic::{AtomicU64, Ordering}};

/// Открывает архив среды и сообщает его размер.
pub type Source = Arc<dyn Fn() -> io::Result<(Box<dyn Read>, u64)> + Send + Sync>;

struct Counter<R>(R, Arc<AtomicU64>);
impl<R: Read> Read for Counter<R> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let n = self.0.read(buf)?;
        self.1.fetch_add(n as u64, Ordering::Relaxed);
        Ok(n)
    }
}

/// Настройки Box64: скорость против стабильности.
pub const PROFILES: [(&str, [&str; 4]); 3] = [
    ("Стабильность", ["BOX64_DYNAREC_BIGBLOCK=0", "BOX64_DYNAREC_STRONGMEM=2", "BOX64_DYNAREC_FASTNAN=0", "BOX64_DYNAREC_FASTROUND=0"]),
    ("Баланс", ["BOX64_DYNAREC_BIGBLOCK=1", "BOX64_DYNAREC_STRONGMEM=1", "BOX64_DYNAREC_FASTNAN=1", "BOX64_DYNAREC_FASTROUND=1"]),
    ("Скорость", ["BOX64_DYNAREC_BIGBLOCK=2", "BOX64_DYNAREC_STRONGMEM=0", "BOX64_DYNAREC_FASTNAN=1", "BOX64_DYNAREC_FASTROUND=1"]),
];

const SCRIPT: &str = r#"rm -f /tmp/.X0-lock /tmp/.X11-unix/X0; mkdir -p /tmp/fb
Xvfb :0 -nolisten local -screen 0 $RES -fbdir /tmp/fb -nolisten tcp -ac &
sleep 2
W=/opt/wine/bin/wine64; [ -x $W ] || W=/opt/wine/bin/wine
exec box64 $W "$@""#;

pub fn installed(data: &Path) -> bool {
    data.join("runtime/.ready").exists()
}

#[cfg(unix)]
fn chmod_recursive(dir: &Path, mode: &fs::Permissions) {
    if let Ok(entries) = fs::read_dir(dir) {
        for entry in entries.flatten() {
            let p = entry.path();
            if p.is_dir() {
                chmod_recursive(&p, mode);
            } else if p.is_file() {
                let _ = fs::set_permissions(&p, mode.clone());
            }
        }
    }
}

pub fn install(data: &Path, source: &Source, total: &AtomicU64, done: Arc<AtomicU64>) -> io::Result<()> {
    let dir = data.join("runtime");
    if dir.exists() {
        fs::remove_dir_all(&dir)?;
    }
    fs::create_dir_all(dir.join("tmp"))?;

    let mut tar = tar::Archive::new({
        let (reader, len) = source()?;
        total.store(len, Ordering::Relaxed);
        flate2::read::GzDecoder::new(Counter(reader, done))
    });
    tar.set_preserve_permissions(false);
    tar.set_unpack_xattrs(false);

    let mut links = Vec::new();
    for entry in tar.entries()? {
        let mut entry = entry?;
        let name = entry.path()?.into_owned();
        // Android запрещает жёсткие ссылки: копируем их после распаковки.
        if entry.header().entry_type().is_hard_link() {
            let target = entry.link_name()?.ok_or_else(|| io::Error::other("ссылка без цели"))?;
            links.push((name, target.into_owned()));
            continue;
        }
        entry.unpack_in(&dir).map_err(|e| io::Error::other(format!("{}: {e:?}", name.display())))?;
    }
    let root = dir.canonicalize()?;
    for (name, target) in links {
        let from = root.join(&target).canonicalize()?;
        let dest = root.join(&name);
        let parent = dest.parent().ok_or_else(|| io::Error::other("плохой путь"))?.canonicalize()?;
        let plain = name.components().all(|c| !matches!(c, std::path::Component::ParentDir));
        if !plain || !from.starts_with(&root) || !parent.starts_with(&root) {
            return Err(io::Error::other(format!("опасная ссылка: {}", name.display())));
        }
        fs::copy(from, dest)?;
    }

    fs::create_dir_all(dir.join("rootfs/dev/shm"))?;

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = fs::Permissions::from_mode(0o755);
        for bin in ["proot", "loader", "loader32"] {
            let p = dir.join(bin);
            if p.exists() {
                let _ = fs::set_permissions(&p, mode.clone());
            }
        }
        for sub in ["rootfs/bin", "rootfs/usr/bin", "rootfs/usr/local/bin", "rootfs/opt/wine"] {
            chmod_recursive(&dir.join(sub), &mode);
        }
    }

    fs::write(dir.join(".ready"), "")
}

pub fn launch(data: &Path, app: &Path, size: (usize, usize), profile: usize) -> io::Result<Child> {
    let rt: PathBuf = data.join("runtime");
    let log = fs::File::create(data.join("wine.log"))?;
    fs::create_dir_all(rt.join("rootfs/tmp"))?;
    let _ = fs::remove_file(rt.join("rootfs/tmp/fb/Xvfb_screen0"));

    let mut cmd = Command::new(rt.join("proot"));
    cmd.env("PROOT_LOADER", rt.join("loader"))
        .env("PROOT_TMP_DIR", rt.join("tmp"))
        .args(["--kill-on-exit", "-0", "-r"])
        .arg(rt.join("rootfs"))
        .args(["-b", "/dev", "-b", "/proc", "-b", "/sys", "-b", "/sdcard/Download"])
        .arg("-b")
        .arg(format!("{}:/dev/shm", rt.join("rootfs/dev/shm").display()))
        .args(["-w", "/root"])
        .args([
            "/usr/bin/env", "-i",
            "HOME=/root",
            "DISPLAY=:0",
            &format!("RES={}x{}x24", size.0, size.1),
            "WINEPREFIX=/root/.wine",
            "WINEARCH=win64",
            "PATH=/opt/wine/bin:/usr/local/bin:/usr/bin:/bin",
            "WINEDEBUG=-all",
            "BOX64_LOG=0",
            "LIBGL_ALWAYS_SOFTWARE=1",
        ]);
    cmd.args(PROFILES[profile].1).args(["/bin/sh", "-c", SCRIPT, "fasto4"]);

    if app.extension().is_some_and(|e| e.eq_ignore_ascii_case("msi")) {
        cmd.args(["msiexec", "/i"]);
    }
    cmd.arg(app)
        .stdout(Stdio::from(log.try_clone()?))
        .stderr(Stdio::from(log))
        .spawn()
}
