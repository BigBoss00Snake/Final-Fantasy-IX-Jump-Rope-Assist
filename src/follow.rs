//! Following the running game, the same for both versions: which area, which tick, which press.
use crate::rope::Tick;
use std::{sync::mpsc::Sender, thread, time::{Duration, Instant}};
use windows_sys::Win32::System::Threading::{GetCurrentThread, SetThreadPriority, THREAD_PRIORITY_TIME_CRITICAL};

#[derive(Clone, Copy, Debug, PartialEq)]
#[allow(dead_code)] // each version of the program uses its own part of these
pub enum Status { NotRunning, NoGame, Elsewhere, Rope, HighSpeed, Paused }

pub enum Msg {
    Status(Status),
    /// the rope moved one tick
    Tick(Tick, Instant),
    /// the jump button went down (anywhere in the game: used for practice)
    Key,
    Record(i32),
    /// a press of the controller: how long it was held, and whether the game noticed it
    Press { held_ms: f32, seen: bool },
    /// the game drew a picture without a step of the rope: a press in that moment is lost (Steam version)
    Blind,
}

/// The confirm button or Square: what the rope listens to, as the game's scripts number them.
pub const JUMP_KEYS: u32 = 0xA_0000;
/// The rope's variables: place, place before, state, pressed, count (3 bytes), speed, length of the jump, uneven.
pub const ROPE_BYTES: usize = 12;
/// `pad`: the controller's buttons as they are, where the game can miss a press (the Steam version).
pub struct Look { pub key: bool, pub rope: Option<[u8; ROPE_BYTES]>, pub pad: u16, pub blind: bool }

/// One version of the game. `None` = it is gone: look for it again.
pub trait Game: Sized {
    fn open() -> Result<Self, Status>;
    /// asked twice a second: what is going on, and the best score in the save
    fn area(&mut self) -> Option<(Status, i32)>;
    /// asked about a thousand times a second
    fn look(&mut self) -> Option<Look>;
    /// the game did not notice a press: keep what is known about it
    fn missed(&mut self, _held_ms: f32) {}
}

/// Compares the controller with what the game noticed. The Steam version asks the controller once per tick whether a
/// button is down: a tap that begins and ends between two questions never happened for it.
#[derive(Default)]
struct Pad { down: u16, jump: u16, press: Option<(Instant, u16, Option<f32>, bool)> }
impl Pad {
    /// Which buttons jump is learned: they are the ones the game answers to.
    /// `jumping`: the rope is turning and a jump is due. Tells of a missed press by its length.
    fn step(&mut self, now: Instant, pad: u16, key: bool, jumping: bool, send: &mut dyn FnMut(Msg)) -> Option<f32> {
        let mut missed = None;
        let new = pad & !self.down;
        self.down = pad;
        if let Some((at, b, held, seen)) = &mut self.press {
            let ms = now.duration_since(*at).as_secs_f32() * 1000.0;
            if held.is_none() && pad & *b == 0 { *held = Some(ms); }
            if key && ms < 120.0 { *seen = true; self.jump |= *b; }
            // long enough for the game to ask twice
            if ms >= 120.0 && (held.is_some() || ms > 1000.0) || new != 0 && ms > 40.0 {
                if self.jump & *b != 0 {
                    send(Msg::Press { held_ms: held.unwrap_or(ms), seen: *seen });
                    if !*seen { missed = Some(held.unwrap_or(ms)); }
                }
                self.press = None;
            }
        }
        // in menus and talks a button means other things
        if new != 0 && jumping && self.press.is_none() { self.press = Some((now, new, None, false)); }
        missed
    }
}

#[derive(Default)]
struct Watch { pad: Pad, seen: Option<[u8; ROPE_BYTES]>, moved: Option<Instant>, key: bool, asked: Option<Instant>, record: Option<i32> }

