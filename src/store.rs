//! The few things kept between sessions, as plain files beside the program: settings.txt and runs.csv.
use crate::rope::Why;
use std::{fs, io::Write, path::{Path, PathBuf}};

fn file(name: &str) -> PathBuf { std::env::current_exe().ok().and_then(|p| p.parent().map(Path::to_path_buf)).unwrap_or_default().join(name) }

#[derive(Clone, Debug, PartialEq)]
pub struct Settings { pub ahead_ms: f32, pub shift_ms: f32, pub on_top: bool, pub from: i32 }
impl Settings {
    pub fn load() -> Settings {
        let mut s = Settings { ahead_ms: 1600.0, shift_ms: 0.0, on_top: true, from: 0 };
        for l in fs::read_to_string(file("settings.txt")).unwrap_or_default().lines() {
            let Some((k, v)) = l.split_once('=') else { continue };
            match k {
                "ahead_ms" => s.ahead_ms = v.parse().unwrap_or(s.ahead_ms).clamp(900.0, 3000.0),
                "shift_ms" => s.shift_ms = v.parse().unwrap_or(0.0f32).clamp(-150.0, 150.0),
                "on_top" => s.on_top = v != "false",
                "from" => s.from = v.parse().ok().filter(|n| [0, 20, 50, 100, 200, 300].contains(n)).unwrap_or(0),
                _ => {}
            }
        }
        s
    }
    pub fn save(&self) { let _ = fs::write(file("settings.txt"), format!("ahead_ms={}\nshift_ms={}\non_top={}\nfrom={}\n", self.ahead_ms, self.shift_ms, self.on_top, self.from)); }
}

pub struct Run { pub practice: bool, pub jumps: i32, pub why: String, pub mean_ms: f32 }
pub fn why(w: Why) -> &'static str { match w { Why::Early(_) => "too early", Why::Late(_) => "too late", Why::Cancelled => "second press", Why::NoPress => "no press" } }

pub fn runs() -> Vec<Run> {
    fs::read_to_string(file("runs.csv")).unwrap_or_default().lines().skip(1).filter_map(|l| {
        let c: Vec<&str> = l.split(',').collect();
        Some(Run { practice: *c.get(1)? == "practice", jumps: c.get(2)?.parse().ok()?, why: c.get(3)?.to_string(), mean_ms: c.get(4)?.parse().ok()? })
    }).collect()
}
pub fn add(r: &Run) {
    let path = file("runs.csv");
    let new = !path.exists();
    let Ok(mut f) = fs::OpenOptions::new().create(true).append(true).open(path) else { return };
    if new { let _ = writeln!(f, "time (unix),mode,jumps,ended by,average ms from the middle (minus = early)"); }
    let time = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
    let _ = writeln!(f, "{time},{},{},{},{:.0}", if r.practice { "practice" } else { "game" }, r.jumps, r.why, r.mean_ms);
}

/// Every press of the controller: how long it was held and whether the game noticed (Steam version).
pub fn press(held_ms: f32, seen: bool) {
    let path = file("presses.csv");
    let new = !path.exists();
    let Ok(mut f) = fs::OpenOptions::new().create(true).append(true).open(path) else { return };
    if new { let _ = writeln!(f, "held ms,noticed by the game"); }
    let _ = writeln!(f, "{held_ms:.0},{}", if seen { "yes" } else { "no" });
}

#[allow(dead_code)]
pub fn append(name: &str, text: &str) {
    if let Ok(mut f) = fs::OpenOptions::new().create(true).append(true).open(file(name)) { let _ = f.write_all(text.as_bytes()); }
}

/// The simplest picture format there is, for `--picture`.
pub fn ppm(path: &Path, size: [usize; 2], rgba: &[u8]) {
    let mut out = format!("P6 {} {} 255\n", size[0], size[1]).into_bytes();
    out.extend(rgba.chunks_exact(4).flat_map(|c| [c[0], c[1], c[2]]));
    let _ = fs::write(path, out);
}
