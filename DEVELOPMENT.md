# Development

How the project is built, tested and published. What the program does is in
[README.md](README.md); what each version changed is in [CHANGELOG.md](CHANGELOG.md).

## Build (reproducible, from Linux)

Toolchain used:

- rustc / cargo 1.97.0.
- The Windows standard library for `x86_64-pc-windows-gnu` 1.97.0, from conda-forge's
  `rust-std-x86_64-pc-windows-gnu-1.97.0-unix_0.conda` (sha256
  657f90d12e97ea9977ad3da13393b29f36ad20424745b344cde7c5dba4fb5a11). Its
  `lib/rustlib/x86_64-pc-windows-gnu` goes into the toolchain's `lib/rustlib`.
- zig 0.17.1 (`pip install ziglang==0.17.1`) and cargo-zigbuild 0.24.1, as the linker.
  Its `zig rc` compiles the resources.

```
bash tools/release.sh
```

The script:

1. Draws the icon.
2. Compiles a resource (icon, version, manifest) for each exe.
3. Builds the program, the uninstaller, then the setup, which embeds the first two from
   `payload/`.
4. Zeroes each link timestamp.

Results go to `dist/` with `SHA256SUMS.txt`. `Cargo.lock` pins every dependency. Two runs,
and a run from the source zip in a fresh directory, give identical files. The installer
programs need the files the script makes first, so `cargo check --features setup` works
only after one run of it.

To render the previews, run:

```
cargo run --example preview -- cc:PAGE[:open=LIST] out.png <regular font> <bold font> [scale] [samples.csv]
```

## Source layout

| Path | Role |
|---|---|
| `src/policy/` | The Go program's decisions, file by file (`power`, `thermal`, `selection`, `guard_health`, `display_guard`, `protected`, `auto_cpu`, `auto_profile`, `adaptive`, `sensors`, `cpu_topology`, `hwinfo_launch`, `builtin_sensors`, `hwinfo_check`), with the Go tests |
| `src/settings.rs`, `src/store.rs` | `settings.json` (same fields), atomic writes, the event log |
| `src/forms.rs` | Option lists, the profile editor, CPU profile texts |
| `src/ui.rs` | The Control Center as drawing commands and click areas (1160 × 720 logical) |
| `src/setup_scene.rs` | The installer's screens (640 × 400 logical) |
| `src/draw.rs` | Drawing commands shared by both, and the icon |
| `src/win/` | Windows only, all `unsafe` lives here |
| `src/win/app.rs` | Program state and the guard orchestration (`ui.go`) |
| `src/win/auto.rs` | Auto CPU, sessions, adaptive engine, CPU profiles, HWiNFO, Check sensors |
| `src/win/device.rs` | USB mice, the recovery journal and the recovery worker (`device.go`) |
| `src/win/power.rs`, `hwinfo.rs`, `builtin.rs` | Power settings, HWiNFO access and start, performance counters and NVML |
| `src/win/window.rs`, `gdip.rs`, `entry.rs` | The window, tray, notifications and drawing; start-up (`main`) |
| `src/win/install.rs`, `wizard.rs`, `src/bin/` | Setup and uninstaller (feature `setup`) |
| `examples/preview.rs` | Renders every page and installer screen to PNG on any OS; writes the `.ico` |
| `examples/fake_hwinfo.rs` | Test tool: publishes a synthetic HWiNFO shared memory |
| `PORT-PLAN.md` | The port's decisions and the inventory of the Go files |

## Tests

