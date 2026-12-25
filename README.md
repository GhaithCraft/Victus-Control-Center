# Victus Control Center

**Turn the screen off while your laptop keeps working, and let nothing but you turn it back
on. Run your games at the CPU speed and temperature you choose.**

A Windows app made for the HP Victus 16, written in Rust. It installs as *Victus Pointer
Guard* and works in Arabic and English.

**[العربية](README.ar.md)** · [Download](https://github.com/GhaithCraft/Victus-Control-Center/releases) · [Detailed guide](docs/GUIDE.md) · [Changelog](CHANGELOG.md)

![Version 15.7.1](https://img.shields.io/badge/version-15.7.1-22e3ff)
![Windows 10 and 11, 64-bit](https://img.shields.io/badge/Windows-10%20%7C%2011%20(64--bit)-0078D6)
![Written in Rust](https://img.shields.io/badge/written%20in-Rust-b7410e)
![Arabic and English](https://img.shields.io/badge/languages-Arabic%20%7C%20English-ff3da5)

![The dashboard](docs/images/overview.png)

<sub>Every screenshot here is drawn by the app's own renderer with sample data.</sub>

## New in 15.2

- **The frame limit works again (15.2.1).** Victus sets a game's limit in RTSS and puts the old
  one back after the session. The 30 FPS background limit works with it.
- **Your tools close again after a game.** HWiNFO, RTSS and MSI Afterburner had stayed open
  since 15.0. Only a copy that Victus started is closed.
- **They start quietly.** Their windows are hidden as they open and wait in the notification
  area. A window can still flash for a fraction of a second.
- **The library shows each game's own icon**, read from its executable.
- **A new neon look** on every page, with the pages and controls where they were.

Closing and hiding the tools, and the frame limit, need Windows to elevate your account without a consent prompt.
[How that works](docs/GUIDE.md#game-tools-and-quiet-start).

## Features

### Sleep guard: the screen goes off, your work goes on

- Press **Ctrl+Alt+F9** and the screen goes off while downloads, renders and servers keep
  running.
- External USB mice, USB devices and the charger do not light it again. If Windows does for a
  moment, you see only black at the lowest brightness.
- The display timeout, sleep settings and brightness come back at the end, and after a crash.

![Sleep guard](docs/images/sleep-guard.png)

### Your games, each with its own profile

- Add a game by its EXE. While it runs, its CPU cap, boost policy and EPP apply. When it
  closes, your normal settings return.
- HWiNFO, RTSS and MSI Afterburner can start with your games and close after the last one.
- Each game can have an FPS target, a CPU strategy and its own choice of tools.

| Game library | Game profile |
|---|---|
| ![Game library](docs/images/games.png) | ![Game profile](docs/images/game-profile.png) |

### An adaptive thermal engine (optional)

- It moves the CPU cap to hold a target temperature from 75 to 88 °C, judged on a three-minute
  average, so a short battle keeps its speed.
- It cuts at once on throttling or a heat spike, and learns from your sessions where each game
  should start.
- With frame timing from RTSS it tests small steps and undoes one that did not help.

### Smart center

- It tells play in the foreground from play in the background, and shows which other programs
  load the CPU and GPU.
- Four control modes. **Smart control** applies your game settings and adds a background FPS limit,
  render and priority options. **Observe** applies your settings and only records what Smart control
  would do. **Basic** applies them without recording. **Safe mode** turns everything automatic off.

![Smart center](docs/images/center.png)

### Reports after you play

- **Session review**: FPS, 1% and 0.1% lows, hitches, temperatures, and a comparison with a
  matching earlier session.
- **Health**: what each CPU cap bought in heat and frames, how the cooling holds up over the
  months, and the battery.

| Session review | Health |
|---|---|
| ![Session review](docs/images/review.png) | ![Health](docs/images/health.png) |

### Your device, watched

- **Sensors**: the state of HWiNFO, RTSS and Afterburner, and a read-only sensor check.
- **System**: 15 facts such as refresh rate, Resizable BAR and Game Mode. You are told once
  when one changes; nothing is changed back.
- **OMEN Gaming Hub** (experimental, off by default): asks HP's app for Performance with your
  fan curve while a game needs it, and Balanced otherwise.

| Sensors and tools | System |
|---|---|
| ![Sensors](docs/images/sensors.png) | ![System](docs/images/system.png) |

More pages: [CPU power](docs/images/cpu-power.png) · [Game tuning](docs/images/tuning.png) ·
[OMEN Gaming Hub](docs/images/omen.png)

## Known issues

- **The Windows consent prompt.** If Windows asks for consent to elevate, Victus leaves the
  tools for you to open and does not set the RTSS limit. Set it in the game or in RTSS.

## Install

1. Download `VictusPointerGuardV15_7_1_Setup.exe` from
   [Releases](https://github.com/GhaithCraft/Victus-Control-Center/releases).
2. Compare its SHA-256 with `SHA256SUMS.txt`. The installer is not signed, so Windows may warn
   about an unknown publisher.
3. Run it, approve the Windows prompt, and choose whether it starts when you sign in.

![The installer](docs/images/setup.png)

- **Update:** run a newer setup over the old one. Settings, games and logs stay.
- **Uninstall:** Settings > Apps > Installed apps > **Victus Pointer Guard**.
- **Your data** is in `%LOCALAPPDATA%\VictusPointerGuardV11`.

HWiNFO, RTSS and MSI Afterburner are optional and not included. Live readings need HWiNFO with
**Shared Memory Support** on.

## Shortcuts

| Keys | What they do |
|---|---|
| **Ctrl+Alt+F9** | Turns the screen off. While it is off, wakes it. |
| **Ctrl+Alt+F12** | Wakes the screen and turns the mice back on. |
| **Ctrl+1** to **Ctrl+5** | Open the five sections of the window. |
| **Ctrl+Tab** | Moves between the tabs of a section. |

If your F keys control brightness and volume, hold **Fn** as well.

## Compatibility

Made for the **HP Victus 16** with an Intel Core i7-13700H, an RTX 4060 Laptop GPU and Windows
11 with Modern Standby. Nothing else in this table has been tested:

| Computer | What to expect |
|---|---|
| Other HP Victus and OMEN laptops, Intel Core 12th to 14th generation | Core controls. OMEN automation needs a matching Gaming Hub interface |
| Other laptops, Intel Core 12th to 14th generation with P-cores and E-cores | Core controls, without OMEN |
| AMD Ryzen, or Intel with one kind of core | Sleep guard, CPU profiles and the adaptive engine, without separate P-core settings |
| Desktop PCs | Sleep guard and CPU profiles, without screen brightness |
| 32-bit or ARM Windows, Windows 8.1 or older | Not supported |

GPU readings and the GPU rows on the System page need an NVIDIA GPU.

## What it changes on your PC

- While the guard runs: display and sleep timeouts, brightness, and external USB mice.
- For CPU profiles: the processor cap, boost and EPP of the Balanced plan, while plugged in.
- With RTSS control: the limit in that game's RTSS profile, put back after the session.
- With OMEN switching: power and fan modes, through HP's own app.

It does not write to BIOS, firmware, drivers, GPU clocks or voltage. System, reports and Health
only read.

## Build

With Rust (`x86_64-pc-windows-gnu`) and Python on Windows:

```powershell
cargo test --locked
powershell -ExecutionPolicy Bypass -File tools/build-windows.ps1
```

The program and installer go to `dist`. The app draws its own native Win32 interface with GDI+;
the program is about 2 MB and the installer about 3.4 MB. See [DEVELOPMENT.md](DEVELOPMENT.md)
for the source layout, the tests and the build from Linux.

## More

- [Detailed guide](docs/GUIDE.md) and [Arabic guide](docs/GUIDE-AR.md)
- [Smart center guide, in Arabic](docs/V15-AR.md) and [15.0 validation notes](docs/V15-Validation.md)
- [LEARNING.md](LEARNING.md): how the code works (in Arabic)
- [PORT-PLAN.md](PORT-PLAN.md): how the earlier Go version was ported

HP, Victus and OMEN are trademarks of HP Inc. This project is not affiliated with HP.
