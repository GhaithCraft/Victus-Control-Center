# Development

## 15.12.1 build and checks

15.12.1 was built on Windows with the `x86_64-pc-windows-gnu` toolchain and Python:
`tools/build-windows.ps1` draws the icon, builds the program, uninstaller and installer, and
puts the results in `dist`. Use a short folder path; a long one can stop cargo with "path not
found".

- `cargo test --locked` runs the portable and Windows tests.
- `cargo run --locked --example tool_close -- <HWiNFO64.exe> <RTSS.exe> <MSIAfterburner.exe>` starts them,
  times how long a window is visible, and closes them. It acts on the real tools.
- `cargo run --locked --example limit_check -- <RTSS.exe>`, as a normal user, sets, lowers and
  restores the limit of a made-up game and checks that the RTSS profile folder is unchanged.
  With an OpenGL test program under RTSS the measured rate followed limits of 20 and 10 FPS and
  went back after the profile was removed.
- The new close rule was run against the real HWiNFO 8.60. Asked one second after its start, it
  ignored the first request three times out of three and closed after the second, in about 5 s.
- A 75-minute game session with the installed 15.2.1 set and restored the 120 FPS limit and closed
  all three tools.
- UI Automation's Select on OMEN's power tiles recolors them without running their command.
  Earlier checks trusted the tile, so their "confirmed" results were wrong. Check a switch in HP's
  own log instead: `HPOMENBG_<date>.log` under the Gaming Hub package's `LocalCache\Local\HPOMEN`
  writes `BroadcastCurrentMode - mode=L5, basicMode=Performance`, or `L2` and `Default` for Balanced.
- 15.4.0 switched to Performance with Manual and back to Balanced with Auto against Gaming Hub
  1101.2612.3.0, each confirmed in that log, in 23 to 28 s. A full-screen window stood in for a game:
  0 of 2598 screen samples changed and it never lost the keyboard.
- Killing the worker while OMEN was starting ended the hidden OMEN and left HP's background program
  running. OMEN then opened normally. With OMEN already open, its window was closed and the switch worked.
- The key press on the Dynamic fan curve box was not run, because the box was already checked.
- The return after a heat cut was tested on simulated sessions only, one with the four spikes of a
  recorded session. The heat a higher cap adds in a real game is not measured yet.
- Automatic OMEN switching and the Afterburner check run on simulated readings and settings files.
  The 78/85 °C start and 83/90 °C stop limits (GPU/CPU), the 4 W and 3% gains and the hitch and
  throttling margins are chosen, not measured. In recorded Red Dead sessions Performance gave 7 to
  10 W and 2 to 6% more clock, and the CPU throttled in two of four sessions against one of ten.
- In six recorded guards on the laptop, Windows locked the session 900 or 901 s after the display went off,
  which is its `DelayLockInterval`. winlogon.exe reads that value from the registry each time. 15.7.2 sets
  it to never during a guard; a guard of more than 15 minutes with it is not checked yet.
- Tried and removed: efficiency mode for OMEN Light Studio's two programs. Eight alternating 18 s phases
  gave 23.1 W package power with it and 24.2 W without, at 34 and 36% CPU use: no clear saving. An
  earlier 9 W difference came from two 15 s rounds with unequal load.
- Keep WhatsApp fast: with 40 busy processes on 20 threads, an 8 ms job took at worst 3080 ms at
  Idle priority in efficiency mode, 116 ms at Normal in efficiency mode, 44 ms at Normal and 8 ms
  at Above normal. `cargo run --locked --example whatsapp_check -- 15` raised the nine processes of
  the real WhatsApp within 0.1 s, held them and put every value back. WhatsApp itself was not timed
  under a real heavy load.
- Stuck graphics card: on 2026-12-28, minutes after a replug, the RTX 4060 (driver 621.47) stayed at 210 MHz
  at up to 100% load, reported 88 to 94 W at 46 °C and kept SwPowerCap set. Ctrl+Win+Shift+B did not
  help, nor did restarting the device or a 14 s sleep. Hibernation did, three times out of three. The
  fault came with 2 of 6 recorded charger changes. The rule is tested on those readings;
  `cargo run --locked --example gpu_check` reads the live card. 15.9.0 found the
  real fault about 25 s after each replug. The hibernation button has not been used on it yet.
- Render cap (2026-12-31, i7-13700H, Blender 5.3.1, other programs busy): Cycles on the CPU used 48 W without a
  cap and 36 W at 3 GHz, with 48 and 41 frames in 7 s. A second capped phase was far slower, at 18 W, for an
  unknown reason. The speed cost on the graphics card was not settled, and no temperatures were read.
