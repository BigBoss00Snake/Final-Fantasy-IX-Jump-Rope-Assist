//! Final Fantasy IX Jump Rope Assist, in DuckStation or (feature "steam") the Windows version from Steam: shows when to press and how each press was.
//! It only looks at the game. It never presses a button and never changes anything in it.
#![cfg_attr(not(test), windows_subsystem = "windows")]
#[cfg(not(feature = "steam"))]
mod emu;
mod clock;
mod follow;
mod process;
mod rope;
#[cfg(feature = "steam")]
mod steam;
mod store;

use eframe::egui::{self, Align2, Color32, FontId, Rect, Stroke, StrokeKind, pos2, vec2};
use follow::{Msg, Status};
use rope::{Event, Judge, Sim, Tick, WINDOW, Why, tick_ms};
use std::{collections::VecDeque, sync::mpsc::Receiver, time::{Duration, Instant}};
use store::{Run, Settings};

#[cfg(not(feature = "steam"))]
use emu::Duck as Version;
#[cfg(feature = "steam")]
use steam::Steam as Version;
const STEAM: bool = cfg!(feature = "steam");
const TITLE: &str = if STEAM { "FFIX Jump Rope Assist (Steam)" } else { "FFIX Jump Rope Assist (PlayStation)" };

const BACK: Color32 = Color32::from_rgb(0x10, 0x13, 0x1F);
const LANE: Color32 = Color32::from_rgb(0x1B, 0x21, 0x37);
const LINE: Color32 = Color32::from_rgb(0x3A, 0x44, 0x66);
const TEXT: Color32 = Color32::from_rgb(0xEC, 0xEE, 0xF6);
const DIM: Color32 = Color32::from_rgb(0x9A, 0xA3, 0xC0);
const NOTE: Color32 = Color32::from_rgb(0x2F, 0x6F, 0x9E);
const GOLD: Color32 = Color32::from_rgb(0xF6, 0xD3, 0x65);
const GOOD: Color32 = Color32::from_rgb(0x62, 0xD9, 0x8F);
const WARN: Color32 = Color32::from_rgb(0xF5, 0xA9, 0x4A);
const BAD: Color32 = Color32::from_rgb(0xF2, 0x6B, 0x6B);

struct Practice { sim: Sim, next: Instant, key: bool, again: Option<Instant> }
/// A press, for the marks on the lane and the bar. `place`: 0 on the aim, -1 and 1 at the edges of its own window.
struct Mark { at: Instant, colour: Color32, place: f32 }

struct App {
    from_game: Receiver<Msg>,
    status: Status,
    record: i32,
    judge: Judge,
    /// the last tick and the evened-out moment it happened
    tick: Option<(Tick, Instant)>,
    start: Instant,
    rope_clock: clock::RopeClock,
    frame_clock: clock::FrameClock,
    /// the last tick as measured
    raw: Option<Instant>,
    practice: Option<Practice>,
    verdict: (String, Color32),
    /// when the rope was first watched, and the last moment in which the game was blind for buttons
    watched: Option<Instant>,
    blind: Option<Instant>,
    /// a press the game did not notice in this swing: when, and how long it was held
    lost: Option<(Instant, f32)>,
    /// how the last run ended, shown until the next one starts
    ended: String,
    marks: VecDeque<Mark>,
    /// windows that have gone by: open, close, aim, jump
    gone: VecDeque<(Instant, Instant, Instant, i32)>,
    /// this run's good presses: milliseconds from the middle, and the half width of the window then
    hits: Vec<(f32, f32)>,
    runs: Vec<Run>,
    set: Settings,
    demo: Option<(u32, std::path::PathBuf)>,
    frames: u32,
}

impl App {
    fn ms(&self, at: Instant) -> f64 { at.saturating_duration_since(self.start).as_secs_f64() * 1000.0 }
    fn playing(&self) -> bool { self.practice.is_some() || self.status == Status::Rope }

