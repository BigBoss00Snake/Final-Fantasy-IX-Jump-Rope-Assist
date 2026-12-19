# Final Fantasy IX Jump Rope Assist

A small Windows program that shows how well your button presses are timed in Final Fantasy IX's jump rope, like a rhythm game:
when to press, and whether each press was on point, too early or too late.

![The lane with the coming jumps, and the verdict for each press](docs/picture.png)

> [!IMPORTANT]
> **This is not an autoclicker.** It is only an input tracker. It watches the game and your own presses and tells you whether they were
> on point, too early or too late. It never presses a button, never changes the game and never writes to its memory. Every jump is yours.

> [!IMPORTANT]
> **Steam version: the game has to be capped at 30 FPS to work properly.** Without the cap the game itself throws away some of your
> presses, and no amount of good timing helps. See [Cap the Steam game at 30 FPS](#cap-the-steam-game-at-30-fps).

## Two versions
| Version | For |
|---|---|
| **FFIX Jump Rope Assist (PlayStation)** | The US PlayStation game in the [DuckStation](https://www.duckstation.org/) emulator |
| **FFIX Jump Rope Assist (Steam)** | The Windows game from Steam: the original 64-bit version, without mods |

You need your own copy of the game. Windows 10 or 11, 64 bit.

## Start
1. Download the zip for your version from **Releases** and unpack it anywhere.
2. Start the game, **windowed**, so the program can stay on top of it.
3. Open the program. It finds the game by itself. Closing or restarting either one is fine.
4. Go to the jump rope girls in Alexandria and talk to them.

Windows may warn about an unknown publisher, because the program is not signed. Choose *More info* > *Run anyway*, or
[build it yourself](#build-it-yourself).

## Cap the Steam game at 30 FPS
The game draws a little more than 30 pictures a second but moves the rope exactly 30 times. So every 5 to 11 seconds there is one
picture without a step, and a press that begins in it is forgotten. At 30 pictures a second that cannot happen.

1. Close the game.
2. **NVIDIA:** NVIDIA app > **Graphics** > **Program Settings** > **Final Fantasy IX** > **Max Frame Rate** > **30**. If the game isn't in the
   list, add `steamapps\common\FINAL FANTASY IX\x64\FF9.exe`.
   **Other graphics cards:** use the frame limit of your driver, or a limiter such as RivaTuner Statistics Server (not tested).
3. Start the game again. The cap only takes effect when the game starts.
4. Stand near the girls for about 40 seconds and look at the lower right of the program:
   - **"No blind moments: every press counts"**: the cap works.
   - **"Blind moment … s ago"**: it does not. Check that the setting was saved, or try 29.

Also leave the game's high speed mode off, and click on the game after you have used this program: the Steam game ignores the
controller while another window is active. The PlayStation version needs no cap.

## What you see
- **The lane:** each blue block is one jump, sliding towards the thin white line. A press counts while the block is under the line; the
  gold line is the best moment. The sign above says PRESS, OK or WAIT.
- **The verdict:** PERFECT, GOOD or CLOSE with the milliseconds early or late; TOO EARLY, TOO LATE or SECOND PRESS when it didn't count.
- **The bar below:** where your last presses fell. Green counts.
- **The small bars:** your last runs. The reason each one ended is in `runs.csv` beside the program.

## Practice
The same rope without the game's risk, from 0, 20, 50, 100, 200 or 300 jumps. Press Space, or the game's own jump button while the game runs.

## Tips
- **One press a swing.** A second press after the window closes takes the good one back.
- **Too early is not the end.** The game ignores that press; press again at the right moment.
- **200 to 299:** quick and slow swings take turns. Don't follow the rope: one steady beat (383 ms, about 157 a minute) fits every swing. The
  gold lines show it.
- **The first jump is free:** the press that starts the rope counts for it.
- **Always a bit early or late?** Change **shift**, or click **fit to me** after a few jumps.

## Your data
Settings and results are plain files beside the program (`settings.txt`, `runs.csv`, and in the Steam version `presses.csv` and `missed.txt`).
Nothing is sent anywhere. Delete them to start fresh.

## Build it yourself
Needs [Rust](https://rustup.rs/) with the Visual Studio build tools, and [Node.js](https://nodejs.org/) for the licence notices.

    .\build.ps1

makes both versions in `dist`. `cargo test` and `cargo test --features steam` run the tests. How the game judges a press is in
[docs/HOW-THE-GAME-JUDGES.md](docs/HOW-THE-GAME-JUDGES.md).

## Licence and credits
The program is under the [MIT licence](LICENSE). It contains no code, pictures, text or sound of the game. The notices of the open-source
libraries it is built with come in each zip.

With thanks to the [Memoria](https://github.com/Albeoris/Memoria) project, whose open engine shows how the game's scripts are read.

A fan project, not affiliated with or endorsed by Square Enix, Sony, Valve or DuckStation. FINAL FANTASY is a registered trademark of
Square Enix Holdings Co., Ltd.
