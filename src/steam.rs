//! The Windows game from Steam. It runs on Unity with the Mono runtime: its objects move to other places every time it
//! starts, so they are followed by their names, from the runtime's list of classes to the rope's variables.
use crate::{follow::{Game, JUMP_KEYS, Look, ROPE_BYTES, Status}, process::Process};
use std::{collections::{HashMap, VecDeque}, time::Instant};
use windows_sys::Win32::UI::{Input::XboxController::{XINPUT_STATE, XInputGetState}, WindowsAndMessaging::{GetForegroundWindow, GetWindowThreadProcessId}};

/// How this runtime (Unity 5.2, 64 bit) lays out what is needed here.
mod at {
    pub const DOMAIN_ASSEMBLIES: usize = 0xC0;
    pub const ASSEMBLY_NAME: usize = 0x10;
    pub const ASSEMBLY_IMAGE: usize = 0x58;
    pub const IMAGE_CLASS_COUNT: usize = 0x3E8;
    pub const IMAGE_CLASSES: usize = 0x3F0;
    pub const CLASS_PARENT: usize = 0x30;
    pub const CLASS_NAME: usize = 0x48;
    pub const CLASS_FIELD_COUNT: usize = 0x94;
    pub const CLASS_FIELDS: usize = 0xA8;
    pub const CLASS_RUNTIME: usize = 0xF8;
    pub const CLASS_NEXT: usize = 0x100;
    pub const FIELD_SIZE: usize = 0x20;
    pub const FIELD_NAME: usize = 0x8;
    pub const FIELD_PLACE: usize = 0x18;
    pub const STATICS: usize = 0x18;
    pub const ARRAY_LENGTH: usize = 0x18;
    pub const ARRAY_DATA: usize = 0x20;
}

struct Mono(Process);

impl Mono {
    fn ptr(&self, a: usize) -> Option<usize> { let mut b = [0; 8]; (a > 0xFFFF && self.0.read(a, &mut b)).then(|| usize::from_le_bytes(b)).filter(|p| *p > 0xFFFF) }
    fn int(&self, a: usize) -> Option<u32> { let mut b = [0; 4]; (a > 0xFFFF && self.0.read(a, &mut b)).then(|| u32::from_le_bytes(b)) }
    fn text(&self, a: usize) -> Option<String> {
        let mut out = Vec::new();
        while out.len() < 96 {
            let mut b = [0; 16];
            if !self.0.read(a + out.len(), &mut b) { return None; }
            let end = b.iter().position(|c| *c == 0);
            out.extend(&b[..end.unwrap_or(16)]);
            if end.is_some() { break; }
        }
        String::from_utf8(out).ok()
    }
    /// The address of a function the library offers by name.
    fn export(&self, library: usize, name: &str) -> Option<usize> {
        let rel = |a: usize| self.int(a).map(|x| library + x as usize);
        let table = rel(library + self.int(library + 0x3C)? as usize + 24 + 112)?;
        let (functions, names, numbers) = (rel(table + 28)?, rel(table + 32)?, rel(table + 36)?);
        let i = (0..self.int(table + 24)? as usize).find(|i| rel(names + 4 * i).and_then(|a| self.text(a)).as_deref() == Some(name))?;
        rel(functions + 4 * (self.int(numbers + 2 * i)? & 0xFFFF) as usize)
    }
    /// All classes of the game's own library, by name.
    fn classes(&self) -> Option<HashMap<String, usize>> {
        let f = self.export(self.0.module("mono.dll")?, "mono_get_root_domain")?;
        // that function only loads a variable (mov rax, [rip + x]) and returns
        let domain = self.ptr((f + 7).wrapping_add_signed(self.int(f + 3)? as i32 as isize))?;
        let (mut item, mut image) = (self.ptr(domain + at::DOMAIN_ASSEMBLIES), None);
        for _ in 0..200 {
            let Some(i) = item else { break };
            let a = self.ptr(i)?;
            if self.text(self.ptr(a + at::ASSEMBLY_NAME)?)? == "Assembly-CSharp" { image = self.ptr(a + at::ASSEMBLY_IMAGE); break; }
            item = self.ptr(i + 8);
        }
        let image = image?;
        let (slots, count) = (self.ptr(image + at::IMAGE_CLASSES)?, self.int(image + at::IMAGE_CLASS_COUNT)? as usize);
        let mut all = HashMap::new();
        for i in 0..count.min(20_000) {
            let (mut c, mut n) = (self.ptr(slots + 8 * i), 0);
            while let (Some(k), true) = (c, n < 500) {
                if let Some(name) = self.ptr(k + at::CLASS_NAME).and_then(|a| self.text(a)) { all.entry(name).or_insert(k); }
                c = self.ptr(k + at::CLASS_NEXT);
                n += 1;
            }
        }
        Some(all)
    }
    fn field(&self, class: usize, name: &str) -> Option<usize> {
        let (list, n) = (self.ptr(class + at::CLASS_FIELDS)?, self.int(class + at::CLASS_FIELD_COUNT)? as usize);
        let i = (0..n.min(2000)).find(|i| self.ptr(list + at::FIELD_SIZE * i + at::FIELD_NAME).and_then(|a| self.text(a)).as_deref() == Some(name))?;
        Some(self.int(list + at::FIELD_SIZE * i + at::FIELD_PLACE)? as usize)
    }
    /// Where a static field of a class is.
    fn shared(&self, class: usize, name: &str) -> Option<usize> {
        let table = self.ptr(self.ptr(class + at::CLASS_RUNTIME)? + 8)?;
        Some(self.ptr(table + at::STATICS)? + self.field(class, name)?)
    }
    fn class_of(&self, object: usize) -> Option<usize> { self.ptr(self.ptr(object)?) }
    /// The start of an array's contents, if it is at least this long.
    fn array(&self, a: usize, least: u32) -> Option<usize> { (self.int(a + at::ARRAY_LENGTH)? >= least).then_some(a + at::ARRAY_DATA) }
}