    fn on_tick(&mut self, t: Tick, at: Instant) {
        // the real length of a tick, learned slowly: the Steam version's is not exactly the PlayStation's
        if let Some(before) = self.raw.replace(at) {
            let ms = (at.saturating_duration_since(before)).as_secs_f64() * 1000.0;
            if self.practice.is_none() && (ms - tick_ms()).abs() < 8.0 { rope::set_tick_ms(tick_ms() + (ms - tick_ms()) * 0.02); }
        }
        // one step further, or more if some were not seen
        let steps = match self.tick {
            Some((l, _)) if t.prev != l.phase && t.phase > l.phase => ((t.phase - l.phase) / t.speed.max(1)).clamp(1, 4),
            _ => 1,
        };
        let ms = self.ms(at);
        self.rope_clock.step(ms, steps, tick_ms());
        // from here on: the moment as it is shown
        let at = self.start + Duration::from_secs_f64((ms - self.rope_clock.since(ms)).max(0.0) / 1000.0);
        self.tick = Some((t, at));
        if t.state == 4 && t.phase < t.prev {
            let ms = |p: f32| Duration::from_secs_f64(p as f64 * t.ms_per_phase() / 1000.0);
            let open = at.checked_sub(ms(t.phase as f32 - t.window().0)).unwrap_or(at);
            self.gone.push_back((open, open + ms(t.window().1 - t.window().0), open + ms(t.aim() - t.window().0), t.count + 1));
            if self.gone.len() > 8 { self.gone.pop_front(); }
        }
        // from the aim to the edge of the window, before it and after it
        let room = [(t.aim() - t.window().0) * t.ms_per_phase() as f32, (t.window().1 - t.aim()) * t.ms_per_phase() as f32];
        for e in self.judge.feed(t) {
            let mut mark = |colour, place: f32| {
                self.marks.push_back(Mark { at, colour, place });
                if self.marks.len() > 24 { self.marks.pop_front(); }
            };
            match e {
                Event::Ready => { self.hits.clear(); self.marks.clear(); self.gone.clear(); self.verdict = ("Press to start. The first jump is free.".into(), GOLD); }
                Event::Started => { self.hits.clear(); self.marks.clear(); self.verdict = ("Here it comes…".into(), DIM); }
                Event::Hit { off_ms, .. } => {
                    let side = if off_ms < 0.0 { "early" } else { "late" };
                    let half = if off_ms < 0.0 { room[0] } else { room[1] };
                    let far = off_ms.abs() / half;
                    let (word, colour) = if far <= 0.36 { ("PERFECT".to_string(), GOOD) } else if far <= 0.72 { (format!("GOOD, {:.0} ms {side}", off_ms.abs()), GOOD) } else { (format!("CLOSE! {:.0} ms {side}", off_ms.abs()), WARN) };
                    self.verdict = (word, colour);
                    self.hits.push((off_ms, half));
                    mark(colour, off_ms / half);
                }
                Event::Early { by_ms, .. } => { self.verdict = (format!("TOO EARLY by {by_ms:.0} ms: press again"), BAD); mark(BAD, -1.0 - by_ms / room[0]); }
                Event::Late { by_ms, .. } => { self.verdict = (format!("TOO LATE by {by_ms:.0} ms"), BAD); mark(BAD, 1.0 + by_ms / room[1]); }
                Event::Cancelled { .. } => { self.verdict = ("SECOND PRESS: it cancelled the jump".into(), BAD); mark(BAD, 1.25); }
                Event::Extra => self.verdict = ("One press is enough".into(), WARN),
                Event::Jump(_) => self.lost = None,
                Event::Trip { count, why } => {
                    self.verdict = (match why {
                        Why::Early(ms) => format!("Pressed {ms:.0} ms too early, and no second press came"),
                        Why::Late(ms) => format!("Pressed {ms:.0} ms too late"),
                        Why::Cancelled => "A second press cancelled the jump".into(),
                        Why::NoPress => match self.lost.take() {
                            Some((when, ms)) if when.elapsed().as_secs_f32() < 1.0 => format!("The game missed your press of {ms:.0} ms: not your fault"),
                            _ => "No press for that swing".into(),
                        },
                    }, BAD);
                    self.ended = format!("Last run: {count} jumps. {}.", self.verdict.0);
                    if self.demo.is_none() {
                        let mean = self.mean(usize::MAX).map_or(0.0, |m| m.0);
                        let run = Run { practice: self.practice.is_some(), jumps: count, why: store::why(why).into(), mean_ms: mean };
                        store::add(&run);
                        self.runs.push(run);
                    }
                }
            }
        }
    }