- Render on the card: with 1080p Cycles frames, the RTX 4060 often started at 780 MHz and climbed slowly
  (8.6 to 9.3 s a frame), and sometimes ran at 2610 MHz from the start (6.7 s). The Windows process
  priority class (EcoQoS) made no steady difference. The cause is not proven.
- `win/rest.rs` (screen off while away) has its own state, timer and power request. Its rules and request
  are tested. On the test laptop the screen went off after 1 minute and the mouse woke it. Plugging the
  charger while it is off has not been tried.
- 15.11.0 on a real 35 s render set 3000 MHz after 23 s and gave the settings back 7 s after its end: the
  readings were taken as too old and the 20 s had begun during the render. Fixed in 15.11.1.
- 15.11.2 on a real Cycles scene on the card (hidden Blender, 45 s, HWiNFO, other programs running): the cap
  came within 10 s. After it the hottest core stayed at or below 63 C in two runs; without the cap it
  reached 98 C. 11 and 12 frames with it, 10 without.
- The same laptop under headless Chrome test suites, three 14 s windows of a changing load. Mean of the hottest
  core, package power, and the sum of the threads' effective clocks (work done): no cap 84 C, 38 W, 25.5;
  2800 MHz 73 C, 24 W, 25.5; 2600 MHz 66 C, 21 W, 26.0. With every core busy, 3000 MHz stayed at 91 to 98 C.
- 15.12.0 on the same laptop, with 12 hidden busy processes: the limit came 8 s after the load, and the hottest
  core went from 98 C to 52 to 78 C.
- 15.12.1 installed there, with a 30 s load of the same kind: the limit came 7 s after the load at 97 C, the core
  then stayed at 53 to 66 C, and the settings came back 49 s after the load while other programs used 30%.
- Not checked yet: a render of several minutes with 15.12.1, a game session with 15.12.1, a hitch from a switch during play, and the installer.

README and guide screenshots come from the native preview, with sample data:
`cargo run --locked --example preview -- native:PAGE[:ar]:icons out.png 1.25`.
The `icons` option reads the icons of games installed on the PC.

## 15.0.0 verification

Read [the build and acceptance notes](docs/V15-Validation.md). The release process is still
`bash tools/release.sh`. A source-only tree has no prebuilt payload. Generate it with
the release script before checking the setup feature. The new behavior lives in
`src/policy/center`, `src/win/center`, `src/ui/center.rs`, and `src/win/guard_process.rs`.
The ordinary window runs at the invoking user's integrity level. The automatic USB
guard requests separate consent before a suspend cycle. The measurement-only
entry point skips control startup, device changes, hotkeys and recovery.

## 14.0.0 verification

Run `cargo test --locked` for the policy and UI tests. The focused command is
`cargo test --locked --test efficiency`. It exercises interrupted RTSS windows,
changes of focus, thermal recovery, the time and load gates, rollback,
a reversible preset and reconciliation of frame and hitch totals.
`cargo run --locked --example check_history -- <data-folder> farcry5.exe`
reads settings.json and session-reports.json. The preset round trip happens in
memory. No power policy or user files are changed. Old aggregate reports
cannot reconstruct an exact play trace.

The source archive excludes generated payloads. Run `bash tools/release.sh`
to produce the program, uninstaller and installer before checking the setup
target. The executable name ends in V11 for compatibility.
The desktop preview uses example data. Cross-compilation and policy tests
do not exercise the live Windows APIs, hardware or RTSS installation.


How the project is built, tested and published. What the program does is in
[README.md](README.md); what each version changed is in [CHANGELOG.md](CHANGELOG.md).

## Build (reproducible, from Linux)

Toolchain used for 13.2.0 on Linux was Rust 1.97.0 with the official x86_64-pc-windows-gnu
standard library for the same release, cargo-zigbuild 0.24.1 and ziglang 0.17.1.
The earlier 12.8.0 build documented the following toolchain:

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

PAGE is one of overview, guard, games, profile, health, cpu, sensors, system, events.

## Source layout

