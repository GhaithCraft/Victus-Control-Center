# Victus Control Center

**Turn the screen off while your laptop keeps working, and let nothing but you turn it back
on. Run your games at the CPU speed and temperature you choose.**

A Windows app made for the HP Victus 16, written in Rust. It installs as *Victus Pointer
Guard*.

![Version 12.10.0](https://img.shields.io/badge/version-12.10.0-38bdf8)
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

The app was designed for this configuration. It began as the screen-off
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

In-game GPU readings require HWiNFO shared memory. The standalone sensor check can
also query an NVIDIA GPU outside the session polling loop. On the System page, the GPU's rows (driver, Resizable BAR, PCIe
link) need an NVIDIA GPU; with others they show Unknown. So do the Health page's GPU limits and
video memory.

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
  - **Windows locking the PC while you are away does not end the guard (new in 12.5.2).**
    The mouse stays off and the screen dark; a key or the touchpad on the lock screen ends
    the guard, and so does the lock screen lighting up twice within two minutes.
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
  - A program not in the list that fills the screen with the GPU busy for a minute is named
    once, its name ready in the box to add (new in 12.8.0); nothing is applied until you do.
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
- **A report for every session** (new in 12.1.0). When a game closes, the app sums up how
  it went:
  - CPU and GPU temperature, as an average and the 95th percentile;
  - CPU and GPU power, FPS, and FPS per watt;
  - whether the GPU or a frame cap set the pace;
  - a verdict: *comfortable* when, for 95 % of the session, the CPU stayed at or below
    80 °C and the GPU at or below 75 °C.

  The Games page shows the selected game's last session, and the Health page all of them.
  HWiNFO supplies the GPU data. A calibrated Windows sensor can supply CPU temperature
  in adaptive sessions. Game FPS comes from PresentMon in HWiNFO or from
  RivaTuner Statistics Server (RTSS) when it is monitoring the game.

![The Games page](docs/images/games.png)

### Adaptive thermal engine (opt-in)

- It keeps the CPU near a target temperature, from 75 to 88 °C. It moves the frequency cap
  between a minimum (2.6 to 3.5 GHz) and the profile's cap.
- **It holds the target on a three-minute average (new in 12.4.0)**, so a battle of a minute
  or two keeps its speed. Heat that stays is brought down, 100 MHz at a time. Five degrees
  above the target, sustained throttling or a heat spike still cut at once.
- It gives speed back when there is room.
- **It remembers short bursts (new in 12.5.0).** When the CPU jumps for a few seconds in a
  game where cuts buy little, speed comes back only to 100 MHz below where it happened, for
  15 minutes of play or more, at most 500 MHz below the profile's cap (300 before 12.7.0). A
  lower cap hardly changes the average in a game where the GPU makes the heat, but it lowers
  how high those bursts peak. Since 12.6.0 every burst counts, also one that comes soon after
  another or over a warm three-minute average.