    /// average distance from the middle over the last `n` presses, and as a part of the half window
    fn mean(&self, n: usize) -> Option<(f32, f32)> {
        let h = &self.hits[self.hits.len().saturating_sub(n)..];
        if h.is_empty() { return None; }
        let k = h.len() as f32;
        Some((h.iter().map(|x| x.0).sum::<f32>() / k, h.iter().map(|x| x.0 / x.1).sum::<f32>() / k))
    }

    fn advice(&self) -> String {
        let t = self.tick.map(|t| t.0).unwrap_or_default();
        if t.state == 4 {
            if let Some(g) = [20, 50, 100, 200, 300].into_iter().find(|g| (1..=4).contains(&(g - t.count))) {
                return if g == 200 { "At 200 the rope turns uneven. Don't follow it: keep one steady beat, a little faster than now.".into() } else if g == 300 { "At 300 the rope is even again, a touch slower, and stays that way to 1000.".into() } else { format!("The rope gets faster at {g}.") };
            }
        }
        if t.state < 3 && !self.ended.is_empty() { return self.ended.clone(); }
        match self.mean(12) {
            Some((ms, part)) if self.hits.len() >= 5 && part < -0.3 => format!("You press {:.0} ms early on average: wait a touch longer.", -ms),
            Some((ms, part)) if self.hits.len() >= 5 && part > 0.3 => format!("You press {ms:.0} ms late on average: go a touch sooner."),
            Some(_) if t.uneven && self.hits.len() >= 2 => "Keep one steady beat. Follow the gold lines, not the rope.".into(),
            Some(_) if self.hits.len() >= 5 => "Your timing sits nicely in the middle.".into(),
            _ => "One press for each swing, when the gold line meets the white line.".into(),
        }
    }

    fn practice_step(&mut self, now: Instant, pressed: bool) {
        let Some(mut p) = self.practice.take() else { return };
        p.key |= pressed;
        if p.again.is_some_and(|t| now >= t) { p.sim = Sim::at(self.set.from); p.again = None; p.key = false; p.next = now; self.judge = Judge::default(); self.tick = None; }
        let mut done = Vec::new();
        while p.again.is_none() && now >= p.next {
            if self.demo.is_some() {
                // only for pictures of the window: presses here and there inside the window
                let (s, n) = (&p.sim.t, p.sim.t.phase + p.sim.t.speed);
                let aim = [40, 24, 52, 40, 70, 33, 44][(s.count % 7) as usize];
                p.key = s.state == 2 || (s.state == 4 && !s.pressed && s.phase < s.prev.max(80) && n >= aim && n < WINDOW);
            }
            let t = p.sim.tick(std::mem::take(&mut p.key));
            done.push((t, p.next));
            p.next += Duration::from_secs_f64(tick_ms() / 1000.0);
            if t.state == 5 { p.again = Some(now + Duration::from_millis(1800)); }
        }
        self.practice = Some(p);
        for (t, at) in done { self.on_tick(t, at); }
    }

    fn start_practice(&mut self) {
        let now = Instant::now();
        (self.judge, self.tick) = (Judge::default(), None);
        self.practice = Some(Practice { sim: Sim::at(self.set.from), next: now, key: false, again: None });
        self.verdict = ("Press to start. The first jump is free.".into(), GOLD);
    }
    fn stop_practice(&mut self) {
        (self.practice, self.judge, self.tick) = (None, Judge::default(), None);
        self.marks.clear();
        self.gone.clear();
        self.verdict = (String::new(), DIM);
    }

    /* ---------- drawing ---------- */
    fn headline(&self) -> (String, Color32) {
        let t = self.tick.map(|t| t.0).unwrap_or_default();
        if !self.playing() {
            return (match self.status {
                Status::Paused => "The game is paused",
                Status::HighSpeed => "Turn off the game's high speed mode",
                Status::NotRunning if STEAM => "Waiting for Final Fantasy IX from Steam",
                Status::NotRunning => "Waiting for DuckStation",
                Status::NoGame if STEAM => "The game is starting…",
                Status::NoGame => "Start Final Fantasy IX in DuckStation",
                _ => "Go to the jump rope girls in Alexandria",
            }.into(), DIM);
        }
        match t.state {
            0 => ("Talk to the girls to begin".into(), DIM),
            1 => ("Get ready".into(), GOLD),
            5.. if self.verdict.0.is_empty() => ("That run is over. Talk to the girls to go again".into(), DIM),
            _ => self.verdict.clone(),
        }
    }

