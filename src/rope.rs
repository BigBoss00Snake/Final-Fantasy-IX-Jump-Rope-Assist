//! The rules of the jump rope, as the game's own script has them (Alexandria Square; docs/HOW-THE-GAME-JUDGES.md).
//!
//! The rope's position ("phase") goes from 0 to 160 each swing and moves by `speed` every game tick (30 a second).
//! A press counts while the phase is 0 to 79. When the phase passes 88 the game looks: pressed = a jump, not pressed
//! = the end. A second press after 79 and before that look takes the first one back.

pub const SWING: i32 = 160;
pub const WINDOW: i32 = 80;
pub const CHECK: i32 = 88;
const HOLD: i32 = 136;
/// One game tick: two frames of the PlayStation's NTSC picture. The Steam version aims at 30 a second.
pub const TICK_MS: f64 = 2.0 * 1001.0 / 60.0;
thread_local!(static BEAT: std::cell::Cell<f64> = const { std::cell::Cell::new(TICK_MS) });
/// How long a tick really takes, as measured while the game runs.
pub fn tick_ms() -> f64 { BEAT.get() }
pub fn set_tick_ms(ms: f64) { BEAT.set(ms.clamp(30.0, 37.0)); }
pub const GOALS: [i32; 6] = [20, 50, 100, 200, 300, 1000];

/// The rope's variables after one game tick.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Tick {
    pub phase: i32,
    pub prev: i32,
    /// 0 nothing, 1 walking there, 2 waiting for the first press, 3 rope coming round, 4 jumping, 5 tripped, 6 over
    pub state: u8,
    pub pressed: bool,
    pub count: i32,
    pub speed: i32,
    /// from 200 to 299 the rope is fast and slow in turn
    pub uneven: bool,
    /// the button went down in this tick
    pub key: bool,
}

impl Tick {
    pub fn ms_per_phase(&self) -> f64 { tick_ms() / self.speed.max(1) as f64 }
    /// The last place in the window the game really looks at: it looks once a tick.
    fn last_look(&self) -> f32 { ((WINDOW - 1) / self.speed.max(1) * self.speed.max(1)) as f32 }
    /// Where to aim: the middle of the looks that count. From 200 to 299 quick and slow swings take turns; aiming a
    /// little later in the slow ones makes every press fall on one steady beat (383 ms), so the uneven rope can be
    /// ignored.
    pub fn aim(&self) -> f32 { if self.uneven && self.speed == 13 { 45.5 } else { self.last_look() / 2.0 } }
    /// From where to where a press counts. A press is seen at the next look, so the window reaches half a tick
    /// further on both sides than the looks themselves.
    pub fn window(&self) -> (f32, f32) { let half = self.speed as f32 / 2.0; (-half, self.last_look() + half) }
}

