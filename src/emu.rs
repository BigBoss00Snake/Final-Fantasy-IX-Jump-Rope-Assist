//! The PlayStation game in a running DuckStation: where the console's memory is, and the rope in it.
use crate::{follow::{Game, JUMP_KEYS, Look, ROPE_BYTES, Status}, process::Process};

pub const RAM_SIZE: usize = 0x20_0000;

/* ---------- finding the game in the PlayStation's memory ---------- */

/// Something that holds the 2 MB of the PlayStation (the emulator, or a made-up one in the tests).
pub trait Ram {
    fn get(&self, addr: u32, buf: &mut [u8]) -> bool;
    fn word(&self, addr: u32) -> Option<u32> { let mut b = [0; 4]; self.get(addr, &mut b).then(|| u32::from_le_bytes(b)) }
}
pub struct Console { process: Process, base: usize }
impl Ram for Console {
    fn get(&self, addr: u32, buf: &mut [u8]) -> bool {
        let a = (addr & 0x1F_FFFF) as usize;
        a + buf.len() <= RAM_SIZE && self.process.read(self.base + a, buf)
    }
}

/// One MIPS instruction, taken apart. Code is recognised by what it does; no code of the console or the game is kept here.
#[derive(Clone, Copy)]
struct Ins(u32);
impl Ins {
    fn op(self) -> u32 { self.0 >> 26 }
    fn rs(self) -> u32 { self.0 >> 21 & 31 }
    fn rt(self) -> u32 { self.0 >> 16 & 31 }
    fn rd(self) -> u32 { self.0 >> 11 & 31 }
    fn imm(self) -> u32 { self.0 & 0xFFFF }
    /// register arithmetic of one kind
    fn alu(self, kind: u32) -> bool { self.op() == 0 && self.0 & 0x7FF == kind }
    fn load_upper(self) -> bool { self.op() == 15 }
    fn load_word(self) -> bool { self.op() == 35 }
    fn add_constant(self) -> bool { self.op() == 9 }
    fn or_constant(self) -> bool { self.op() == 13 }
    fn jump(self) -> bool { self.op() == 2 }
}
const AND: u32 = 36;
const NOR: u32 = 39;
const JUMP_REGISTER: u32 = 8;
/// the register MIPS keeps for the system's own use
const KERNEL_REGISTER: u32 = 26;

fn instructions(b: &[u8]) -> Vec<Ins> { b.chunks_exact(4).map(|c| Ins(u32::from_le_bytes([c[0], c[1], c[2], c[3]]))).collect() }
/// The address made by an upper half and the signed lower half that follows it.
fn address(upper: Ins, lower: Ins) -> u32 { (upper.imm() << 16).wrapping_add(lower.imm() as i16 as i32 as u32) }

/// Where an error or interrupt lands (0x80), a PlayStation jumps on through the register kept for the system.
fn console_starts(at_0x80: &[u8; 12]) -> bool {
    let v = instructions(at_0x80);
    let k = KERNEL_REGISTER;
    v[0].load_upper() && v[0].rt() == k && v[1].add_constant() && v[1].rs() == k && v[1].rt() == k && v[2].alu(JUMP_REGISTER) && v[2].rs() == k
}

impl Console {
    pub fn open() -> Result<Console, Status> {
        let process = Process::find("duckstation").ok_or(Status::NotRunning)?;
        for r in process.regions().iter().filter(|r| r.size >= RAM_SIZE) {
            let mut h = [0u8; 12];
            if process.read(r.base + 0x80, &mut h) && console_starts(&h) { return Ok(Console { base: r.base, process }); }
        }
        Err(Status::NoGame)
    }
}

/// Where things are. Found by the game's own code, so another revision of the disc works as long as the code is alike.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Places {
    /// buttons held, then (next word) buttons that went down in this tick
    keys: u32,
    /// pointer to the variables of the current area
    vars: u32,
    /// pointer to the script of the current area
    script: u32,
}