    fn top(&self, p: &egui::Painter, r: Rect) {
        let t = self.tick.map(|t| t.0).unwrap_or_default();
        let n = p.text(pos2(r.left(), r.center().y), Align2::LEFT_CENTER, t.count, FontId::proportional(46.0), TEXT);
        p.text(pos2(n.right() + 8.0, n.bottom() - 10.0), Align2::LEFT_BOTTOM, if t.count == 1 { "jump" } else { "jumps" }, FontId::proportional(15.0), DIM);
        let right = match rope::next_goal(t.count) { Some(g) if t.count == 0 => format!("First reward at {g} jumps"), Some(g) => format!("Next reward at {g}: {} to go", g - t.count), None => "Every reward reached".into() };
        p.text(r.right_top() + vec2(0.0, 8.0), Align2::RIGHT_TOP, right, FontId::proportional(15.0), TEXT);
        let best = if self.practice.is_some() { "Practice".into() } else if self.record > 0 { format!("Best in your save: {}", self.record) } else { String::new() };
        p.text(r.right_bottom() - vec2(0.0, 8.0), Align2::RIGHT_BOTTOM, best, FontId::proportional(14.0), DIM);
        let (text, colour) = self.headline();
        // as large as fits between the count and the goals
        let (left, end) = (n.right() + 62.0, r.right() - 208.0);
        let mut size = 27.0;
        while size > 13.0 && p.layout_no_wrap(text.clone(), FontId::proportional(size), colour).size().x > end - left { size -= 1.0; }
        p.text(pos2((left + end) / 2.0, r.center().y), Align2::CENTER_CENTER, text, FontId::proportional(size), colour);
    }

    fn lane(&self, p: &egui::Painter, r: Rect, now: Instant) {
        p.rect_filled(r, 8, LANE);
        let p = p.with_clip_rect(r);
        let hit = r.left() + r.width() * 0.24;
        let scale = (r.right() - hit) / self.set.ahead_ms;
        let mid = r.center().y;
        // a press now is judged at the rope's next tick, half a tick away on average; the reader can shift it further
        let shift = tick_ms() as f32 / 2.0 + self.set.shift_ms;
        let x = |ms: f32| hit + (ms - shift) * scale;
        let past = |t: Instant| if now >= t { -((now - t).as_secs_f32() * 1000.0) } else { (t - now).as_secs_f32() * 1000.0 };
        p.line_segment([pos2(r.left(), mid), pos2(r.right(), mid)], Stroke::new(1.0, LINE));
        let high = r.height() * 0.30;
        let note = |a: f32, b: f32, c: f32, strength: f32, name: &str, tag: &str| {
            let body = Rect::from_min_max(pos2(x(a), mid - high), pos2(x(b), mid + high));
            p.rect(body, 6, NOTE.gamma_multiply(strength), Stroke::new(1.5, TEXT.gamma_multiply(0.35 * strength)), StrokeKind::Inside);
            p.line_segment([pos2(x(c), body.top() + 2.0), pos2(x(c), body.bottom() - 2.0)], Stroke::new(6.0, GOLD.gamma_multiply(strength)));
            p.text(pos2(body.center().x, r.bottom() - 4.0), Align2::CENTER_BOTTOM, name, FontId::proportional(12.0), DIM);
            if !tag.is_empty() { p.text(pos2(body.center().x, r.top() + 3.0), Align2::CENTER_TOP, tag, FontId::proportional(12.0), GOLD); }
        };
        let mut open = false;
        let t = self.tick.map(|t| t.0).unwrap_or_default();
        if let (Some((t, _)), true) = (self.tick, self.playing()) {
            for (a, b, aim, jump) in &self.gone {
                if *b < now && *jump <= t.count { note(past(*a), past(*b), past(*aim), 0.35, &jump.to_string(), ""); }
            }
            let since = self.rope_clock.since(self.ms(now));
            let beats = if since < 400.0 { rope::ahead(t, since, self.set.ahead_ms as f64 + 600.0) } else { Vec::new() };
            for b in &beats {
                let tag = match b.jump { 21 | 51 | 101 => "faster", 201 => "faster, steady", 301 => "a touch slower", _ => "" };
                note(b.open as f32, b.close as f32, b.centre as f32, 1.0, &b.jump.to_string(), tag);
            }
            let beat = beats.iter().find(|b| b.close as f32 > shift).copied();
            // the free first swing has no press to make
            if let Some(b) = beat { open = (b.open as f32) <= shift && !(t.pressed && b.jump == t.count + 1); }
        }
        for m in &self.marks {
            let at = x(past(m.at));
            p.line_segment([pos2(at, mid - high - 8.0), pos2(at, mid + high + 8.0)], Stroke::new(3.0, m.colour));
        }
        // the target: a thin line over the whole lane, so the gold line can be seen meeting it
        let done = t.pressed && t.state == 4;
        let (fill, word, ink) = if open { (GOOD, "PRESS", BACK) } else if done { (LINE, "OK", TEXT) } else if t.state == 2 && self.playing() { (GOLD, "START", BACK) } else { (BACK, "WAIT", DIM) };
        let line = if open { GOOD } else { TEXT };
        p.line_segment([pos2(hit, r.top()), pos2(hit, r.bottom())], Stroke::new(2.0, line));
        let sign = Rect::from_center_size(pos2(hit, r.top() + 12.0), vec2(60.0, 20.0));
        p.rect(sign, 5, fill, Stroke::new(1.5, line), StrokeKind::Inside);
        p.text(sign.center(), Align2::CENTER_CENTER, word, FontId::proportional(13.0), ink);
    }