impl Watch {
    fn step(&mut self, game: &mut impl Game, now: Instant, send: &mut dyn FnMut(Msg)) -> Option<()> {
        if self.asked.is_none_or(|t| now - t > Duration::from_millis(500)) {
            self.asked = Some(now);
            let (status, record) = game.area()?;
            send(Msg::Status(status));
            if self.record != Some(record) { self.record = Some(record); send(Msg::Record(record)); }
        }
        let look = game.look()?;
        if look.blind { send(Msg::Blind); }
        if look.key && !self.key { send(Msg::Key); }
        self.key = look.key;
        if let Some(ms) = self.pad.step(now, look.pad, look.key, look.rope.is_some_and(|b| b[4] == 4), send) { game.missed(ms); }
        let Some(b) = look.rope else { self.seen = None; return Some(()); };
        if self.seen != Some(b) { self.seen = Some(b); self.moved = Some(now); }
        // the game writes these one after another: take them once they have been still for two milliseconds
        if self.moved.is_some_and(|t| now - t >= Duration::from_millis(2)) {
            let at = self.moved.take()?;
            let i = |n: usize| i16::from_le_bytes([b[n], b[n + 1]]) as i32;
            let t = Tick { phase: i(0), prev: i(2), state: b[4], pressed: b[5] == 1, count: i32::from_le_bytes([b[6], b[7], b[8], 0]), speed: b[9] as i32, uneven: b[11] == 1, key: look.key };
            if (0..=176).contains(&t.phase) && t.state <= 6 && (1..=40).contains(&t.speed) { send(Msg::Tick(t, at)); }
        }
        Some(())
    }
}

/// The thread that looks at the game. Ends when the window closes.
pub fn follow<G: Game>(to: Sender<Msg>) {
    thread::spawn(move || {
        // without this Windows sleeps in steps of up to 16 ms
        unsafe { windows_sys::Win32::Media::timeBeginPeriod(1) };
        // and without this a busy PC makes it miss ticks (seen in a recording made while compiling)
        unsafe { SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_TIME_CRITICAL) };
        loop {
            match G::open() {
                Err(s) => { if to.send(Msg::Status(s)).is_err() { return; } thread::sleep(Duration::from_secs(1)); }
                Ok(mut g) => {
                    let (mut w, mut open) = (Watch::default(), true);
                    while open && w.step(&mut g, Instant::now(), &mut |m| open &= to.send(m).is_ok()).is_some() { thread::sleep(Duration::from_millis(1)); }
                    if !open { return; }
                }
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    /// One press of `held` ms that begins `after` ms after a tick; the game asks every 33 ms.
    fn press(pad: &mut Pad, start: &mut Instant, after: u64, held: u64) -> Vec<(i32, bool)> {
        let (mut out, mut was) = (vec![], false);
        let mut key = false;
        for ms in 0..400u64 {
            let down = (after..after + held).contains(&ms);
            if ms % 33 == 0 { key = down && !was; was = down; }
            let _ = pad.step(*start + Duration::from_millis(ms), if down { 0x1000 } else { 0 }, key, true, &mut |m| if let Msg::Press { held_ms, seen } = m { out.push((held_ms.round() as i32, seen)) });
        }
        *start += Duration::from_millis(400);
        out
    }
    #[test]
    fn a_short_tap_can_be_missed_and_is_told() {
        let (mut p, mut t) = (Pad::default(), Instant::now());
        assert_eq!(press(&mut p, &mut t, 5, 20), [], "not known as the jump button yet");
        assert_eq!(press(&mut p, &mut t, 5, 60), [(60, true)]);
        assert_eq!(press(&mut p, &mut t, 5, 20), [(20, false)]);
        assert_eq!(press(&mut p, &mut t, 20, 20), [(20, true)], "the same tap over a question is seen");
        for after in 0..33 { assert_eq!(press(&mut p, &mut t, after, 34)[0].1, true, "34 ms is always long enough"); }
    }
}
