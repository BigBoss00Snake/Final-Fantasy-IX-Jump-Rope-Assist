# How the game judges the jump rope

Read from the game's own script (Alexandria Square, on the US discs; the disc 3 version is the same with its variables 16 bytes
further) and checked tick by tick against recorded runs of the real game.

## The rope
- A position from 0 to 160, moved by `speed` every game tick (2 frames, 33.4 ms).
- A press counts at positions 0 to 79. At 88 the game looks whether there was one: yes = a jump, no = tripped.
- A press from 80 on is ignored if there was none before; if there was one, it **takes it back** (until the look at 88).
- X and Square count. Holding the button does nothing: only the moment it goes down.

| Jumps | speed | one swing | looks that count | a press counts for |
|---|---|---|---|---|
| 0 to 19 | 8 | 667 ms | 10 | 333 ms |
| 20 to 49 | 10 | 534 ms | 8 | 267 ms |
| 50 to 99 | 12 | 467 ms | 7 | 234 ms |
| 100 to 199 | 13 | 434 ms | 7 | 234 ms |
| 200 to 299 | 17 and 13 in turn | 334 and 434 ms | 5 and 7 | 167 and 234 ms |
| 300 and on | 14 | 400 ms | 6 | 200 ms |

## The steady beat in the 200s
Two swings last 767 ms. Pressing every 383.7 ms, in the middle of the quick windows and 17 ms after the middle of the slow
ones, stays inside every window with about 83 ms to spare on the quick swings. The test presses like that from 204 to 299,
up to 75 ms off the beat either way, and never trips.

## Where it is in memory (US version, read only)
| What | Address |
|---|---|
| Buttons held, and buttons that went down this tick | `8007B978`, `8007B97C` (X = `20000`, Square = `80000`) |
| Pointer to the area's variables | `8007AECC` |
| Pointer to the area's script | `80079550` |
| Variables: position, position before | +37, +39 (16 bit) |
| state, pressed, count (24 bit), speed, length of the jump, uneven | +41, +42, +43, +46, +47, +48 |
| The three best scores | `8007B0E0`, `8007B0E3`, `8007B0E6` (24 bit) |

The program finds the first three by the code that uses them, not by the address.

## The Windows version from Steam
The same script with the same rules and variables, at 30 ticks a second. It runs on Unity with the Mono runtime, whose objects move
every start, so `src/steam.rs` follows them by name:
- `PersistenSingleton<EventEngine>.instance` → `E` → `mapvar` (80 bytes): the area's variables. The rope is at 37 in area 103 and
  at 53 in area 2456 (`FF9StateSystem` → `common` → `FF9` → `fldMapNo`).
- `ETb.sKeyOn`: the buttons that went down in this tick.
- `FF9StateSystem` → `eventState` → `gEventGlobal` (2048 bytes): the three best scores at 496, 499 and 502.
- `HonoBehaviorSystem._fastMode`: the high speed mode. `HonoluluFieldMain.eventEngineRunningCount`: counts the ticks; the same
  number half a second later means the game is paused.

### What is different about its buttons
- The controller counts only while the game's window is the active one (`HonoInputManager.ApplicationIsActivated`).
- **Blind moments.** The area's main object (`HonoluluFieldMain`) adds up the time of each picture in `cumulativeTime` and makes a step only
  when a thirtieth of a second has come together. The game really draws about 30.1 to 30.2 pictures a second, so every 5 to 11 seconds a
  picture gets no step. "The button went down" is kept for one picture only (`HonoInputManager.isInputDown`): if it happens in that one, the
  rope never sees it. Seen in recordings about once in 150 to 350 presses,
  which makes 1,000 jumps in a row very unlikely. At 30 pictures a second there are none, because the game then makes one step for
  every picture: a run of more than 1,000 jumps with the limit on lost no press this way.
- These are also the "double steps" (67 ms) that made the bars hop. `src/clock.rs` glides through them.

## Whose is what
- The program is written from scratch. It holds no code, text, picture or sound of the game, the console or the emulator: it knows the
  rules (numbers, as in the table) and recognises the game's code by what the instructions do.
- The command list of the script language was looked up in [Memoria](https://github.com/Albeoris/Memoria) (MIT); nothing of it is copied.
- The six swing lengths in a test were first measured by the authors of an auto-jump script for the PS4. That script is not used here.