impl Places {
    pub fn find(ram: &dyn Ram) -> Option<Places> {
        // the US disc's places first, confirmed by the code that uses them; then a search for that code
        let mut code = vec![0u8; 0x9_0000];
        if !ram.get(0x8001_0000, &mut code) { return None; }
        let w = instructions(&code);
        // the buttons are read once per tick: keep the 26 button bits, then take what was held before and what is not
        // held now. The address is the one "held before" is loaded from.
        let keys = w.windows(8).find(|v| {
            v[0].load_upper() && v[0].imm() == (1 << 26 - 16) - 1 && v[2].or_constant() && v[2].imm() == 0xFFFF && v[2].rt() == v[0].rt()
                && v[4].load_upper() && v[5].alu(AND) && v[5].rt() == v[0].rt() && v[6].load_word() && v[6].rs() == v[4].rt() && v[7].alu(NOR) && v[7].rt() == v[5].rd()
        }).map(|v| address(v[4], v[6]))?;
        // a script variable of the current area: load the pointer to them, then go on to the common part, adding nothing
        let vars = w.windows(4).find(|v| {
            let r = v[0].rt();
            v[0].load_upper() && v[1].load_word() && v[1].rs() == r && v[1].rt() == r && v[2].jump() && v[3].add_constant() && v[3].rs() == r && v[3].rt() == r && v[3].imm() == 0
        }).map(|v| address(v[0], v[1]))?;
        // the script's address is kept in two places; the first one that points at a script ("EV", version 2)
        let script = [0x8007_9550u32].into_iter().chain((0x8006_0000..0x8008_0000).step_by(4)).find(|a| {
            ram.word(*a).is_some_and(|p| p >> 24 == 0x80 && p % 4 == 0 && { let mut h = [0; 4]; ram.get(p, &mut h) && h[..3] == *b"EV\x02" })
        })?;
        Some(Places { keys, vars, script })
    }
}

/// Is the rope in this area's script? Returns where its variables start (37 in discs 1 and 2, 53 later). The rope is the
/// one thing that compares a position with the window's end (80), the jump (88) and a whole swing (160).
fn rope_at(script: &[u8]) -> Option<u32> {
    // how the script language writes "area variable (16 bit) < limit"
    const AREA_16_BIT: u8 = 0xD9;
    const NUMBER: u8 = 0x7D;
    const LESS: u8 = 0x18;
    let compares = |variable: u8, limit: u8| script.windows(6).any(|w| *w == [AREA_16_BIT, variable, NUMBER, limit, 0, LESS]);
    (0..200).find(|v| compares(*v, 80) && compares(*v, 72) && compares(*v, 160) && compares(*v + 2, 88)).map(u32::from)
}

/// Follows one running game.
pub struct Duck<R: Ram = Console> { ram: R, places: Option<Places>, script: u32, head: [u8; 16], rope: Option<u32> }

impl Game for Duck {
    fn open() -> Result<Duck, Status> { Ok(Duck::on(Console::open()?)) }
    fn area(&mut self) -> Option<(Status, i32)> { self.find_area() }
    fn look(&mut self) -> Option<Look> { self.read() }
}