/// The places that stay the same while the game runs.
struct Places { keys: usize, engine: usize, context: usize, variables: usize, map: usize, saved: usize, fast: usize, turns: usize, down: usize, objects: usize, area_class: usize, timer: usize }

impl Places {
    fn find(m: &Mono) -> Option<Places> {
        let c = m.classes()?;
        let class = |n: &str| c.get(n).copied();
        // the one object of a class that has only one: kept by its parent class
        let only = |n: &str| m.ptr(m.shared(m.ptr(class(n)? + at::CLASS_PARENT)?, "instance")?);
        let (engine, state) = (only("EventEngine")?, only("FF9StateSystem")?);
        let part = |name: &str| m.ptr(state + m.field(class("FF9StateSystem")?, name)?);
        let (common, events) = (part("common")?, part("eventState")?);
        let ff9 = m.ptr(common + m.field(m.class_of(common)?, "FF9")?)?;
        let loop_class = class("HonoBehaviorSystem")?;
        Some(Places {
            keys: m.shared(class("ETb")?, "sKeyOn")?,
            engine,
            context: m.field(class("EventEngine")?, "E")?,
            variables: m.field(class("EventContext")?, "mapvar")?,
            map: ff9 + m.field(m.class_of(ff9)?, "fldMapNo")?,
            saved: events + m.field(m.class_of(events)?, "gEventGlobal")?,
            // "confirm went down in this picture", as the game's own button reader sees it
            down: { let reader = only("HonoInputManager")?; reader + m.field(class("HonoInputManager")?, "isInputDown")? },
            // the game's loop keeps a list of what it runs; the area's own part has the timer that decides about steps
            objects: m.ptr(m.shared(loop_class, "_instance")?)? + m.field(loop_class, "_behaviorList")?,
            area_class: class("HonoluluFieldMain")?,
            timer: m.field(class("HonoluluFieldMain")?, "cumulativeTime")?,
            turns: m.shared(class("HonoluluFieldMain")?, "eventEngineRunningCount")?,
            fast: m.ptr(m.shared(loop_class, "_instance")?)? + m.field(loop_class, "_fastMode")?,
        })
    }
}

pub struct Steam { m: Mono, p: Option<Places>, rope: Option<usize>, turns: u32, pad: Option<u32>, log: BlackBox, pace: Pace }

/// Watches for pictures without a step. The game draws a little more than 30 pictures a second but steps exactly 30 times:
/// now and then a picture gets no step, and a button that went down in it is forgotten.
#[derive(Default)]
struct Pace { timer: Option<usize>, last: u32, turns: u32, changed: Option<Instant> }
impl Pace {
    fn look(&mut self, value: u32, turns: u32, now: Instant) -> bool {
        if value != self.last { (self.last, self.changed) = (value, Some(now)); return false; }
        // the step follows the timer at once; two milliseconds later it has been made or not
        if self.changed.is_none_or(|t| now.duration_since(t).as_micros() < 2000) { return false; }
        self.changed = None;
        std::mem::replace(&mut self.turns, turns) == turns
    }
}

/// The last second or so of everything that decides whether a press counts. Written down when one gets lost.
struct BlackBox { start: Instant, last: [i64; 5], lines: VecDeque<(f64, String)> }
impl BlackBox {
    const NAMES: [&str; 5] = ["controller buttons", "game window in front", "game's reader: confirm down", "rope: button", "game step"];
    fn note(&mut self, now: [i64; 5]) {
        let t = self.start.elapsed().as_secs_f64() * 1000.0;
        for i in 0..5 { if now[i] != self.last[i] { self.lines.push_back((t, format!("{} {}", Self::NAMES[i], now[i]))); } }
        self.last = now;
        while self.lines.len() > 120 { self.lines.pop_front(); }
    }
}

/// The buttons of a controller that are down now.
fn pad(n: u32) -> Option<u16> {
    let mut s: XINPUT_STATE = unsafe { std::mem::zeroed() };
    (unsafe { XInputGetState(n, &mut s) } == 0).then_some(s.Gamepad.wButtons)
}

