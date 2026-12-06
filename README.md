# Victus Control Center

**Turn the screen off while your laptop keeps working, and let nothing but you turn it back
on. Run your games at the CPU speed and temperature you choose.**

A Windows app made for the HP Victus 16, written in Rust. It installs as *Victus Pointer
Guard*.

![Version 12.0.7](https://img.shields.io/badge/version-12.0.7-38bdf8)
![Windows 10 and 11, 64-bit](https://img.shields.io/badge/Windows-10%20%7C%2011%20(64--bit)-0078D6)
![Written in Rust](https://img.shields.io/badge/written%20in-Rust-b7410e)

![The Overview page](docs/images/overview.png)

<sub>Screenshots of the program itself, running on a test setup with sample sensor
readings.</sub>

## Made for

The **HP Victus 16** with:

- an Intel Core i7-13700H (6 performance cores and 8 efficient cores);
- an NVIDIA GeForce RTX 4060 Laptop GPU;
- Windows 11 with Modern Standby.

Every feature is developed and tested on this laptop. The app began as the screen-off
button the laptop lacks: for when the lid stays open, or the laptop does not notice that
the lid is closed.

## Should also work on

None of these is tested yet. This is what each feature needs:

| Computer | What to expect |
|---|---|
| Other HP Victus and OMEN laptops with an Intel Core of the 12th, 13th or 14th generation | Everything, as on the Victus 16 |
| Other Windows laptops with an Intel Core of the 12th, 13th or 14th generation (performance and efficient cores) | Everything |
| Laptops with AMD Ryzen, or an Intel CPU with one kind of core | The Sleep guard in full. CPU profiles and the adaptive engine through Windows' processor settings, without the separate settings for performance cores |
| Desktop PCs | The Sleep guard and the CPU profiles. There is no screen brightness to lower |
| 32-bit or ARM Windows, Windows 8.1 or older | Not supported |

Without HWiNFO, the adaptive engine reads the GPU through the NVIDIA driver, so other GPUs
need HWiNFO for GPU readings.

## Features

### Sleep guard: the screen goes off, your work goes on

Turn the screen off with **Turn display off**, the tray menu or **Ctrl+Alt+F9**.
Downloads, renders, music and game servers keep running.

- **No sleep in between.**
  - Windows is kept awake while the screen is off.
  - On Modern Standby laptops such as the Victus 16, the usual way of turning the screen
    off puts the PC to sleep. The guard uses Windows' own display timeout instead.
- **Nothing turns it back on by accident.**
  - External USB mice are switched off while the screen is off, and back on afterwards.
    They are found automatically.
  - Plugging or unplugging a USB device (a cooling pad, a drive) or the charger does not
    end the guard.
  - Programs that ask Windows to keep the screen on, such as video players and games, are
    overruled while the guard runs.
  - With **Wake only with Ctrl+Alt+F9 or F12** (on by default), the keyboard and the
    touchpad do nothing while the screen is off.
  - If Windows still lights the screen for a moment, the screen shows only black at the
    lowest brightness. It goes off again within a second or two.
- **The shortcut always works.**
  - Ctrl and Alt count in any order, even if you pressed them before the screen went off.
  - After waking, the app checks that the screen is on, and wakes it again if it stayed
    dark.
  - In the dark, Ctrl+Alt+F9 only wakes the screen. It never starts a new guard.
  - On the lock screen and the Ctrl+Alt+Del screen no program can hear keys. There, any
    key wakes the screen as usual, so you are never shut out.
- **Everything comes back.**
  - The display timeout, sleep settings, brightness and display requests are saved first,
    and restored at the end.
  - If the app crashes, a separate recovery process and a journal on disk bring the mice
    back. The settings come back at the next start.
  - **Emergency Restore** in the Start menu does it by hand.
- **Test 20 sec** runs a short guard, to check everything on your PC first.
- **Protect Windows Sleep automatically** (experimental): when Windows goes to sleep,
  external USB mice are switched off so they cannot wake it, and restored after.
- A guard ends by itself after 24 hours.

![The Sleep guard page](docs/images/sleep-guard.png)

### Games and automatic CPU profiles

- **Game library.** Add a game by picking its EXE, or by typing its name.
- **Auto.**
  - While a listed game runs, its profile is applied.
  - When the game closes, the CPU goes back to Default / Work, or to the settings from
    before, after a delay you choose (5 to 60 seconds).
  - Windows notifications say what happened, if you want them.
- **Profiles.** One global profile serves every game; any game can have its own. A profile
  sets:
  - the frequency cap: 2.8 to 4.2 GHz, or none;
  - the boost policy: Aggressive, Efficient enabled, or Disabled;
  - EPP, the hint between speed and efficiency: unchanged, 50, 65 or 80;
  - what happens when the game closes, and after how long.
- **Interruptions.** If a game session is cut short (a crash, a power cut), the CPU
  settings are put back at the next start.

![The Games page](docs/images/games.png)

### Adaptive thermal engine (opt-in)

- It keeps the CPU near a target temperature, from 75 to 88 °C. It moves the frequency cap
  between a minimum (2.6 to 3.5 GHz) and the profile's cap.
- It works from readings averaged every 2 seconds, in small steps. It cuts faster on heat
  spikes and throttling, and gives speed back when there is room.
- Options: EPP assist (up to 65 or 80), and a separate cap and EPP for the performance
  cores.

![The Game profile page](docs/images/game-profile.png)

### Manual CPU profiles

- One click each:
  - **Default / Work**: no cap;
  - **Gaming**: 4.2 GHz;
  - **Balanced**: 4.0 GHz;
  - **Cool**: 3.8 GHz;
  - **Quiet**: 3.5 GHz.
- They change Windows' processor power settings: the plugged-in values of the Balanced
  plan. This is a frequency policy, not a temperature limit.
- The page shows what a cap means for each kind of core, for example *P-cores up to
  3.09 GHz · E-cores up to 2.29 GHz*.

![The CPU power page](docs/images/cpu-power.png)

### Live readings and sensors

- **Overview**, from HWiNFO while the window is open:
  - CPU temperature, as a 20-second average and a 5-minute chart;
  - CPU package power;
  - GPU temperature and load;
  - FPS;
  - the current cap.
- **HWiNFO, if you use it.**
  - The app finds it automatically, or you choose it.
  - It can start by hand, with games, or with the app. The app closes only a copy it
    started itself.
  - HWiNFO is not included; get it from its own website. Its free version shares sensor
    readings for 12 hours at a time, then you switch the sharing on again in HWiNFO.
- **Windows sensor calibration.** While HWiNFO runs during adaptive sessions, the app
  learns how a Windows thermal zone follows the CPU. After that, the engine also works
  without HWiNFO.
- **Check sensors**: a read-only report of HWiNFO, the Windows sensors and the CPU
  settings in effect, saved as `sensor-check.txt`.

![The Sensors page](docs/images/sensors.png)

### Everyday use

- It can start with Windows, in the notification area. The tray menu has Open, Turn display
  off, Wake / restore and Exit.
- The **Events** page shows everything the app did (`events.log`).
- The installer updates in place, and closes a running copy for you. Uninstalling keeps
  your settings and logs.

## New in 12.0.7

- **What Windows lights, you do not see.**
  - Windows turns the screen on by itself for a key press, for some USB devices such as a
    cooling pad, and for the charger. No program can stop that.
  - Now, with **Wake only with Ctrl+Alt+F9 or F12** on, a black layer covers every screen
    and the brightness is 0 while the screen is off. Such a moment shows nothing.
- **Your brightness comes back first.** It is saved before it is lowered, and restored
  before the screen wakes for you. After a crash, it comes back at the next start.
- **Never stuck on a black screen.** If the app stops responding for 5 seconds, the black
  layer goes away.
- **Keys stay fast.** The black layer runs apart from the keyboard lock, so it never delays
  a key press.

Earlier versions are in [CHANGELOG.md](CHANGELOG.md).

## Shortcuts

| Keys | What they do |
|---|---|
| **Ctrl+Alt+F9** | Turns the screen off (starts the guard). While the guard runs, ends it and wakes the screen. |
| **Ctrl+Alt+F12** | Wakes the screen and turns the mice back on. |

If your F keys control brightness and volume, hold **Fn** as well.

## Install

1. Download `VictusPointerGuardV12_0_7_Setup.exe` from
   [Releases](https://github.com/GhaithCraft/Victus-Control-Center/releases).
2. Run it, and allow administrator access: the app needs it to switch USB devices and
   power settings.
   - Windows may warn that the publisher is unknown. Choose **More info**, then **Run
     anyway**.
3. Choose whether it starts when you sign in.

![The installer](docs/images/setup.png)

- **Update:** run a newer setup over it. Your settings, games and logs stay.
- **Uninstall:** Settings > Apps > Installed apps > **Victus Pointer Guard**.
- **Your data:** settings and logs are in `%LOCALAPPDATA%\VictusPointerGuardV11`.

## What it changes on your PC

- Only Windows power settings, and all of them are put back:
  - while the guard runs: the display timeout, sleep timeouts, brightness, and overrides
    for programs that keep the screen on;
  - for CPU profiles: the processor cap, boost and EPP.
- External USB mice stay switched off only until the app turns them back on, or Windows
  restarts.
- It never changes fans, BIOS, firmware, drivers or security settings.

## Built with

- **Rust** (2021 edition).
  - One native 64-bit Windows program of about 1 MB, with a 2.1 MB installer.
  - No .NET, no browser engine, nothing else to install.
- The **Win32 API**, through Microsoft's `windows-sys` crate:
  - power management, device management, raw input and low-level keyboard hooks;
  - GDI+, with which the app draws its own interface.
- `serde` and `serde_json` for the settings files.
- The rules live apart from the Windows code:
  - `src/policy` holds them, with 123 unit tests that run on any system (`cargo test`);
  - `src/win` talks to Windows.
- An earlier version was written in Go (11.x). The app was ported to Rust module by module,
  with its tests.
- **Reproducible builds:** the same source always gives byte-identical files. The release
  is built on Linux with `cargo-zigbuild`.

To build it or run the tests, see [DEVELOPMENT.md](DEVELOPMENT.md).

## More

- [CHANGELOG.md](CHANGELOG.md): every version.
- [DEVELOPMENT.md](DEVELOPMENT.md): building, testing and the source layout.
- [LEARNING.md](LEARNING.md): notes on how the code works (in Arabic).
- [PORT-PLAN.md](PORT-PLAN.md): how the Go version was ported.

HP, Victus and OMEN are trademarks of HP Inc. This project is not affiliated with HP.