| Path | Role |
|---|---|
| `src/policy/` | The Go program's decisions, file by file (`power`, `thermal`, `selection`, `guard_health`, `display_guard`, `protected`, `auto_cpu`, `auto_profile`, `adaptive`, `sensors`, `cpu_topology`, `hwinfo_launch`, `builtin_sensors`, `hwinfo_check`), with the Go tests; since 12.1.0 also `setup_check` (the System page's facts and when a change is told) and `session_report` (game session reports), and since 12.2.0 `health` (the Health page: what each cap buys, cooling over time, the battery; since 12.3.0 also what a cut buys at the same GPU power, which the adaptive engine reads, and the alerts after a session) |
| `src/settings.rs`, `src/store.rs` | `settings.json` (same fields), atomic writes, the event log |
| `src/forms.rs` | Option lists, the profile editor, CPU profile texts |
| `src/ui.rs` | The Control Center as drawing commands and click areas (1160 × 720 logical) |
| `src/setup_scene.rs` | The installer's screens (640 × 400 logical) |
| `src/draw.rs` | Drawing commands shared by both, and the icon |
| `src/win/` | Windows only, all `unsafe` lives here |
| `src/win/app.rs` | Program state and the guard orchestration (`ui.go`) |
| `src/policy/game_tools.rs`, `src/win/game_tools.rs` | Companion session policy, Windows discovery, process ownership and close requests |
| `src/policy/tray_start.rs`, `src/win/tray_start.rs` | Startup window eligibility, native minimize, taskbar fallback and explicit restore |
| `src/win/auto.rs` | Auto CPU, sessions, adaptive engine, CPU profiles, HWiNFO, Check sensors |
| `src/win/device.rs` | USB mice, the recovery journal and the recovery worker (`device.go`) |
| `src/win/power.rs`, `hwinfo.rs`, `builtin.rs` | Power settings, HWiNFO access and start, performance counters and NVML |
| `src/win/setup_check.rs` | The setup check's readings (display, NVML, registry), its thread, timer and notification |
| `src/win/battery.rs` | The battery: charge and power status, capacity, temperature (System page and game sessions) |
| `src/win/window.rs`, `gdip.rs`, `entry.rs` | The window, tray, notifications and drawing; start-up (`main`) |
| `src/win/install.rs`, `wizard.rs`, `src/bin/` | Setup and uninstaller (feature `setup`) |
| `examples/preview.rs` | Renders every page and installer screen to PNG on any OS; writes the `.ico` |
| `examples/fake_hwinfo.rs` | Test tool: publishes a synthetic HWiNFO shared memory |
| `PORT-PLAN.md` | The port's decisions and the inventory of the Go files |

## Tests

### 13.3.0

Run `cargo test --locked` for the policy and synthetic thermal images.
The Windows worker reads HP UI Automation and the verified window's dark
thermal layout. It rejects contradictory readings. A fan action needs two
matching readings at least 400 ms apart and a fresh target check. Only
Manual, a confirmed Off to On transition and Auto are supported. The
16-second thermal step follows the power check. A pending recovery record
survives unconfirmed Auto. An idle Check reads power only.

On an HP laptop with OMEN installed, test on AC from Balanced and Auto.
Keep the keyboard and mouse idle while testing. Check the two event lines
`OMEN: Performance + Manual + Dynamic fan curve confirmed twice.` and
`OMEN: Balanced + Auto confirmed twice.` Repeat with the saved curve
enabled and disabled. Verify that points and Reference Temp stay the same.
Test two overlapping games, disconnecting AC, interrupted setup, an obscured
panel and an exit while Manual is selected. Verify the recovery marker and
the retry after a failed restore. A screenshot replay checks recognition only.
A physical HP device is still needed for live validation.

### 13.2.2

The OMEN worker now maps the saved OMENVisibleTap flag to normal foreground
mouse input. An enabled worker prefers a verified click. A per-step attempt
budget allows a background action if navigation does not advance. The
existing no-input path remains for Check and opt-out. The worker logs mode
observations separately from the submitted mouse actions. The two distinct
mouse result codes are only returned after the requested state is confirmed.

On Windows, test from Home, from Performance Control and with OMEN closed.
Cover the target, move the mouse and interrupt a startup by closing the game.
Confirm a blocked target never receives a desktop click. Test unplug and
return to Balanced. Check overlay behavior on a scaled or secondary display.

Afterburner starts minimized. A startup exit and its status are saved by the
original handle owner for the next complete scan, even if the tray monitor
noticed it first. An early exit can schedule one shell retry. A process seen
by name alone suppresses that retry and is never adopted. Verify normal exit,
an early process exit and a pre-existing user process in Windows.

### 13.2.1

`HubDeadline` uses elapsed monotonic time. First read must occur before
40 seconds. The loop deadline then becomes the later of 25 seconds from
startup or 15 seconds from that first read. Losing a mode or changing
windows never restarts the deadline. The worker watchdog and parent
timeouts are 62 and 64 seconds respectively. The worker still requires
two consistent observations before sending a command and two to confirm it.

The slow-start test simulates the first usable selection at 24.90 seconds and
the second one at 25.45 seconds in each direction. Additional tests check the
hard cutoff, transient reads and the fast path. For a hardware test, start a
listed game on AC with OMEN closed. Check for Performance confirmation, then
close the game and check for Balanced. Repeat with the game closed during
startup to check cancellation.