- **`cargo test`: 116 tests on any OS.** All 88 test functions of the Go program pass in
  Rust, with the same tables. The closed-loop simulations of the adaptive engine use
  Go's `math/rand` streams, reproduced bit for bit.
  The other tests cover:
  - the settings file (the user's real `settings.json` reads and writes back identically);
  - the forms and texts;
  - every page of the interface: it fits the window, and every 11.11.3 control is
    reachable;
  - the installer screens.
- **`cargo clippy`** for Linux and for `x86_64-pc-windows-gnu`, with and without
  `--features setup`: no warnings.
- **The program under Wine 9.0**, driven by real clicks. Three test stand-ins replaced what
  Wine lacks:
  - `powrprof.dll`, which keeps the power values in a file;
  - `schtasks.exe`;
  - a simulated USB mouse (`--features fakedev`, never in a release).

  Checked:
  - the user's settings load; adding a game by name with Enter saves it lowercase;
  - a per-game profile saves; drop-down lists scroll to their value; a manual profile
    turns Auto off.
  - **Game session end to end**, with `fake_hwinfo` replaying a real HWiNFO log and a
    stand-in `rdr2.exe`:
    - the session file is written before any change and the profile verified;
    - the no-data notice comes after a minute;
    - adaptive steps go 3500 → 3200 → 2900 → 2800, with the minimum-cap warning;
    - after the game closes and the 20-second delay, the settings are restored, the
      summary logged and the file removed;
    - after a simulated crash mid-session, the settings are restored at the next start.
  - Check sensors: report and dialog.
  - A second start brings the window forward; `--startup` stays in the notification
    area; Exit completely.
  - **The guard on the simulated mouse:**
    - the journal is written before the switch-off;
    - ARMED;
    - the mouse re-detected while armed is switched off again and the guard continues;
    - the display-off timeout and its message;
    - Wake / restore;
    - the main program killed while armed: the worker restores the mouse by itself;
    - a leftover journal is restored at startup.
  - **12.0.1, a mouse plugged in again while the display is off.** The test build also takes
    stand-in display and input events (message `VictusFakeEvent`, test build only):
    - the mouse is switched off again;
    - its input does not end the guard, and the wake it caused is answered by turning the
      display off again;
    - a key, then the touchpad, still end the guard;
    - unexplained wakes are still limited to two, then the guard ends with its message;
    - a wake after a device change is not counted;
    - real raw input from Wine's virtual mouse is told apart and ends the guard.
  - **12.0.2, any device and the charger.** The test build also takes stand-in device
    notices (named or not), charger changes and input from a device connected during the
    guard. Checked:
    - wakes after each of these are turned off again, uncounted, and the guard continues:
      a named device connected, then removed, the charger unplugged, input from a new
      device, a replugged mouse;
    - three unexplained wakes: the third is turned off, and a device change reported 2 s
      later cancels the end;
    - three unexplained wakes 6 s apart with nothing to explain them: the guard ends 5 s
      after the third, with its message;
    - the touchpad still ends the guard;
    - a key read just after an answered wake ends the guard and turns the screen on;
    - the guarded mouse unplugged while armed leaves the record (the file is removed),
      plugged in again it is switched off and journaled, unplugged again it leaves, and the
      guard ends without "Recovery pending";
    - a leftover record for a mouse that is not connected clears at startup in about 1 s;
    - a mouse switched back on every second: switched off 30 times, then the guard ends
      ("keeps reconnecting by itself");
    - real raw input from Wine's virtual mouse, present when the guard was armed, still ends
      the guard.
  - **12.0.3, only you end the guard.** Checked with the test build:
    - seven unexplained wakes in a row: each turned off again, the guard continues;
    - a display left on after being turned off: turned off again 2, 4 and 7 s later, and
      "Display off again after 4 attempts" once it reports off;
    - the mouse back on and refusing to be switched off (a stand-in for a driver veto):
      tried 5 times, then left on; its input and the wake it caused do not end the guard,
      the keyboard does;
    - a mouse switched back on every second: switched off 30 times, then left on, and the
      guard continues until the touchpad is used.
  - **12.0.3, Modern Standby path.** The test build takes a stand-in Modern Standby flag,
    and the stand-in power library now keeps battery (DC) values too. Checked:
    - the guard saved 600 s on AC and 300 s on battery to `display-timeout.json`, set both
      to 1 s, and logged the sleep settings;
    - a device woke the display and it stayed on: the timeout was set again at +2, +4 and
      +7 s, and the display was turned off directly at +12 s;
    - the keyboard ended the guard and both values went back to 600 and 300, and the file
      was removed;
    - a display that did not go off by itself was turned off directly 5 s after the timeout
      was set (7 s in the release);
    - after a crash during a guard (1 s left set), the next start wrote back 600 and 300;
    - with the file lost and 1 s left set, the next start reset it to 600 and 300.
  - **12.0.4, screen off without sleep.** A stand-in powercfg.exe reports a game holding a
    display request and keeps overrides in a file. Checked:
    - the guard set the display timeout to 1 s and "Sleep after" and unattended sleep to
      never, saved the old values, and held the keep-awake request in the same second;
    - with the game holding the display, an override for it was set at +3 s, and at +7 s the
      display was not turned off directly;
    - a device woke the display and it stayed on: the timeout was set again, the override
      checked at +4 s, and no attempt turned the display off directly;
    - the keyboard ended the guard: every value went back and the override was removed;
    - after a crash with the override set, the next start removed it and wrote the values
      back, and an override set beforehand by hand (for chrome.exe) was left alone.
  - **12.0.7, what Windows lights shows nothing.** The stand-in power library holds a
    brightness of 80 % on AC and 60 % on battery; the test build can stop its window thread
    for a while (fake event 6). Checked:
    - at the first display-off the brightness went to 0 and the black layer covered the
      screen; a wake kept the layer;
    - Ctrl+Alt+K (F12) removed the layer and put 80 % and 60 % back;
    - killed with the screen dimmed, the next start put every value back;
    - a 0 % brightness beside a 1 s timeout, with no file, was set to 50 %;
    - with the window thread stopped for 9 s, the layer went after 5 s and came back after.
    - In Wine, hiding a window waits 2 s for a window manager Xvfb lacks. With the layer on
      the hooks' thread this held up the shortcut, which is why it got its own thread.
  - **12.0.6, the shortcut always wakes.** The test build takes a fake hotkey event and a
    fake input desktop (C:\fakedev\desktop.txt). Checked:
    - Ctrl and Alt held down before the display went off, then K (F12): the guard ended, and
      the log named Ctrl and Alt as held from before the lock;
    - after every wake the pointer nudge was sent and repeated until the display reported
      on ("Screen on (manual release) after 3 tries");
    - Ctrl+Alt+F9 with the display off, 1 s after it came on, and 1 s after a guard ended:
      no guard started, the screen was woken; 4 s later it started a guard;
    - after the hooks were set again at 30 s, every key was seen once and the shortcut worked;
      a key still held after waking was let go after 10 s;
    - with another desktop holding the keyboard, a wake without input turned the screen off
      again, and a wake right after a software key press ended the guard.
  - **12.0.5, only the shortcut wakes.** Wine under Xvfb never delivers a press of
    Ctrl+Alt+F-keys, not even to RegisterHotKey, so in the test build K stands in for F12.
    Checked:
    - the lock came on with the first display-off, and keys pressed while locked were
      swallowed and ignored, so the guard went on;
    - a click on Wake / restore while locked was swallowed;
    - Ctrl+Alt+K (F12) ended the guard with the screen on, and the releases of Ctrl, Alt and
      K were swallowed after the lock ended;
    - afterwards the hooks were gone, a click started the next guard, and the lock came back
      and the shortcut worked again.
- **Setup under Wine** over a "Go 11.11.3" install that was running, with the 0.1.1
  dashboard installed. Checked:
  - Update;
  - *Close and continue* closed the Go program through its Exit command;
  - the files are byte-identical to the build;
  - the three shortcuts, with `--restore` on Emergency Restore;
  - the Installed apps entry shows 12.0.0;
  - the task XML;
  - the dashboard is removed.

  Uninstall closed the running 12.0.0 the same way. It removed everything listed above,
  kept the data folder, and renamed its own file for removal at restart.
- **Not testable under Wine. Check these on the laptop:**
  - real display-off notifications (Wine sends none, so the guard ends with the
    "display did not turn off" message after about 11 s);
  - Windows Sleep;
  - real USB devices;
  - the real power plan and the Task Scheduler;
  - P/E core detection;
  - NVIDIA and thermal-zone counters.

## Install, update, uninstall (details)

Run `VictusPointerGuardV12_0_7_Setup.exe`. It asks for administrator permission, as 11.x
did. The sign-in task is registered for your account, so use the same account.

- **Start automatically when I sign in** creates the task (highest privileges,
  `--startup`). The program then starts in the notification area.
- **If 11.x or 12.x is running**, setup offers *Close and continue*.
- **If a mouse recovery or a CPU recovery is pending**, setup and the uninstaller refuse,
  as before.

The Start menu folder *Victus Pointer Guard* has the program, **Emergency Restore** and the
uninstaller.

To uninstall, use Installed apps or `Uninstall.exe`. It removes:

- the program;
- the shortcuts;
- the task;
- the Installed apps entry.

Your settings and logs stay. The running uninstaller's own file is removed at the next
restart.

## Putting it on GitHub

Double-click `Upload to GitHub.cmd` in this folder. What the folder holds is what GitHub gets:
after an upload, the repository has exactly these files (except what `.gitignore` leaves
out).

- It needs Git for Windows, and offers to install it with winget if it is missing.
- The repository's address is kept in `tools/github-remote.txt`, and the script asks only
  to confirm it.
- With no address yet:
  - with GitHub CLI (`gh`) installed, the script creates the repository (private unless you
    choose public);
  - without it, the script opens github.com/new: create an empty repository there and paste
    its address.
- It works from any copy of the project. A newly unpacked folder takes over the repository's
  history from GitHub and becomes its next version; files missing from the folder are
  removed from the repository too.
- If GitHub has changes the folder lacks (made on the website, say), the script asks before
  the folder's files replace them. History is kept: nothing is force-pushed.
- On the first upload, sign in to GitHub in the window that opens.
- Build output (target, dist, payload), the generated icons, and any .exe, .zip or .log in
  the folder stay out (see `.gitignore`).