    /// Where the presses fell: the window in the middle, too early on the left, too late on the right.
    fn bar(&self, p: &egui::Painter, r: Rect) {
        let t = self.tick.map(|t| t.0).unwrap_or_default();
        let x = |place: f32| r.left() + (place.clamp(-1.7, 1.7) + 1.7) / 3.4 * r.width();
        let body = Rect::from_min_max(pos2(r.left(), r.top() + 16.0), pos2(r.right(), r.bottom()));
        p.rect_filled(body, 4, BAD.gamma_multiply(0.28));
        let t = Tick { speed: t.speed.max(8), ..t };
        let from_to = t.window();
        p.rect_filled(Rect::from_min_max(pos2(x(-1.0), body.top()), pos2(x(1.0), body.bottom())), 0, GOOD.gamma_multiply(0.30));
        let aim = t.aim();
        p.line_segment([pos2(x(0.0), body.top()), pos2(x(0.0), body.bottom())], Stroke::new(2.0, GOLD));
        let ms = t.ms_per_phase() as f32;
        let small = FontId::proportional(12.0);
        p.text(pos2(r.left(), r.top()), Align2::LEFT_TOP, "too early", small.clone(), DIM);
        p.text(pos2(x(0.0), r.top()), Align2::CENTER_TOP, format!("counts: {:.0} ms before the line to {:.0} ms after", (aim - from_to.0) * ms, (from_to.1 - aim) * ms), small.clone(), DIM);
        p.text(pos2(r.right(), r.top()), Align2::RIGHT_TOP, "too late", small, DIM);
        let n = self.marks.len();
        for (i, m) in self.marks.iter().enumerate() {
            let fresh = if i + 1 == n { 1.0 } else { 0.25 + 0.5 * i as f32 / n as f32 };
            p.line_segment([pos2(x(m.place), body.top() + 2.0), pos2(x(m.place), body.bottom() - 2.0)], Stroke::new(if i + 1 == n { 4.0 } else { 2.5 }, if m.colour == BAD { BAD } else { TEXT }.gamma_multiply(fresh)));
        }
    }

    /// The last runs as bars, the newest on the right.
    fn history(&self, p: &egui::Painter, r: Rect) {
        let runs: Vec<&Run> = self.runs.iter().filter(|x| x.practice == self.practice.is_some()).collect();
        let small = FontId::proportional(12.0);
        let show = &runs[runs.len().saturating_sub(16)..];
        let most = show.iter().map(|x| x.jumps).max().unwrap_or(0);
        p.text(r.left_top(), Align2::LEFT_TOP, if show.is_empty() { "your runs will show here".into() } else { format!("last {} runs, best {most}", show.len()) }, small, DIM);
        let (w, top) = (r.width() / 16.0, r.top() + 16.0);
        for (i, x) in show.iter().enumerate() {
            let h = ((r.bottom() - top) * x.jumps as f32 / most.max(1) as f32).max(2.0);
            let left = r.left() + i as f32 * w;
            p.rect_filled(Rect::from_min_max(pos2(left, r.bottom() - h), pos2(left + w - 3.0, r.bottom())), 2, if x.jumps == most { GOLD } else { NOTE });
        }
    }