impl<R: Ram> Duck<R> {
    fn on(ram: R) -> Duck<R> { Duck { ram, places: None, script: 0, head: [0; 16], rope: None } }
    fn find_area(&mut self) -> Option<(Status, i32)> {
        let ram = &self.ram;
        let mut k = [0; 12];
        if !ram.get(0x80, &mut k) || !console_starts(&k) { return None; }
        if self.places.is_none() { self.places = Places::find(ram); }
        let Some(p) = self.places else { return Some((Status::NoGame, 0)); };
        let (at, mut head) = (ram.word(p.script).unwrap_or(0), [0; 16]);
        ram.get(at, &mut head);
        if at != self.script || head != self.head || self.rope.is_none() {
            (self.script, self.head) = (at, head);
            let mut s = vec![0; 0x6000];
            self.rope = if head[..2] == *b"EV" && ram.get(at, &mut s) { rope_at(&s) } else { None };
        }
        // the game's own list of the best three (its script variables 496, 499 and 502)
        let mut r = [0; 4];
        ram.get(0x8007_AEF0 + 496, &mut r);
        Some((if self.rope.is_some() { Status::Rope } else { Status::Elsewhere }, i32::from_le_bytes([r[0], r[1], r[2], 0])))
    }
    fn read(&mut self) -> Option<Look> {
        let Some(p) = self.places else { return Some(Look { key: false, rope: None, pad: 0, blind: false }); };
        let key = self.ram.word(p.keys + 4)? & JUMP_KEYS != 0;
        let Some(rope) = self.rope else { return Some(Look { key, rope: None, pad: 0, blind: false }); };
        let mut b = [0; ROPE_BYTES];
        self.ram.get(self.ram.word(p.vars)? + rope, &mut b).then_some(Look { key, rope: Some(b), pad: 0, blind: false })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{cell::RefCell, rc::Rc};
    /// A console made up for the test: its code does the same as the game's, but is not the game's.
    #[derive(Clone)]
    struct Made(Rc<RefCell<Vec<u8>>>);
    impl Ram for Made {
        fn get(&self, addr: u32, buf: &mut [u8]) -> bool {
            let a = (addr & 0x1F_FFFF) as usize;
            buf.copy_from_slice(&self.0.borrow()[a..a + buf.len()]);
            true
        }
    }
    impl Made {
        fn put(&self, addr: u32, b: &[u8]) { let a = (addr & 0x1F_FFFF) as usize; self.0.borrow_mut()[a..a + b.len()].copy_from_slice(b); }
        fn words(&self, addr: u32, w: &[u32]) { for (i, x) in w.iter().enumerate() { self.put(addr + 4 * i as u32, &x.to_le_bytes()); } }
        fn script(&self, rope: Option<u8>) {
            self.put(0x8010_0000, &[0; 0x6000]);
            self.put(0x8010_0000, b"EV\x02\x05");
            if let Some(v) = rope {
                for (i, (var, limit)) in [(v, 80u8), (v, 72), (v, 160), (v + 2, 88)].into_iter().enumerate() {
                    self.put(0x8010_0800 + 32 * i as u32, &[0xD9, var, 0x7D, limit, 0, 0x18]);
                }
            }
        }
    }
    fn constant(op: u32, rs: u32, rt: u32, imm: u32) -> u32 { op << 26 | rs << 21 | rt << 16 | imm & 0xFFFF }
    #[test]
    fn finds_the_rope_by_what_the_code_does() {
        let m = Made(Rc::new(RefCell::new(vec![0; RAM_SIZE])));
        // an interrupt jumps on through the system's register
        m.words(0x8000_0080, &[constant(15, 0, 26, 0), constant(9, 26, 26, 0x1234), 26 << 21 | JUMP_REGISTER]);
        let mut d = Duck::on(m.clone());
        assert_eq!(d.find_area(), Some((Status::NoGame, 0)), "a console without the game");
        // reads the buttons: keeps 26 of them, then compares with what was held, at 0x80081000 - 0x100
        m.words(0x8002_0000, &[constant(15, 0, 3, 0x3FF), constant(15, 0, 2, 0x8007), constant(13, 3, 3, 0xFFFF), constant(35, 2, 2, 0), constant(15, 0, 6, 0x8008),
            2 << 21 | 3 << 16 | 5 << 11 | AND, constant(35, 6, 2, 0xFF00), 5 << 16 | 3 << 11 | NOR]);
        // loads the pointer to the area's variables, at 0x80080000 + 0x200
        m.words(0x8003_0000, &[constant(15, 0, 4, 0x8008), constant(35, 4, 4, 0x200), 2 << 26, constant(9, 4, 4, 0)]);
        m.words(0x8007_9550, &[0x8010_0000]);
        m.words(0x8008_0200, &[0x8009_0000]);
        m.put(0x8007_AEF0 + 496, &[123, 0, 0]);
        m.script(None);
        assert_eq!(d.find_area(), Some((Status::Elsewhere, 123)));
        assert!(d.read().unwrap().rope.is_none());
        for rope in [37u8, 53] {
            m.script(Some(rope));
            m.put(0x8010_0004, &[rope]); // another area has another script
            assert_eq!(d.find_area(), Some((Status::Rope, 123)), "variables at {rope}");
            let now = [40, 0, 32, 0, 4, 1, 18, 0, 0, 8, 10, 0];
            m.put(0x8009_0000 + rope as u32, &now);
            m.words(0x8007_FF04, &[0]);
            let l = d.read().unwrap();
            assert_eq!((l.key, l.rope), (false, Some(now)));
            m.words(0x8007_FF04, &[0x2_0000]);
            assert!(d.read().unwrap().key, "the confirm button");
            m.words(0x8007_FF04, &[0x1_0000]);
            assert!(!d.read().unwrap().key, "another button");
        }
    }
}