impl Game for Steam {
    fn open() -> Result<Steam, Status> {
        let process = Process::find("ff9.exe").ok_or(Status::NotRunning)?;
        Ok(Steam { m: Mono(process), p: None, rope: None, turns: 0, pad: None, log: BlackBox { start: Instant::now(), last: [0; 5], lines: VecDeque::new() }, pace: Pace::default() })
    }
    fn area(&mut self) -> Option<(Status, i32)> {
        // the game uses the first controller it finds; asking for missing ones is slow, so only here
        self.pad = (0..4).find(|n| pad(*n).is_some());
        let m = &self.m;
        if self.p.is_none() { self.p = Places::find(m); }
        let Some(p) = &self.p else {
            // still starting, or closed
            return m.0.module("FF9.exe").map(|_| (Status::NoGame, 0));
        };
        // another area has another object, so look again
        let found = (|| {
            let list = m.ptr(p.objects)?;
            let (items, n) = (m.ptr(list + 0x10)?, m.int(list + 0x18)? as usize);
            (0..n.min(2000)).filter_map(|i| m.ptr(items + at::ARRAY_DATA + 8 * i)).find(|o| m.class_of(*o) == Some(p.area_class)).map(|o| o + p.timer)
        })();
        if found != self.pace.timer { self.pace = Pace { timer: found, ..Pace::default() }; }
        // the rope is in two areas: Alexandria's square early in the story, and its steeple later
        self.rope = match m.int(p.map)? & 0xFFFF { 103 => Some(37), 2456 => Some(53), _ => None };
        let best = m.ptr(p.saved).and_then(|a| m.array(a, 2048)).and_then(|a| m.int(a + 496)).unwrap_or(0) & 0xFF_FFFF;
        let fast = m.int(p.fast)? & 0xFF != 0;
        // the game counts its own steps: the same number half a second later means it stands still
        let turns = m.int(p.turns)?;
        let still = std::mem::replace(&mut self.turns, turns) == turns;
        Some((if self.rope.is_none() { Status::Elsewhere } else if fast { Status::HighSpeed } else if still { Status::Paused } else { Status::Rope }, best as i32))
    }
    fn look(&mut self) -> Option<Look> {
        let Some(p) = &self.p else { return Some(Look { key: false, rope: None, pad: 0, blind: false }); };
        let key = self.m.int(p.keys)? & JUMP_KEYS != 0;
        let variables = || self.m.array(self.m.ptr(self.m.ptr(p.engine + p.context)? + p.variables)?, 80);
        let rope = self.rope.and_then(|r| { let mut b = [0; ROPE_BYTES]; self.m.0.read(variables()? + r, &mut b).then_some(b) });
        // the four face buttons
        let buttons = self.pad.and_then(pad);
        let front = unsafe { let mut id = 0; GetWindowThreadProcessId(GetForegroundWindow(), &mut id); id } == self.m.0.id();
        let down = self.m.ptr(p.down).and_then(|a| self.m.array(a, 1)).and_then(|a| self.m.int(a)).map_or(-1, |x| (x & 0xFF) as i64);
        let turn = self.m.int(p.turns).map_or(-1, |x| x as i64);
        self.log.note([buttons.map_or(-1, |b| (b & 0xF000) as i64), front as i64, down, key as i64, turn]);
        let blind = self.rope.is_some() && self.pace.timer.and_then(|a| self.m.int(a)).is_some_and(|v| self.pace.look(v, turn as u32, Instant::now()));
        Some(Look { key, rope, pad: buttons.unwrap_or(0) & 0xF000, blind })
    }
    fn missed(&mut self, held_ms: f32) {
        let end = self.log.lines.back().map_or(0.0, |l| l.0);
        let text: String = self.log.lines.iter().filter(|l| l.0 > end - 1200.0).map(|l| format!("{:8.1}  {}\n", l.0 - end, l.1)).collect();
        crate::store::append("missed.txt", &format!("--- a press of {held_ms:.0} ms the game did not notice (times in ms, -1 = could not be read)\n{text}\n"));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;
    /// Pictures of `ms` each for a minute, with the game's rule: a step once the timer has reached a thirtieth of a second.
    fn blind(ms: f64) -> usize {
        let (mut p, start, mut timer, mut turns, mut n) = (Pace::default(), Instant::now(), 0.0f64, 0u32, 0);
        for i in 0..(60_000.0 / ms) as u64 {
            timer += ms;
            if timer >= 1000.0 / 30.0 { timer -= 1000.0 / 30.0; turns += 1; }
            for k in 0..8 { if p.look((timer as f32).to_bits(), turns, start + Duration::from_micros(((i as f64 * ms + k as f64 * 4.0) * 1000.0) as u64)) && i > 2 { n += 1; } }
        }
        n
    }
    #[test]
    fn blind_moments_come_from_running_a_little_fast() {
        assert!((4..=7).contains(&blind(33.23)), "as measured: one in about 11 seconds, {}", blind(33.23));
        assert_eq!(blind(33.40), 0, "a little slower than 30 a second: none");
        assert_eq!(blind(34.48), 0, "29 a second: none");
    }
}