### 13.2.0

The display layer in `src/arabic.rs` applies the embedded UTF-8 catalog in
`src/arabic.txt` after constructing the scene. The mirrored rectangles also
drive hit testing, list scrolling and placement of the native edit control.
The Windows GDI+ renderer handles Arabic shaping and embedded Latin labels.
The sample rendering in the README is a layout preview with simulated data.

`src/win/language.rs` saves `ar` or `en` in
`%LOCALAPPDATA%\VictusPointerGuardV11\ui-language.txt`. The default is Arabic
regardless of the operating system language. Only display text goes through
the translator. Keep process names, diagnostic events, reports, dropdown
indices, power policy and external application integration independent of it.

Run `cargo test --locked` for catalog coverage, mirrored hit tests on all
twelve pages, the setup screens, names, diagnostic messages, language defaults
and saved 120 FPS profiles. After building the release, run
`cargo check --locked --target x86_64-pc-windows-gnu --all-targets --features setup`.
On Windows, check both language switches and startup after a restart, the tray
menu and a long executable name. Verify that the game selection and its FPS
setting survive language changes. Windows rendering and a live install need
a Windows host.

### 13.1.1

The cross-platform Probe in `src/policy/omen.rs` waits for two consecutive
readings of the current selection before sending a request and two after the
requested mode is observed. A missing observation breaks the streak. A
visual-only first reading grants the provider 2.6 seconds to publish its
controls. A new verified HP frame can replace a startup window before a
dispatch. All observations and navigation state are reset when it changes.

Try Invoke or Select on the fresh mode row before a package-scoped mouse
message. Dispatched UI Automation actions are bounded to two distinct
patterns per worker. If the image and provider conflict, wait for them to
agree. If the target was briefly observed and reverted, stop retrying.
A successful transport call alone cannot pass the test.

`OMENVisibleTap` defaults to false. It allows a last-resort Windows touch
contact after the app-local routes fail. This is desktop input. Check the
HP window, input state, foreground, hit window and a fresh matching tile
layout before the contact. Cancel on a change of focus during the contact.
Windows may refuse the focus request. No hotkeys or cursor warping are used.
The app never confirms dialogs. A manual check cannot dispatch this tap.

Run `cargo test --locked --test omen` for the delayed provider, failed message,
reverted selection, opt-in, restore wording, both 120 FPS profiles and
previous scheduling tests. On the laptop, perform a cold-start test and a
second test with Performance Control already open, starting in Balanced.
Verify both confirmations in Events. Test the optional foreground path
separately with the HP app visible. The Windows binaries were cross-built.
Simulated readings and screenshot recognition cannot establish device behavior.

### 13.1.0

The shared five-second game scan feeds the separate state machine in
`src/policy/omen.rs`. A failed scan cannot prove that a game has closed.
`OMENWithGames` defaults to false. The worker runs only on transitions and
on explicit checks, with an upper bound of 32 seconds. It verifies the
Windows package of the target process, including UWP child windows. The COM
client in `src/win/omen/automation.rs` uses UI Automation selection, invocation,
toggle, expansion and legacy default-action patterns. All vtable indices include
IUnknown. Compare them with the Windows SDK uiautomationclient.h before changes.

The fallback in `src/policy/omen_tiles.rs` checks the highlighted border, three
icons, labels of distinct lengths, contrast and spacing in an in-memory copy of
the verified window. A window message is scoped only to the identified package.
No desktop capture is stored. Readback is required twice. A crash-safe marker
`omen-return-balanced.pending` lives beside settings and contains no executable
arguments. If the application exits unexpectedly before verification, the next
run reconciles that marker against the list of running games. A Windows shutdown
is never held up to launch the vendor application.

Run `cargo test --locked` for the schedule, UI actions, layout, compatibility
and frame counter tests. Build using the command above. Run a target laptop
test on AC starting with Balanced, then check cold launch, an already minimized
hub, overlapping games, unplugging, disabling the switch and recovery. Verify
the selected tile in the HP app and the two readbacks in Events. No live
HP laptop was available for the cross-build. Do not infer live compatibility
from the simulated UI tests.

### 13.0.0

Run `cargo test --locked`. The suite covers the original policies, CPU guard,
new settings, display bounds, adaptive decisions, per-cap waits, VRAM, RTSS
frame rings and limiter transactions. The limiter tests use a simulated SDK.
Use `cargo check --locked --target x86_64-pc-windows-gnu --all-targets --features setup`
after the release script builds the embedded payloads.