/* ---------- what each press was ---------- */
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Event {
    /// walked up: waiting for the press that starts it
    Ready,
    Started,
    /// the press counts; how far from the aim, in milliseconds (minus = early)
    Hit { phase: i32, off_ms: f32 },
    /// before the window opened: the game ignores it, so there is still time for a right one
    Early { phase: i32, by_ms: f32 },
    /// after the window closed, before the game looked
    Late { phase: i32, by_ms: f32 },
    /// a second press took the good one back
    Cancelled { phase: i32 },
    /// a second press inside the window: harmless
    Extra,
    Jump(i32),
    Trip { count: i32, why: Why },
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Why { Early(f32), Late(f32), Cancelled, NoPress }

#[derive(Default)]
pub struct Judge { last: Option<Tick>, fault: Option<Why> }

impl Judge {
    pub fn feed(&mut self, t: Tick) -> Vec<Event> {
        let mut out = Vec::new();
        let Some(l) = self.last.replace(t) else {
            if t.state == 2 { out.push(Event::Ready); }
            return out;
        };
        if t.state == 2 && l.state != 2 { self.fault = None; out.push(Event::Ready); }
        if t.state == 3 && l.state < 3 { out.push(Event::Started); }
        let jumped = t.count > l.count && l.state >= 3;
        if jumped { self.fault = None; out.push(Event::Jump(t.count)); }
        let playing = t.state == 4 || (l.state == 4 && t.state == 5);
        // the press itself can be missed when the PC is very busy; the game's own "pressed" still tells
        let unseen = !t.key && t.pressed && (!l.pressed || jumped) && t.state == 4 && l.state == 4;
        if (t.key || unseen) && playing {
            let ms = t.ms_per_phase() as f32;
            let before = l.pressed && !jumped;
            if before && !t.pressed {
                self.fault = Some(Why::Cancelled);
                out.push(Event::Cancelled { phase: t.phase });
            } else if before {
                out.push(Event::Extra);
            } else if t.pressed {
                self.fault = None;
                out.push(Event::Hit { phase: t.phase, off_ms: (t.phase as f32 - t.aim()) * ms });
            } else if t.state == 5 || (WINDOW..CHECK).contains(&t.phase) || (t.prev < CHECK && t.phase >= CHECK && !jumped) {
                let by = (t.phase - WINDOW + 1).max(1) as f32 * ms;
                self.fault = Some(Why::Late(by));
                out.push(Event::Late { phase: t.phase, by_ms: by });
            } else {
                let by = (SWING - t.phase).max(1) as f32 * ms;
                self.fault = Some(Why::Early(by));
                out.push(Event::Early { phase: t.phase, by_ms: by });
            }
        }
        if t.state == 5 && l.state != 5 { out.push(Event::Trip { count: t.count, why: self.fault.take().unwrap_or(Why::NoPress) }); }
        out
    }
}

/* ---------- the same rules as a small game: practice, look-ahead and tests ---------- */
#[derive(Clone, Debug)]
pub struct Sim { pub t: Tick, stage: usize }

impl Sim {
    /// Waiting for the first press, as if `count` jumps were already done.
    pub fn at(count: i32) -> Sim {
        let mut s = Sim { t: Tick { phase: 0, prev: 0, state: 2, count, speed: 8, ..Tick::default() }, stage: 0 };
        while s.milestone() {}
        // the girls hold the rope just before the point where it would come round, as in the game
        s.t.phase = (HOLD - 1) / s.t.speed * s.t.speed;
        s.t.prev = s.t.phase;
        s
    }
    pub fn from(t: Tick) -> Sim { Sim { t, stage: GOALS.iter().take(5).filter(|g| t.count >= **g).count() } }
    /// The rope gets faster at 20, 50 and 100, uneven at 200, and even again (and fast) at 300.
    fn milestone(&mut self) -> bool {
        if self.stage >= 5 || self.t.count < GOALS[self.stage] { return false; }
        match self.stage {
            0 | 1 => self.t.speed += 2,
            2 => self.t.speed += 1,
            3 => self.t.uneven = true,
            _ => { self.t.speed = 14; self.t.uneven = false; }
        }
        self.stage += 1;
        true
    }
    pub fn tick(&mut self, key: bool) -> Tick {
        let t = &mut self.t;
        t.key = key;
        // Vivi's part of the script runs before the rope's, so it sees where the rope was after the last tick
        if matches!(t.state, 3 | 4) && t.prev < CHECK && t.phase >= CHECK {
            if t.pressed { t.pressed = false; t.state = 4; t.count += 1; } else { t.state = 5; }
        }
        if t.state == 2 && key { t.state = 3; t.pressed = true; }
        self.milestone();
        let t = &mut self.t;
        t.prev = t.phase;
        t.phase += t.speed;
        if t.phase >= SWING {
            if t.uneven { t.speed += if t.count & 1 == 0 { 4 } else { -4 }; }
            t.phase = 0;
        }
        if t.state == 4 && key {
            if t.pressed { t.pressed = false; }
            if t.phase < WINDOW { t.pressed = true; }
        }
        // the girls keep the rope still while nobody jumps
        if t.prev < HOLD && t.phase >= HOLD && matches!(t.state, 1 | 2 | 5 | 6) { t.phase -= t.speed; }
        *t
    }
}

/// A coming window, in milliseconds from now.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Beat { pub jump: i32, pub open: f64, pub centre: f64, pub close: f64 }

/// The coming windows, if every jump is made. `since_ms`: time since tick `t`.
pub fn ahead(t: Tick, since_ms: f64, horizon_ms: f64) -> Vec<Beat> {
    let mut out = Vec::new();
    if !matches!(t.state, 3 | 4) { return out; }
    let mut s = Sim::from(t);
    let beat = |s: &Sim, now: f64, jump: i32| {
        let ms = tick_ms() / s.t.speed as f64;
        let start = now - s.t.phase as f64 * ms;
        let (open, close) = s.t.window();
        Beat { jump, open: start + open as f64 * ms, centre: start + s.t.aim() as f64 * ms, close: start + close as f64 * ms }
    };
    let mut now = -since_ms;
    if t.state == 4 && t.phase < CHECK { out.push(beat(&s, now, t.count + 1)); }
    while now < horizon_ms {
        // in the forecast every window gets its press
        let next = s.tick(false);
        now += tick_ms();
        if next.state == 5 { s.t.state = 4; s.t.count += 1; }
        if s.t.phase < s.t.prev && s.t.state == 4 { let b = beat(&s, now, s.t.count + 1); out.push(b); }
        s.t.pressed = s.t.phase < CHECK;
    }
    out
}

pub fn next_goal(count: i32) -> Option<i32> { GOALS.into_iter().find(|g| *g > count) }

#[cfg(test)]
mod tests {
    use super::*;
    /// Plays `n` jumps, pressing at the first tick whose phase is at least `at`.
    fn play(start: i32, n: i32, at: i32) -> (Sim, Vec<Event>, Vec<i32>) {
        let (mut s, mut j, mut ev, mut len, mut ticks) = (Sim::at(start), Judge::default(), vec![], vec![], 0);
        j.feed(s.t);
        let mut key = true;
        let mut done = false;
        while s.t.count < start + n && s.t.state != 5 {
            let was = s.t.count;
            let t = s.tick(key);
            ticks += 1;
            if t.count != was { len.push(ticks); ticks = 0; done = false; }
            ev.extend(j.feed(t));
            if key && t.state == 4 { done = true; }
            // decide the next tick's press from where the rope will be
            let next = if t.phase + t.speed >= SWING { 0 } else { t.phase + t.speed };
            key = t.state == 4 && !done && next >= at && next < CHECK;
        }
        (s, ev, len)
    }
    #[test]
    fn swing_lengths_match_the_known_timings() {
        // the old auto-jump script's hand-measured intervals: 667, 532, 467, 433, 383 (average) and 400 ms
        let ms = |v: &[i32]| v.iter().map(|x| *x as f64 * TICK_MS).sum::<f64>() / v.len() as f64;
        let (s, _, len) = play(0, 340, 40);
        assert_eq!(s.t.count, 340);
        for (a, b, want) in [(2, 19, 667.0), (22, 49, 532.0), (52, 99, 467.0), (102, 199, 433.0), (204, 298, 383.0), (303, 339, 400.0)] {
            let got = ms(&len[a..b]);
            assert!((got - want).abs() < 4.0, "jumps {a}-{b}: {got:.0} ms, expected {want}");
        }
    }
    #[test]
    fn one_steady_beat_carries_through_the_uneven_part() {
        // the gold lines of the 200s are evenly spaced
        let (s, _, _) = play(200, 4, 40);
        let b = ahead(s.t, 0.0, 20_000.0);
        for w in b.windows(2).take(40) { assert!((w[1].centre - w[0].centre - 383.4).abs() < 1.5, "{:.1}", w[1].centre - w[0].centre); }
        // pressing on that beat and nothing else, up to 75 ms off either way, survives from 201 to 299
        for off in [-75.0, -40.0, 0.0, 40.0, 75.0] {
            let (mut s, _, _) = play(200, 4, 40);
            // a press is seen half a tick later on average: the same half tick the window shows it earlier by
            let mut due = ahead(s.t, 0.0, 2000.0)[0].centre - TICK_MS / 2.0 + off;
            if due < 0.0 { due += 11.5 * TICK_MS; }
            let mut now = 0.0;
            while s.t.count < 299 && s.t.state == 4 {
                now += TICK_MS;
                let key = now >= due;
                if key { due += 11.5 * TICK_MS; }
                s.tick(key);
            }
            assert_eq!((s.t.state, s.t.count), (4, 299), "{off} ms off the beat");
        }
    }
    #[test]
    fn practice_from_200_has_the_speeds_of_the_game() {
        let (mut s, _, _) = play(200, 3, 40);
        let mut seen = vec![];
        for _ in 0..40 { let t = s.tick(false); if t.phase < t.prev { seen.push((t.count % 2, t.speed)); } s.t.pressed = true; }
        // as recorded from the game: quick after an even count, slow after an odd one
        assert!(seen.len() >= 3 && seen.iter().all(|x| *x == (0, 17) || *x == (1, 13)), "{seen:?}");
    }
    #[test]
    fn window_edges() {
        // the last moment that still counts is 79; every place in the window survives
        for at in [0, 8, 40, 72] { assert_eq!(play(0, 15, at).0.t.count, 15, "pressing at {at}"); }
        let (s, ev, _) = play(0, 5, 80);
        assert_eq!((s.t.state, s.t.count), (5, 1));
        assert!(ev.iter().any(|e| matches!(e, Event::Late { .. })), "{ev:?}");
        assert!(matches!(ev.last(), Some(Event::Trip { why: Why::Late(_), .. })), "{ev:?}");
    }
    #[test]
    fn early_press_is_ignored_and_a_second_one_saves_it() {
        let (mut s, mut j) = (Sim::at(0), Judge::default());
        j.feed(s.t);
        j.feed(s.tick(true));
        while s.t.count < 1 { j.feed(s.tick(false)); }
        while s.t.phase < 120 { j.feed(s.tick(false)); }
        let e = j.feed(s.tick(true));
        assert!(matches!(e[..], [Event::Early { .. }]), "{e:?}");
        while s.t.phase != 40 { assert!(j.feed(s.tick(false)).is_empty()); }
        assert!(matches!(j.feed(s.tick(true))[..], [Event::Hit { .. }]));
        while s.t.count < 2 { j.feed(s.tick(false)); }
        // nothing pressed at all
        let mut last = vec![];
        while s.t.state != 5 { last = j.feed(s.tick(false)); }
        assert_eq!(last, [Event::Trip { count: 2, why: Why::NoPress }]);
    }
    #[test]
    fn second_press_after_the_window_takes_the_jump_back() {
        let (mut s, mut j) = (Sim::at(0), Judge::default());
        j.feed(s.t);
        j.feed(s.tick(true));
        while s.t.count < 1 { j.feed(s.tick(false)); }
        while !(s.t.phase == 40 && s.t.count == 1) { j.feed(s.tick(false)); }
        j.feed(s.tick(true));
        assert!(s.t.pressed);
        assert_eq!(j.feed(s.tick(true)), [Event::Extra]);
        while s.t.phase < 72 { j.feed(s.tick(false)); }
        assert!(matches!(j.feed(s.tick(true))[0], Event::Cancelled { phase: 80 }));
        let mut e = vec![];
        while s.t.state != 5 { e = j.feed(s.tick(false)); }
        assert_eq!(e, [Event::Trip { count: 1, why: Why::Cancelled }]);
    }
    #[test]
    fn forecast_agrees_with_the_game() {
        // across every change of speed: the forecast's next window opens when the rope really gets there
        let mut s = Sim::at(0);
        s.tick(true);
        let (mut now, mut want): (f64, Option<(i32, f64)>) = (0.0, None);
        while s.t.count < 320 {
            let n = s.t.phase + s.t.speed;
            let t = s.tick((32..48).contains(&n) && s.t.state == 4 && !s.t.pressed);
            now += TICK_MS;
            if t.state == 4 && t.phase < t.prev {
                if let Some((jump, at)) = want { assert_eq!(jump, t.count + 1); assert!((at - now).abs() < 0.01, "jump {jump}: said {at:.1}, was {now:.1}"); }
                let b = ahead(t, 0.0, 1500.0);
                assert_eq!(b[0].jump, t.count + 1);
                assert!((b[0].open + TICK_MS / 2.0).abs() < 0.01);
                want = Some((b[1].jump, now + b[1].open + TICK_MS / 2.0));
            }
        }
    }
}