- **It starts each game at its safe cap (new in 12.6.0).** From your earlier sessions of a
  game, the engine finds the highest cap where the CPU did not throttle while the caps above
  it did, by more than chance. Since 12.7.0 it learns only from play (the GPU busy), not
  from a paused game. The session starts there (at most 500 MHz below the profile's cap),
  tries 100 MHz more after an hour of play without a burst, and comes back after one. Since
  12.7.1 each try that brought a burst doubles the wait for the next, up to four hours. Your
  profile's cap stays as you set it.
- **It holds where a cut buys little (new in 12.3.0).** In some games the GPU makes most of
  the heat, and the shared cooling brings it to the CPU: a lower CPU cap then barely cools
  it. From your earlier sessions of a game, the engine measures what 100 MHz bought at the
  same GPU power. Where that was under a quarter of a degree, the cap holds while the GPU
  makes most of the heat, and the speed stays. It still cuts 5 °C above the target, with
  throttling, or on a heat spike.
- **It answers throttling, not the GPU's heat (new in 12.7.0).** Where cuts buy little and
  a safe cap or a burst's limit is in force, the GPU's heat between 5 and 7 °C above the
  target (83 to 85 °C with a 78 °C target) no longer cuts: a lower cap would not cool it. A
  throttled reading there cuts 100 MHz and keeps the speed lower; 7 °C above the target and
  a heat spike still cut at once.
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

- **Overview**, from HWiNFO while the window is in view:
  - CPU temperature, as a 20-second average and a 5-minute chart;
  - CPU package power;
  - GPU temperature, load, core clock, core voltage and power;
  - game FPS and its source, or the reason a reading was ignored;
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

### Health: what your games cost the laptop (new in 12.2.0)

Comfort and performance pull against each other. The Health page measures, game by game,
where the balance lies, from your own sessions:

- **What each cap buys.** A table of the frequency caps the game ran at, with its frames,
  CPU power and temperature at each. It measures what 100 MHz of cap bought, compared within
  each session at the same GPU power, and how much of the heat the GPU made. Where a cap
  kept the CPU from throttling and the caps above it did not, it says so: sessions start
  there. Where the game's FPS were measured,
  it finds the lowest cap that kept the frames. When the free HWiNFO followed another
  program's frames, it says which.
- **The GPU's strain.** Why the GPU held its clocks: its power limit (normal at full load)
  or heat. Also how full its video memory got, and its hot spot temperature.
- **Cooling over the months.** How many degrees each watt of the CPU and GPU adds (they
  share the cooling), compared with your first sessions of the game. If the laptop warms more for the same work, the cooling needs care:
  dust in the fans or drying thermal paste. You see it early, before you feel it.
- **The battery while playing.** Its charge, how often it sits full while plugged in, its
  temperature where the battery reports it, and its capacity over the months.

After a session, what is worth a look also comes as a notification without sound, once until
it clears: the cooling warming per watt, the GPU slowing from heat, nearly full video memory,
a wide hot spot gap, or CPU throttling. Never during a game.

The page suggests and never applies. A profile's cap is changed only by you, in Game
profile; the adaptive engine moves below it.

![The Health page](docs/images/health.png)

### System: your setup, checked (new in 12.1.0)

Windows updates and driver installs can quietly switch a setting back: the screen to 60 Hz,
the laptop to Hybrid graphics, Game Mode off. The System page tells you when that happens.

- It reads 15 facts:
  - **the screen:** resolution, refresh rate, scaling, and which GPU drives it;
  - **the GPU:** NVIDIA driver version, Resizable BAR, and the PCIe link;
  - **Windows:** hardware-accelerated GPU scheduling, Game Mode, optimizations for windowed
    games, memory compression, the page file, TRIM for the SSD, and the power plan;
  - **the battery:** its wear, for information.
- **Save as my setup** keeps them as they are now, once everything is as you like it.
- The app checks them a minute after it starts, every 6 hours, and when you open the page.
  The automatic checks wait while a game, a full-screen or borderless window, or the Sleep
  guard runs.
- **When something changed, you hear about it once.** The change must still be there two
  minutes later. Then a notification comes, the row shows what you had saved, and a dot
  marks System in the menu.
- **Nothing is changed back:** you decide. If you made the change yourself, save your setup
  again.
- **This program:** its own CPU and memory use, as Windows measures it, and its share of the
  CPU during your last game session.

![The System page](docs/images/system.png)

### Everyday use

- It can start with Windows, in the notification area. The tray menu has Open, Turn display
  off, Wake / restore and Exit.
- Closing the window keeps the app running in the notification area, next to the clock
  (Windows 11 may keep the icon under the ^ arrow). **Exit** in the icon's menu quits.
- The **Events** page shows everything the app did (`events.log`).
- The installer updates in place, and closes a running copy for you. Uninstalling keeps
  your settings and logs.

## Game tools in 12.10.0

Keep Victus in the notification area. The window's close button hides it. **Exit
completely** stops detection. To make detection automatic after sign-in, enable startup
for Victus at installation and switch off independent startup in each helper.

1. Keep your own installations of HWiNFO, MSI Afterburner and RTSS. None of these
   programs is bundled or downloaded. For temperature readings, set HWiNFO to
   **Sensors-only**, enable **Shared Memory Support** and skip its welcome screen.
2. Open **Sensors → Game tools**. **With games** starts HWiNFO on new installations.
   Upgrades keep the existing HWiNFO mode and chosen path. Both GPU switches default
   to on. Use **Choose HWiNFO** for a portable copy. Victus looks up the GPU tools in
   Windows machine installation records and the standard Program Files folders.
3. Confirm the game's actual executable is listed in **Games**. Victus checks at
   startup and about every five seconds, including with Auto CPU off, on battery or
   outside the Balanced plan. CPU control and session reporting retain their own
   requirements. The game tools work for both fixed and adaptive profiles.
4. **Ready** means the executable was found. **Managed** means Victus started the
   process. **Already open** means it was running independently and will stay open.
   **Rescan tools** repeats discovery and can retry a missing tool during a game.
   Details of a failed launch or shutdown are in **Events**. An application can
   display a prompt even when Victus requests a minimized start.
5. The first listed game starts one shared session. When the last game exits, the
   delay from that first game's profile starts. Launching another game during the
   delay cancels the countdown. An unreadable process list restarts the wait.
   A manually closed tool stays closed for the rest of the session.
6. Victus requests a normal close from processes it started. **Still open** means a
   program did not exit. If MSI or RTSS keeps hiding in the tray, an optional switch
   can end a managed process that remains hidden for four seconds after the request.
   This is off by default. Unsaved changes can be lost. HWiNFO only gets a normal
   close request. If Victus crashes, earlier processes are treated as already open.

Victus never selects, changes or restores an Afterburner profile. Afterburner may
apply its own saved settings. Exiting it does not guarantee a GPU reset. The RTSS
integration reads matching FPS samples. It does not change overlay or limiter settings.

## GPU measurements introduced in 12.9.0

### Checking a GPU tuning session

1. Enable **Shared Memory Support** in HWiNFO and keep **Auto** on with the game in
   **Games**. The existing **With games** option can launch HWiNFO.
2. Open **Overview** to see the RTX 4060 clock in MHz, core voltage in mV and GPU power
   in watts. **Game FPS** accepts a PresentMon reading only for the active game's exact
   executable name. If it follows another process such as dwm.exe, the app checks for
   a fresh RTSS reading with the game's name and live process ID. RTSS is optional.
   Enable game monitoring in RTSS if you need that fallback. The visible dashboard
   can display a verified RTSS rate even while HWiNFO data is unavailable.
3. After the game closes, open **Health**. The GPU row shows mean clock, voltage and
   effective clock at 90% GPU load or above. A separate row shows the mean clock at
   the most common observed voltage under that load. The number of readings indicates
   how often that point was actually sampled. With fewer than ten usable high-load
   readings, the row can show a labeled whole-session average instead.
4. For comparisons use the same game, scene, frame cap and graphics settings. Look at
   FPS, power, temperature and the sample count together. A higher clock alone cannot
   establish an FPS improvement. All readings are observational. The app leaves GPU
   voltage, clocks, fan controls and power limits alone.

Reports require at least one minute and ten samples. See the new **Performance** section
in `%LOCALAPPDATA%\VictusPointerGuardV11\session-reports.json` and the summary in `events.log`.
Both the complete session and high-load subset include sample counts, core voltage,
core and effective clocks, memory clock, memory junction temperature, load, GPU watts,
temperature, game FPS and limits when available. The **CommonPoint** values are paired
by poll with voltage rounded to the nearest mV. Frame efficiency uses only simultaneous
FPS and CPU + GPU power readings. The source counts tell you how much of the session
was covered. The lowest sampled FPS and the mean of HWiNFO's per-window 1% lows are
different measurements. Neither gives the 1% low of every frame in the session.

## New in 12.8.0

- **It notices a game you have not added.** When a program not in your library fills the
  screen and keeps the GPU busy for a minute, the app names it once (a notification the
  first time) and puts its name in the Games page's box: press Add name. Nothing changes
  until you do.

## New in 12.7.1

- **Throttled readings count as play.** A throttled CPU makes the GPU's power dip for a
  moment, and 12.7.0 left those readings out of what the safe cap learns from. Play is now
  judged on the GPU's 20-second average.
- **A probe that keeps failing waits longer.** Trying 100 MHz above the safe cap waits an
  hour of play, then two, then four after each try that brought a short burst; a try that
  holds its hour starts over.

## New in 12.7.0

- **No more cuts for the GPU's heat.** In a long Red Dead Redemption 2 session with 12.6.0,
  the GPU's heat held the CPU at 81 to 85 °C in hot scenes, at every cap, and the engine cut
  29 times, 28 of them to 2.9 GHz or lower, cooling nothing (the CPU drew 19 to 21 W at every
  cap). Now, under the safe cap or a burst's limit, only throttling, an 85 °C average or a
  heat spike cut. In simulations of those scenes: 4 % of the time at the minimum cap instead
  of 29 %, 18 changes an hour instead of 62, the same throttling.
- **Learned from play only.** The safe cap and the measure now use only readings while the
  game played, so a paused hour no longer makes a higher cap look safe. Red Dead Redemption
  2 now starts at 3.1 GHz: 3.2 GHz and above throttled in 12 of 1083 play readings, 3.1 and
  below in none of 781.
- **Waits count play.** The 15 minutes after a burst and the hour before trying a higher cap
  count only time while the game plays. A probe had started after an hour of a paused game.
- **No cut when you pause.** The three-minute average the GPU's heat left behind no longer
  cuts while the CPU cools.

## New in 12.6.0

- **Each game starts at its safe cap.** The app learns from your sessions which cap keeps
  short bursts from throttling. In Red Dead Redemption 2 on this laptop, 3.3 GHz and above
  throttled in 9 of 577 readings and 3.2 GHz in none of 678, so sessions now start at
  3.2 GHz. After an hour without a burst the app tries 3.3, and it comes back after one.
- **Every burst counts.** A second burst soon after the first, or one over a warm
  three-minute average, now keeps the speed lower too. In 12.5.x they slipped through, and
  3.4 and 3.5 GHz came back with their bursts: throttling in 2 % of a session, up to 97 °C.
- **The measure compares within each session**, so a warmer evening no longer reads as the
  caps' doing. Red Dead Redemption 2 stays "cuts buy little" (0.08 °C per 100 MHz); pooled,
  it had drifted to 0.29 and the next session would have cut toward 2.8 GHz.
- **A short burst no longer warns about the cooling.** The "still throttling at the minimum
  cap" notice waits for a minute at the minimum.

## New in 12.5.2

- **The screen stays off while you are away.** Windows locks the PC a while after the screen
  goes off (15 minutes on the laptop this was found on), and that ended the guard: the mouse
  came back on, and the next small mouse signal lit the screen until you returned. Now the
  guard goes on through the lock; the first key or touch on the lock screen ends it.

## New in 12.5.1

- **Closing the window no longer leaves it on the taskbar.** If the app started at sign-in
  before the taskbar was ready, its notification-area icon could stay missing, and a closed
  window waited minimized on the taskbar instead. Now the icon is tried again until Windows
  takes it, and the window moves there.

## New in 12.5.0

- **Short bursts.** In the first session with 12.4.0, Red Dead Redemption 2 ran at 3.5 GHz
  most of the time, and five times in eleven heavy minutes the CPU jumped to 94 to 96 °C
  for a few seconds; in fifteen minutes at 3.0 to 3.4 GHz in the same scenes, never. Now a
  burst like that keeps the cap 100 MHz lower for 15 minutes or more (another 100 MHz if
  one comes there too, 300 at most), then speed comes back step by step.
- **No cut on an old throttling moment.** After a hold pauses, a further cut needs new
  throttling; before, one throttling moment could take 500 MHz in 25 seconds, the last
  200 MHz on its fading tail.
- **What the engine learned stays learned.** A game measured as "cuts buy little" stays so
  until the measure itself says otherwise, not because one session widened its range.
- **HWiNFO starting is no fault.** In HWiNFO's first minute the log says it is starting
  instead of asking to turn on Shared Memory Support.
- Reports keep each cap's highest reading and its throttling, so the next sessions show
  which cap keeps bursts away.

12.4.0 held the target on a three-minute average, so a battle of a minute or two keeps its
speed; heat that stays is brought down, and real danger still cuts at once. 12.3.1 asks
nothing of the NVIDIA driver while you play. 12.3.0 brought:

- **The engine holds where a cut buys little.** It learns from your sessions of a game what
  100 MHz of cap bought, at the same GPU power. In Red Dead Redemption 2 on this laptop it
  was 0.1 °C, and the engine had changed the cap 100 times in one session. In such a game
  the cap now holds while the GPU makes most of the heat: the same temperature, a faster
  CPU, far fewer changes.
- **Health, more exact.**
  - What each cap buys, measured at the same GPU power.
  - Frames are claimed only where they were measured. When HWiNFO followed another program's
    frames, the page names it.
  - One throttled reading in a session reads "once in 1369 readings", not "0 %".
  - Cooling counts the watts of the CPU and the GPU together.
- **Alerts after a session**, without sound, once until they clear.
- **System:** a row for optimizations for windowed games. The automatic check also waits
  for borderless games.

12.2.1 made the program lighter while you play, and 12.2.0 brought the Health page.

Earlier versions are in [CHANGELOG.md](CHANGELOG.md).

## Shortcuts

| Keys | What they do |
|---|---|
| **Ctrl+Alt+F9** | Turns the screen off (starts the guard). While the guard runs, ends it and wakes the screen. |
| **Ctrl+Alt+F12** | Wakes the screen and turns the mice back on. |

If your F keys control brightness and volume, hold **Fn** as well.

## Install

1. Use the supplied VictusPointerGuardV12_10_0_Setup.exe or build it from this source tree.
2. Run it, and allow administrator access: the app needs it to switch USB devices and
   power settings.
   - The local build is unsigned. Verify its SHA-256 against the supplied manifest.
3. Choose whether it starts when you sign in.

![The installer](docs/images/setup.png)

- **Update:** run a newer setup over it. Your settings, games and logs stay.
- **Uninstall:** Settings > Apps > Installed apps > **Victus Pointer Guard**.
- **Your data:** settings and logs are in `%LOCALAPPDATA%\VictusPointerGuardV11`.

## What it changes on your PC

- Windows power settings are restored after the corresponding session.
  - while the guard runs: the display timeout, sleep timeouts, brightness, and overrides
    for programs that keep the screen on;
  - for CPU profiles: the processor cap, boost and EPP.
- External USB mice stay switched off only until the app turns them back on, or Windows
  restarts.
- Enabled game companions start and close on game boundaries.
- The System page, the session reports and the Health page only read. They change nothing.
- It never changes fans, BIOS, firmware, drivers or security settings.

## Built with

- **Rust** (2021 edition).
  - One native 64-bit Windows program of about 1.3 MB, with a 2.4 MB installer.
  - Native Win32 UI. Third-party sensors and GPU tools are optional, separate installations.
- The **Win32 API**, through Microsoft's `windows-sys` crate:
  - power management, device management, raw input and low-level keyboard hooks;
  - GDI+, with which the app draws its own interface.
- `serde` and `serde_json` for the settings files.
- The rules live apart from the Windows code:
  - `src/policy` holds them. Run `cargo test --locked` for the portable test suite.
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