On a Windows test laptop, check Measure only first. Record the existing profile
limit and confirm the rate source and exact game. Close the game, wait through
the configured delay, then repeat in RTSS per game. Compare the active profile
and the restored value, including a fractional or stricter limit. Check a
pre-existing RTSS instance, a new profile, recovery after interruption and a
manual edit during a session. Check the frame count and coverage on a title
that publishes the RTSS time ring. Repeat with frame statistics disabled. Only
the window statistic should remain when the raw stream is absent. Verify tray
restoration, battery transitions and a game switch. These live checks remain
outstanding on the target hardware.

The SDK layouts and entry points are external interfaces. Reference material
includes [RTSSSharedMemory.h](https://github.com/jaxFF/RTSSTweaks/blob/master/thirdparty/rtss-sdk/Include/RTSSSharedMemory.h),
[the SDK profile interface](https://github.com/xanderfrangos/rtss-cli/blob/main/RTSSInterface.cpp)
and [fractional limiter examples](https://gist.github.com/MoreOrLessSoftware/7ab6eb4881059070b23a68fc58ca9dc2).
No vendor DLL is shipped.

### 12.10.1

The portable suite includes 164 library tests and 25 integration tests. Run
`cargo test --locked`. Eight tray startup cases cover the three tools, delayed panels,
manual restores, a tray click during startup, skinned windows, prompts, process
identity, timeouts and a taskbar fallback.

Both CreateProcessW and ShellExecuteExW request SW_HIDE. A temporary out-of-context
WinEvent subscription for the returned process observes top-level visibility changes.
A bounded timer covers early and missed events. Victus verifies the original live
handle and window PID before issuing a minimize or hide. The user can end the watch
early with a Show command from the tray menu. The watch expires after 30 seconds (12 before 15.2.0).

Native checks outstanding on Windows include a clean start of each helper, a
delayed sensor panel, a first-run prompt, an independent open instance and a tray
restore before and after the watch ends. Confirm both the native tray icons and
Victus shortcuts keep working, and verify game exit after the configured delay.
Windows-target compilation and the simulated suite do not run those vendor UIs.

### 12.10.0

Run `cargo test --locked` for 164 library tests and 17 integration tests. The nine
game tool tests exercise 512 configurations of enabled, pre-existing and installed
tools, consecutive and overlapping games, restarting the delay on failed scans,
ownership loss, retry, disabled Auto CPU, hidden-window close policy and UI targets.

The normal game timer gathers game and companion process names in one snapshot.
Hardware access stays in the original sensor path. Each launched process has a
retained handle. Shutdown uses an on-demand timer and waits for MSI before RTSS.
The hidden-window fallback requires opt-in, an original live handle, a completed
grace period, at least one window and no visible window. It excludes HWiNFO.

Windows verification still needed on the target laptop. With startup in the
helpers disabled, start two listed games back to back, verify just one managed
instance per helper and close both. Check the delay and the Events page. Repeat
with RTSS already running, one missing installation and Auto CPU off. Check a
manual exit from the tray and a HWiNFO test outside a game. Confirm a visible
prompt stays safe even with the hidden fallback enabled. The portable simulations
do not exercise the vendor programs' own Windows message handlers.

### 12.9.0

12.9.0 has 163 library tests and 8 integration tests. Run cargo test --locked. The
additional tests exercise dual-GPU sensor selection, current and original PresentMon
names, exact attribution, process changes, stale RTSS data, invalid mappings, tick
rollover, high-load filtering and sample pairing. To check the installer targets,
build the release first and then run cargo check --locked --target x86_64-pc-windows-gnu
--features setup --all-targets.

The RTSS reader implements the v2 header and the first 280 bytes of the app descriptor
described in RTSSSharedMemory.h in the RTSS SDK. It checks the signature, offsets and
stride, rejects a changed header or entry, and uses the measured interval and frame
count. The app only opens an existing mapping with FILE_MAP_READ and closes it after
the poll. No RTSS binary is distributed. HWiNFO is still required for GPU telemetry.

Manual Windows verification for 12.9.0 is outstanding. Check a listed game with
HWiNFO sharing enabled. Compare the GPU tile with the discrete adapter's current
readings. Exercise PresentMon on the game, a different process with RTSS closed,
and the same mismatch with RTSS tracking the game. Verify the source on Overview,
the corresponding report counts, then the Health rows after the game exits.

### Earlier releases

- **`cargo test`: 160 tests on any OS in 12.8.0.** All 88 test functions of the Go program pass in
  Rust, with the same tables (since 12.4.0, one of them pins the cut between 1.5 and 5 °C
  above the target after a minute instead of at once). The closed-loop simulations of the adaptive engine use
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
  - **12.6.0, every burst counts, and the safe cap.** `fake_hwinfo` replayed 77 °C with the
    GPU at 85 W and a 12-second burst (92 to 96 °C, throttled) every five minutes, with the
    user's real session reports (five Red Dead Redemption 2 sessions, the last two with
    per-cap throttling) and a 3.4 GHz profile. Checked:
    - at the session start the log gave the measure compared within each session (0.08 °C
      per 100 MHz, within 0.20, 4 sessions: "kept"), then the safe cap ("throttled in 9 of
      577 readings at 3.3 GHz and above, and in 0 of 678 at 3.2 GHz (0.09% likely by
      chance): the session starts at 3.2 GHz");
    - the first decision, 10 s in: "3400 -> 3200 MHz (learned)"; the Sensors page's status
      "learned from earlier sessions: up to 3.2 GHz until ..." (an hour on);
    - the first burst, at 3.2 GHz: "short burst at 3.2 GHz (95 C, 3 min average 78.3 C): the
      limit goes down to 3.1 GHz until ..., 15 min without another"; the second, at 3.1:
      "another short burst ... the limit stays at 3.1 GHz, as low as it goes", 30 min;
    - that cut landed on the 2.8 GHz minimum with throttling at 15 %, and no notice came
      (12.5.x told "CPU still throttling at the minimum cap" at once); the cap left it 70 s
      later;
    - the summary: "started at 3.2 GHz, the highest cap that did not throttle in earlier
      sessions: a limit held the speed in 98% of the session (lowest 3.1 GHz), short
      bursts 2";
    - the Health card: "3.3 GHz and above throttled in 9 of 577 readings, 3.2 GHz in none of
      678: sessions start there", inside the card; the Game profile page's new line fits.
    - With the demo sessions (cuts cool) the log said "Cuts as usual" and no safe cap.
  - **12.7.0, throttling, not the GPU's heat.** `fake_hwinfo` replayed hot scenes: a minute
    of menu (62 °C, the GPU at 15 W), then 84 °C (±0.6) with the GPU at 87 W, a burst at
    7 minutes (92 °C, then 95 °C throttled, then 90 °C), and a 5-minute pause at 12 minutes
    (58 °C, the GPU at 9 W). With the user's seven real Red Dead Redemption 2 reports and a
    3.4 GHz profile, checked:
    - at the session start the log gave the measure "compared within each session's play"
      (0.07 °C per 100 MHz, within 0.20, 3502 readings in 5 sessions: kept) and the safe
      cap from play ("throttled in 12 of 1083 readings at 3.2 GHz and above, and in 0 of
      781 at 3.1 GHz and below (0.14% likely by chance): the session starts at 3.1 GHz");
      then "3400 -> 3100 MHz (learned)";
    - six minutes at 84 °C, no cut; the Sensors page's status "cap held: the GPU's heat
      holds the CPU at 84 °C, and a lower cap would not cool it (CPU 20 W, GPU 87 W)";
    - the burst took the 20-second average to 86 to 88 °C, over the 85 °C ceiling: 100 MHz
      every 10 s while it stayed there, to the 2.8 GHz minimum, the first counted as a
      burst ("the limit goes down to 3.0 GHz until about 11:28, 15 min of play without
      another"); back under the ceiling, 100 MHz a minute up to the limit;
    - in the pause the limit's time moved from 11:28 to 11:30;
    - the pause also showed a 100 MHz comfort cut with the CPU at 58 °C (the three-minute
      average still 80 °C), given back 35 s later. The user's log had one at 11:23:42. This
      version leaves it out: in a second replay (4 minutes at 84 °C, then 2 minutes of
      pause), the cap stayed at 3.1 GHz through the pause;
    - the summary: "the GPU's heat held the 20 s average 5 to 7 C above the target in 44% of
      the session, and the cap stayed: a lower one would not cool it"; the report has
      `ByCapPlay` (3.1 GHz: 73 of its 81 readings in play; 3.4 GHz, the menu: none);
    - the Health card's new text fits; the Game profile page's new line fits.
  - **12.8.0, a game not in the library.** Wine has no GPU engine counters: in the test
    build `C:\fakedev\gpu3d.txt` gives every process one 3D use (85 %). `cover.exe 150`
    filled the screen. Checked:
    - a minute later the log said "Possible game: cover.exe filled the screen with the GPU's
      3D engine busy (85% now) for a minute, and it is not in your game library. Nothing was
      changed"; settings.json gained `"SuggestedGames": ["cover.exe"]`;
    - the Games page: "cover.exe" in the box, and "if it is a game, its name is in the box
      above; press Add name"; Add name listed it (7 games) and the note went back to "No
      settings changed".
  - **12.7.1, play on the GPU's average, probe waits.** The user's nine reports, the last
    given a probe of 3.2 GHz that brought a burst; `fake_hwinfo` replayed 82 °C with the GPU
    at 87 W and, at 2 minutes, two throttled readings at 95 °C with the GPU at 8 W. Checked:
    - the session start said "3.2 GHz is tried after 2 hours of play without a short burst
      (its last try brought one)";
    - the report's `ByCapPlay` kept the throttled reading (3.1 GHz: 19 readings, 1
      throttled), as `ByCap`; no `Probe` (no try in a 3-minute session).
  - **12.5.2, a lock while the screen is off.** `fakeevent` 102 sends WM_WTSSESSION_CHANGE,
    and `fakeevent seq` posts several events from one process (each new Wine process brings
    input with it, which the lock-screen check counts). With the fake input desktop
    (C:\fakedev\desktop.txt) set to Winlogon after the lock, checked:
    - a lock kept the guard: "Session locked while the screen is off ... the guard continues";
    - the lock screen lighting with no input in 5 s was turned off again, and lighting again
      3 s later ended the guard ("display on twice at the lock screen");
    - a key just before the lock screen lit ended the guard at once;
    - an unlock ended it ("Restoring mouse: session unlocked");
    - with the keyboard's desktop unreadable when the guard began, a lock ended the guard as
      before ("session locked").
  - **12.5.1, the notification-area icon.** A test hook (fake event 7) removes the icon and
    keeps the taskbar from taking one for 8 s, as at an early sign-in; `fakeevent` 100 sends
    the close button's WM_CLOSE and 101 the taskbar's "TaskbarCreated". Checked: a close
    hides the window (no taskbar button); with the icon missing, a close leaves the window
    minimized on the taskbar, and three tries later (every 3 s) the icon is in and the window
    hidden; "TaskbarCreated" while the taskbar takes nothing does the same. Wine has no
    integrity levels, so `ChangeWindowMessageFilterEx` (an administrator's window lets the
    taskbar's message in) was not tested there; the tries cover it either way.
  - **12.5.0, short bursts.** `fake_hwinfo` replayed 77 °C with the GPU at 85 W and a
    12-second burst (92 to 96 °C, throttled) every five minutes, with the user's real session
    reports (three Red Dead Redemption 2 sessions; a 3.4 GHz profile). Checked:
    - with 12.4.0's rule for the measure ("surely" under a quarter of a degree) the session
      cut as usual: the first burst took 3.4 GHz to 3.1, 10 s later to 2.9 on the fading
      throttling share, and it stayed there;
    - with 12.5.0 the measure was kept ("kept from earlier sessions") and the hold held. The
      burst cut 300 MHz once, the hold gave speed back to 3.3 GHz and stopped there for
      15 minutes; the second burst, at 3.3, cut again and lowered the limit to 3.2 GHz for
      30 minutes. The Sensors page's status showed "after a short burst: up to 3.3 GHz until
      ...", the summary "short bursts 2 ... in 77% of the session (lowest limit 3.2 GHz)", and
      the report's by-cap part "max 96 C throttled 2" at 3.4 and 3.3 GHz, "max 78 C" below;
    - HWiNFO starting: the session began without HWiNFO, then a copy ran without sharing for
      90 s. For its first minute the log said "HWiNFO is starting" and no notice came; then
      the Shared Memory advice and the notice. The summary counted only the readings without
      HWiNFO or without sharing.
  - **12.4.0, comfort and safety.** `fake_hwinfo` replayed a 90-second battle every four
    minutes (about 81 °C, against 75 °C between them; a 78 °C target), with the demo
    sessions, where cuts cool, so nothing was held. The same seven minutes:
    - 12.3.0: seven changes, down to the 2.8 GHz minimum within 40 s of the first battle;
      a mean cap of 3.06 GHz, 32 % of the time at the minimum;
    - 12.4.0: one change, a safety cut when a peak brought the 20-second average to 83.5 °C;
      the battles kept 3.4 GHz (the three-minute average stayed under 79.5 °C), a mean cap
      of 3.40 GHz. The log line shows both averages.
  - **12.3.1, nothing asked of the NVIDIA driver during play.** The stand-in `nvml.dll` logs
    each call with its time (`C:\fakedev\nvml-calls.log`), and `fake_hwinfo` publishes the
    GPU's limits and video memory from four more CSV columns. The same two-minute session:
    - 12.3.0: 13 calls (open, then the limit reasons and the memory every 30 s, close);
    - 12.3.1: none, and the report still had "GPU held by power 75 %, heat 0 %" and "video
      memory peak 7.2 of 8.0 GB" from HWiNFO's readings.
  - **12.3.0, what a cut buys.** The test install was given the user's real session reports
    (two Red Dead Redemption 2 sessions) and `fake_hwinfo` replayed heavy scenes: the CPU near
    80 °C at 20 W, the GPU at 85 W, its PresentMon group following `dwm.exe` at 144 FPS.
    Checked:
    - at the session start the log gave the measure (0.10 °C per 100 MHz, within 0.14; the
      GPU 81 % of the power) and the hold; the cap then stayed at 3.4 GHz for the whole
      session, "cap held in 90 % of the session";
    - from the minimum cap the hold gave the speed back, 100 MHz a minute; throttling in
      about one reading in ten paused it ("hold paused, cutting as usual: throttling in
      11 % of readings");
    - the report kept `FpsFollowed: dwm.exe`, and the log said "FPS not measured (HWiNFO's
      PresentMon followed dwm.exe)";
    - a session with throttling in 9 % of readings ended with "Health alert after rdr2.exe:
      The CPU throttled in 9 % of readings." and `health-alerts.json`; the next session
      without it was quiet;
    - with `cover.exe` in front and no game, the first automatic setup check waited ("Test:
      setup check waits (busy)").
    - The whole path is also a closed-loop test (`simulation_cuts_that_buy_little`): sessions
      run as before give the per-cap readings, `health::cuts_buy` measures them, and the
      engine holds where it found little.
  - **12.2.1, lighter while you play.** A stand-in full-screen game window (`cover.exe`, built
    apart from the project) and test-build log lines. Checked:
    - with the window over the Control Center, the live view rested within 2 s, and came
      back when the game window closed;
    - in a game session the GPU's strain and the battery were read every 30 s (the report's
      busy readings were about a sixth of its readings), and the report logged the
      program's own share of the CPU, which the System page then showed.
  - **12.2.0, the Health page.** Two more stand-ins: an `nvml.dll` (built apart from the
    project) that reports an RTX 4060 Laptop GPU with driver 591.44, Resizable BAR, PCIe Gen4
    x8, 6.0 to 6.9 GB of its 8 GB in use and clock event reasons (power limit, sometimes
    heat); and `C:\fakedev\battery.txt` for the battery. `fake_hwinfo` publishes a hot spot
    from a twelfth CSV column. Checked:
    - the System page read the NVIDIA rows through the real NVML code: 591.44, Resizable BAR
      on (8 GB), Gen4 x8 (Gen1 now);
    - a session that ran hot, then warm, then cool: the adaptive engine went down to the
      minimum and back up, and the report kept the readings at each cap, the GPU's limits
      (power and heat shares), its memory peak, its hot spot, the start temperature and the
      battery (full, plugged in, 41.5 °C, 74.6 Wh);
    - the Health page showed the session, the table of caps with its conclusion, the cooling
      card collecting, and the battery card;
    - the 12.1.0 reports in the file still read.
  - **12.1.0, the System page and session reports.** In the test build,
    `C:\fakedev\setup.txt` stands in for the NVIDIA driver and the battery (one fact per
    line: `key|shown|compared`), and `fake_hwinfo` publishes "GPU Power" from an eleventh
    CSV column. Checked:
    - under Wine the page read what Wine has (resolution, scaling, adapter, Game Mode, GPU
      scheduling, TRIM, page file, power plan) and showed Unknown for the rest;
    - Save as my setup wrote `setup-baseline.json`;
    - Game Mode turned off in the registry: Check now showed the row as Changed, with the
      saved value, and logged nothing; the automatic second look 2 min later logged the
      change once and showed the notification and the dot by System; turned back on, the
      next check logged "everything is as you saved it again";
    - Game Mode off, seen once; a game session started 10 s later: the second look waited
      while the game ran, the session ended with its report, and the check 5 min later told
      the change;
    - the session report: 20 readings over 2 minutes (CPU mean 77.5 °C, GPU 72.0 °C and
      107.5 W, FPS 92.2, GPU-bound, comfortable) in the log and on the Games page;
    - a change already told was not told again after a restart.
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
  - NVIDIA and thermal-zone counters;
  - the System page's NVIDIA facts (driver, Resizable BAR, PCIe link), refresh rate, memory
    compression and battery, which Wine does not have.

## Install, update, uninstall (details)

Run `VictusPointerGuardV15_0_0_Setup.exe`. It asks for administrator permission, as 11.x
did. The sign-in task is registered for your account, so use the same account.

- **Start automatically when I sign in** creates the task (user privileges,
  `--startup`). The program then starts in the notification area.
- **If 11.x or 12.x is running**, setup offers *Close and continue*.
- **If a mouse recovery or a CPU recovery is pending**, setup and the uninstaller refuse,
  as before.

The Start menu folder *Victus Pointer Guard* has the main program, **Victus Monitor**, **Victus Safe Mode**, **Emergency Restore** and the uninstaller.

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
