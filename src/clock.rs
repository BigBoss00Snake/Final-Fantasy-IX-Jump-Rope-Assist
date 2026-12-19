//! Two clocks that keep the picture calm. Times are milliseconds since the program started.
//!
//! The game's steps are read a little early or late, and now and then one takes twice as long. Drawn as measured, the
//! bars would twitch at every step and hop at every hiccup.

/// Follows the rope's steps. What it shows never jumps: a difference is made up for gently.
#[derive(Default)]
pub struct RopeClock { base: Option<f64>, behind: f64, at: f64 }

impl RopeClock {
    /// How fast a difference is made up for: two thirds of it in this time.
    const CALM_MS: f64 = 180.0;
    fn left(&self, now: f64) -> f64 { self.behind * (-(now - self.at).max(0.0) / Self::CALM_MS).exp() }
    /// `steps` steps of `beat` ms after the last one, the rope was seen to move.
    pub fn step(&mut self, now: f64, steps: i32, beat: f64) {
        let Some(base) = self.base else { self.restart(now); return };
        let want = base + steps as f64 * beat;
        let off = now - want;
        if off.abs() > 400.0 { self.restart(now); return; }
        // small differences are mostly the reader's; larger ones are the game's
        let real = want + off * if off.abs() < 8.0 { 0.1 } else { 1.0 };
        self.behind = want + self.left(now) - real;
        (self.base, self.at) = (Some(real), now);
    }
    fn restart(&mut self, now: f64) { *self = RopeClock { base: Some(now), behind: 0.0, at: now }; }
    /// Time since the last step, as it should be shown.
    pub fn since(&self, now: f64) -> f64 { self.base.map_or(0.0, |b| now - b - self.left(now)) }
}

/// The moment a picture is for. Pictures are started a little unevenly but shown evenly by the screen.
#[derive(Default)]
pub struct FrameClock { last: f64, shown: f64, gap: f64 }

impl FrameClock {
    pub fn next(&mut self, real: f64) -> f64 {
        let gap = real - self.last;
        self.last = real;
        if self.gap == 0.0 || gap > 60.0 { (self.shown, self.gap) = (real, gap.clamp(1.0, 17.0)); return real; }
        self.gap += (gap - self.gap) * 0.03;
        self.shown += self.gap;
        let off = real - self.shown;
        self.shown = if off.abs() > 25.0 { real } else { self.shown + off * 0.04 };
        self.shown
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    /// Steps as measured in the Steam game: uneven by a millisecond or so, and every 5 seconds one of double length.
    fn steps() -> Vec<f64> {
        let (mut t, mut v, mut r) = (0.0, vec![], 7u32);
        for i in 0..2000 {
            r = r.wrapping_mul(1103515245).wrapping_add(12345);
            let noise = (r >> 16 & 0xFF) as f64 / 255.0 * 2.4 - 1.2;
            t += if i % 150 == 149 { 66.7 } else { 33.34 };
            v.push(t + noise);
        }
        v
    }
    /// The bars' speed from picture to picture: 1 = even. Returns the slowest and the fastest after the start.
    fn speeds(mut at: impl FnMut(f64, &[f64]) -> f64) -> (f64, f64) {
        let s = steps();
        let (mut n, mut last, mut lo, mut hi) = (0, None::<f64>, 9.0f64, -9.0f64);
        for f in 0..18_000 {
            let now = 1000.0 + f as f64 * 10.0 / 3.0;
            let from = n;
            while s[n] <= now { n += 1; }
            let x = n as f64 * 33.34 + at(now, &s[from..n]);
            if let Some(l) = last { if f > 60 { let v = (x - l) / (10.0 / 3.0); lo = lo.min(v); hi = hi.max(v); } }
            last = Some(x);
        }
        (lo, hi)
    }
    #[test]
    fn the_bars_glide() {
        let mut c = RopeClock::default();
        let (lo, hi) = speeds(|now, new| { for s in new { c.step(*s, 1, 33.34); } c.since(now) });
        assert!(lo > 0.75 && hi < 1.25, "between {lo:.2} and {hi:.2} of the right speed");
        // for comparison: drawn from the last step as measured
        let mut last = 0.0;
        let (lo, hi) = speeds(|now, new| { if let Some(s) = new.last() { last = *s; } now - last });
        assert!(lo < 0.0 && hi > 1.3, "{lo:.2} {hi:.2}");
    }
    #[test]
    fn and_stay_true() {
        // a second after a hiccup the bars are where the rope is, to 2 ms
        let (mut c, s) = (RopeClock::default(), steps());
        for (i, t) in s.iter().enumerate() {
            c.step(*t, 1, 33.34);
            if i > 200 && i % 150 > 35 && i % 150 < 148 { assert!((c.since(*t)).abs() < 2.0, "step {i}: {:.1}", c.since(*t)); }
        }
    }
    #[test]
    fn pictures_are_even() {
        let (mut c, mut real, mut last, mut worst) = (FrameClock::default(), 0.0, 0.0, 0.0f64);
        for i in 0..5000 {
            real = i as f64 * 10.0 / 3.0 + [0.0, 1.4, 0.3, 2.2, 0.8][i % 5];
            let t = c.next(real);
            if i > 300 { worst = worst.max((t - last - 10.0 / 3.0).abs()); }
            last = t;
        }
        assert!(worst < 0.35, "{worst:.2} ms uneven");
        assert!((last - real).abs() < 3.0);
    }
}