    fn controls(&mut self, ui: &mut egui::Ui, r: Rect) {
        let mut ui = ui.new_child(egui::UiBuilder::new().max_rect(r).layout(egui::Layout::left_to_right(egui::Align::Center)));
        let before = self.set.clone();
        if self.practice.is_some() {
            if ui.button("Back to the game").on_hover_text("In practice, press Space, or the jump button while the game runs.").clicked() { self.stop_practice(); }
        } else if ui.button("Practice").on_hover_text(if STEAM { "The same rope without the game's risk. Press Space here, or click back on the game and use its jump button." } else { "The same rope without the game's risk. Press Space, or the jump button while the game runs." }).clicked() { self.start_practice(); }
        ui.colored_label(DIM, "from");
        let was = self.set.from;
        egui::ComboBox::from_id_salt("from").width(58.0).selected_text(self.set.from.to_string()).show_ui(&mut ui, |ui| for n in [0, 20, 50, 100, 200, 300] { ui.selectable_value(&mut self.set.from, n, n.to_string()); });
        if was != self.set.from && self.practice.is_some() { self.start_practice(); }
        ui.separator();
        ui.colored_label(DIM, "look ahead");
        ui.add(egui::Slider::new(&mut self.set.ahead_ms, 900.0..=3000.0).show_value(false)).on_hover_text("How early the jumps appear on the right. Shorter = they move faster.");
        ui.colored_label(DIM, "shift");
        ui.add(egui::DragValue::new(&mut self.set.shift_ms).range(-150.0..=150.0).speed(1.0).fixed_decimals(0).suffix(" ms")).on_hover_text("If you press on the gold line and it still says early, make this smaller; if it says late, make it larger.");
        if ui.add_enabled(self.hits.len() >= 8, egui::Button::new("fit to me")).on_hover_text("Moves the gold line to where you pressed on average in this run.").clicked() {
            if let Some((ms, _)) = self.mean(60) { self.set.shift_ms = (self.set.shift_ms + ms).round().clamp(-150.0, 150.0); self.hits.clear(); }
        }
        ui.separator();
        if ui.checkbox(&mut self.set.on_top, "on top").changed() {
            ui.ctx().send_viewport_cmd(egui::ViewportCommand::WindowLevel(if self.set.on_top { egui::WindowLevel::AlwaysOnTop } else { egui::WindowLevel::Normal }));
        }
        if before != self.set { self.set.save(); }
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, _: &mut eframe::Frame) {
        let now = Instant::now();
        let mut pressed = ui.input(|i| i.events.iter().any(|e| matches!(e, egui::Event::Key { key: egui::Key::Space | egui::Key::X, pressed: true, repeat: false, .. })));
        while let Ok(m) = self.from_game.try_recv() {
            match m {
                Msg::Status(s) => {
                    if s != Status::Rope { (self.watched, self.blind) = (None, None); } else if self.watched.is_none() { self.watched = Some(now); }
                    if s != self.status && self.practice.is_none() { (self.tick, self.judge) = (None, Judge::default()); self.marks.clear(); self.gone.clear(); } self.status = s; }
                Msg::Record(r) => self.record = r,
                Msg::Key => pressed = true,
                Msg::Blind => self.blind = Some(now),
                Msg::Press { held_ms, seen } => {
                    if self.demo.is_none() { store::press(held_ms, seen); }
                    if !seen && self.practice.is_none() && self.tick.is_some_and(|t| t.0.state >= 4) {
                        self.lost = Some((now, held_ms));
                        self.verdict = (if held_ms < 34.0 { format!("The game missed that press: only {held_ms:.0} ms") } else { "The game missed that press, not you".into() }, BAD);
                        // the run may have ended before this was known
                        if self.tick.is_some_and(|t| t.0.state >= 5) { self.ended = format!("The game missed your press of {held_ms:.0} ms. That was not your fault."); }
                    }
                }
                Msg::Tick(t, at) => if self.practice.is_none() { self.on_tick(t, at) },
            }
        }
        self.practice_step(now, pressed);

        let all = ui.max_rect();
        let p = ui.painter().clone();
        p.rect_filled(all, 0, BACK);
        let r = all.shrink2(vec2(16.0, 8.0));
        let cut = |a: f32, b: f32| Rect::from_min_max(pos2(r.left(), a), pos2(r.right(), b));
        let (foot, bars) = (r.bottom() - 30.0, r.bottom() - 108.0);
        self.top(&p, cut(r.top(), r.top() + 58.0));
        let shown = self.frame_clock.next(self.ms(now));
        self.lane(&p, cut(r.top() + 62.0, bars - 8.0), self.start + Duration::from_secs_f64(shown / 1000.0));
        let split = r.right() - (r.width() * 0.26).max(150.0);
        self.bar(&p, Rect::from_min_max(pos2(r.left(), bars), pos2(split - 18.0, bars + 46.0)));
        self.history(&p, Rect::from_min_max(pos2(split, bars), pos2(r.right(), bars + 46.0)));
        p.text(pos2(r.left(), bars + 52.0), Align2::LEFT_TOP, self.advice(), FontId::proportional(15.0), TEXT);
        if let (true, true, Some(since)) = (STEAM, r.width() > 840.0, self.watched) {
            // a blind moment comes at least every half minute, if the game runs too fast
            let (text, colour) = match self.blind {
                Some(b) if now.duration_since(b).as_secs() < 40 => (format!("Blind moment {} s ago: cap the game at 30 FPS", now.duration_since(b).as_secs()), WARN),
                _ if now.duration_since(since).as_secs() < 40 => ("Checking the game's pace…".into(), DIM),
                _ => ("No blind moments: every press counts".into(), GOOD),
            };
            p.text(pos2(r.right(), bars + 54.0), Align2::RIGHT_TOP, text, FontId::proportional(13.0), colour);
        }
        self.controls(ui, cut(foot, r.bottom()));
        self.picture(ui.ctx());
        ui.ctx().request_repaint();
    }
}

impl App {
    /// `--picture <frames> <file>`: saves one picture of the window and ends (to check how it looks).
    fn picture(&mut self, ctx: &egui::Context) {
        let Some((at, file)) = self.demo.clone() else { return };
        self.frames += 1;
        if self.frames == at {
            let end = ctx.clone();
            ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::ScreenshotCallback::new(move |s| {
                store::ppm(&file, s.resolution(), s.as_raw());
                end.send_viewport_cmd(egui::ViewportCommand::Close);
                end.request_repaint();
            })));
        }
    }
}

fn main() -> eframe::Result {
    let arg: Vec<String> = std::env::args().collect();
    let demo = (arg.get(1).map(String::as_str) == Some("--picture")).then(|| (arg[2].parse().unwrap(), arg[3].clone().into()));
    let mut set = Settings::load();
    if let Some(n) = arg.get(4) { set.from = n.parse().unwrap(); }
    let wide = arg.get(5).map_or(960.0, |w| w.parse().unwrap());
    let mut view = egui::ViewportBuilder::default().with_title(TITLE).with_inner_size([wide, 330.0]).with_min_inner_size([700.0, 300.0]);
    if set.on_top { view = view.with_always_on_top(); }
    // a picture is taken out of sight, without taking the keyboard from the game
    if demo.is_some() { view = view.with_active(false).with_position([-4000.0, 0.0]).with_taskbar(false); }
    let (tx, rx) = std::sync::mpsc::channel();
    let practice = demo.is_some() && arg.get(4).is_some();
    if !practice { follow::follow::<Version>(tx); }
    eframe::run_native(TITLE, eframe::NativeOptions { viewport: view, ..Default::default() }, Box::new(move |cc| {
        cc.egui_ctx.set_theme(egui::Theme::Dark);
        // whole pixels would make slow movement shake
        cc.egui_ctx.tessellation_options_mut(|o| { o.round_rects_to_pixels = false; o.round_line_segments_to_pixels = false; });
        let mut app = App { from_game: rx, status: Status::NotRunning, record: 0, judge: Judge::default(), tick: None, raw: None, start: Instant::now(), rope_clock: Default::default(), frame_clock: Default::default(), practice: None, verdict: (String::new(), DIM), watched: None, blind: None, lost: None, ended: String::new(), marks: VecDeque::new(), gone: VecDeque::new(), hits: Vec::new(), runs: store::runs(), set, demo, frames: 0 };
        if practice { app.start_practice(); }
        Ok(Box::new(app))
    }))
}
