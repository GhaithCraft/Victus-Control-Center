# Detailed guide

How each part of Victus Control Center 15.12.1 works, and the rules it follows. For a short
overview read the [README](../README.md); for what changed in each version read the
[changelog](../CHANGELOG.md). An [Arabic guide](GUIDE-AR.md) covers the everyday steps.

Every screenshot uses sample data.

**Contents:** [Sleep guard, games, CPU, sensors, health and system](#features) ·
[CPU strategies](#cpu-strategies) · [Game tools and quiet start](#game-tools-and-quiet-start) ·
[Game tuning and RTSS](#game-tuning-and-rtss) · [Session review](#session-review) ·
[OMEN Gaming Hub](#omen-gaming-hub) · [GPU measurements](#gpu-measurements)

## Features

### Sleep guard: the screen goes off, your work goes on

Turn the screen off with **Turn display off**, the tray menu or **Ctrl+Alt+F9**.
Downloads, renders, music and game servers keep running.

- **No sleep in between.**
  - Windows is kept awake while the screen is off.
  - It does not ask for sign-in afterwards (new in 15.7.2). Your sign-in setting comes back
    when the guard ends, and a real sleep still locks the PC. To lock it yourself, press Win+L.
    With **Keep PC awake while display is off** switched off, Windows follows its own setting.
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

![The Sleep guard page](images/sleep-guard.png)

### Screen off while you are away (new in 15.11.0)

**Turn the screen off by itself** is separate from the display guard above. After 15 minutes without mouse
or keyboard, or the time you set from 1 to 120 minutes, the screen goes off. Renders and downloads go on.

- Touching the mouse, touchpad or keyboard wakes it. The charger and devices being connected or removed
  do not: if Windows lights the screen for them, it shows black and goes off again.
- No mouse is switched off, no administrator permission is needed, and Windows does not ask for sign-in.
- It waits while a program asks Windows to keep the screen on, such as a video, or a listed game is in
  front, as with a controller.
- While the switch is on, the PC stays awake and Windows' own screen and sleep times do not apply, on
  battery too. Sleep from the Start menu, the power button or the lid works as usual.
- The lock screen ends it, because no program sees your keys there.
- If the program is ended by force while the screen is off, the screen can go off after 1 second without
  input until Victus starts again and puts the time back.

### Graphics card stuck after plugging in the charger

After a replug the graphics card can stay at its lowest speed (210 MHz) and report far more power
than it uses, so games are very slow. Victus (new in 15.9.0) reads the card every five seconds for
five minutes after the charger is plugged in, after a resume and at its start. After four such
readings in a row a notification asks whether to fix it. Click it, or open Victus, to choose **hibernate**; save
your work first and keep the charger plugged in. When the PC is off, press the power button. If the
card is stuck again, restart the PC. Nothing is changed or hibernated without your answer.

### WhatsApp on a busy PC

**Keep WhatsApp fast** on the System page (new in 15.8.0, on by default) looks after WhatsApp and
its web pages every five seconds. It raises them to above normal priority and turns Windows'
efficiency mode off for them. While a listed game runs they stay at normal priority. It works
while Victus runs, also from the notification area. If the log says WhatsApp "was lowered again",
WhatsApp or another program changes the priority back, and Victus raises it again. It cannot speed
up a slow connection or WhatsApp's own servers.

### Games and automatic CPU profiles

- **Game library.** Add a game by picking its EXE, or by typing its name. Each game shows
  the icon of its own executable (new in 15.2.0). If one is missing, pick the EXE with
  **Browse EXE** or start the game once.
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

![The Games page](images/games.png)

### A cooler CPU during heavy work (renders in 15.11.0, any program in 15.12.0)

With Auto CPU and **Smart control** on, **Keep heavy work cool** (Overview, Activity) holds the CPU at
2.6 GHz during a render or other heavy work behind the window you use. A render also keeps Windows awake.

- **Renders** are Blender, Cycles, V-Ray and FFmpeg. One behind the window you use is cooled within about
  10 seconds. In the window you work in, and for FFmpeg, it starts after 10 seconds of steady work, so
  moving a scene around does not count.
- **Other work** counts when programs behind your window use 35% of the CPU or more, on average over three
  readings (10 to 15 seconds). The notification names the program that uses most.
- It waits while the window you use needs 15% of the CPU or more itself, such as a game that is not in
  your list.
- Your earlier CPU settings return at least 20 seconds after the work ends, also after a crash.
- A listed game comes first and keeps its own settings.
- The limit holds for the whole CPU, so other programs slow down too. Nothing changes on battery.
- A CPU at 97 °C slows itself down, so the limit can cost little: hidden browsers did the same work at
  2.6 GHz as without a limit, at 66 °C instead of 84 °C on average. Work that does not heat the CPU that
  far gets slower.
- It works with the screen off too. If the work ends in the dark, your CPU settings return after the
  screen is on again.

### Adaptive thermal engine (opt-in)

The following describes the underlying thermal controller. With an FPS strategy
enabled in 14.0.0, its upward steps also require evidence from frame timing.
The managed comfort band and fast cuts are described under Session review.

- It aims for a CPU target temperature from 75 to 88 °C. It moves the frequency cap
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

![The Game profile page](images/game-profile.png)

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

![The CPU power page](images/cpu-power.png)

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

![The Sensors page](images/sensors.png)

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
it clears: the cooling warming per watt, the GPU slowing from heat, hitches at full video memory or while one program was busy,
a wide hot spot gap, or CPU throttling. Never during a game.

The page suggests and never applies. A profile's cap is changed only by you, in Game
profile; the adaptive engine moves below it.

![The Health page](images/health.png)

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

![The System page](images/system.png)

### Everyday use

- It can start with Windows, in the notification area. The tray menu has Open, Turn display
  off, Wake / restore and Exit.
- Closing the window keeps the app running in the notification area, next to the clock
  (Windows 11 may keep the icon under the ^ arrow). **Exit** in the icon's menu quits.
- The **Events** page shows everything the app did (`events.log`).
- The installer updates in place, and closes a running copy for you. Uninstalling keeps
  your settings and logs.

## Suggested FPS goals

**Game tuning** compares a game's goal with its last three sessions of at least 24 readings of
play, and needs 60 readings in total. It leaves out sessions whose conditions changed, whose FPS
counters disagree, or whose frame generation or graphics labels differ from the present ones.

- **Goal met in at least half of play:** the goal stays, and the page shows the share.
- **Graphics card full in at least half of play:** the suggested goal is the highest one the game
  holds in three quarters of those readings.
- **FPS steady below the goal, with a third of play under 90% GPU load:** a limit in the game is
  likely, and the suggested goal matches it.

Victus also reads the driver profile that **NVIDIA App** uses for each listed game, or the global
one: Max Frame Rate, VSync and power mode. It reads them about a minute after it starts, with every
setup check, when you add a game or plug in the charger, and when you open Game tuning, but not while a
listed game runs. A game without a goal of its own follows Max Frame Rate, or 120 FPS without one. If
Max Frame Rate is below the goal you chose, Victus uses it as the goal of the session and suggests a matching one. Other NVIDIA
settings, such as Smooth Motion and DLSS overrides, are not read.

The button saves the goal for the next session. Victus never changes it, or a game's own graphics
settings, by itself. It does not suggest higher goals, or goals with a base FPS factor.

## CPU strategies

**Game tuning** stores a strategy per game. These policies control the adaptive CPU cap with linked core limits. OMEN mode, the Windows plan, graphics quality and GPU power limits are independent. The optional Far Cry 5 button skips OMEN switching for that game while active. It preserves your other game profiles and never selects Balanced in OMEN on your behalf.

- **Efficiency** can test another 100 MHz reduction after a minute of warm, steady play or two minutes of cooler, steady play.
- **Balanced** is the default for existing FPS-guided profiles. It allows one exploratory reduction after 36 usable readings and can follow a proven lower cap.
- **Performance** avoids exploratory savings and starts from the configured ceiling. Thermal protection remains active.
- **Heat only** uses the original thermal controller. Select it for a game without usable frame timing if you want temperature-only recovery.

## Game tools and quiet start

**Tray startup is automatic.** When Victus starts HWiNFO, MSI Afterburner or RTSS,
it asks Windows to keep the initial window off the desktop. For the first 30 seconds
it also checks for late main panels and sensor windows. It sends those panels to
the tray and removes leftover minimized taskbar buttons. Programs already running
stay as you left them. Your helper configuration and GPU profiles are untouched.

**These tools run as administrator, Victus does not.** Since 15.2.0 a short elevated helper
closes, hides or shows a tool for Victus, and only the copy Victus started. This works where
Windows elevates your account without a consent prompt. Where Windows asks for consent,
**Quiet start** (on by default) leaves the tools for you to open, so no prompt interrupts a
game.

Use a tool's own notification icon or right-click **Victus** beside the clock
and choose **Show HWiNFO**, **Show RTSS** or **Show MSI Afterburner**. Victus offers
these shortcuts only while the corresponding process it launched is running.
Choosing Show ends the startup check for that tool immediately. This also provides
access when a tool has no separate notification icon.

Each helper controls its own splash screens, icons and prompts. A late window may
appear briefly. If HWiNFO waits for first-time setup, use **Show HWiNFO** and
complete its startup selection. Victus never answers a dialog for you.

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
   Details of a failed launch or shutdown are in **Events**.
5. The first listed game starts one shared session. When the last game exits, the
   delay from that first game's profile starts. Launching another game during the
   delay cancels the countdown. An unreadable process list restarts the wait.
   For Afterburner, **Starting** lasts through the ten-second startup check.
   If it exits during startup, Victus can make one delayed attempt through the
   Windows shell while a listed game is running. This can include a manual exit in
   the first ten seconds. After a stable startup, closing it keeps it closed.
   **Managed** describes process ownership. It cannot confirm the tray icon or GPU profile.
6. Victus requests a normal close from processes it started. **Still open** means a
   program did not exit. If MSI or RTSS keeps hiding in the tray, an optional switch
   can end a managed process that remains hidden for four seconds after the request.
   This is off by default. Unsaved changes can be lost. HWiNFO only gets a normal
   close request, repeated up to four times if it does not exit. If Victus crashes, earlier processes are treated as already open.

Victus starts Afterburner only if its own settings files give it something to do: values applied
at its start, an automatic 2D or 3D profile, its fan curve, a hotkey, an overlay or a log. A saved
profile that nothing loads does not count. The files are read again when a game starts. If they
cannot be read, Afterburner starts. **Eco + MSI** in Game tuning starts it for that game regardless.

Victus never selects, changes or restores an Afterburner profile. Afterburner may
apply its own saved settings. Exiting it does not guarantee a GPU reset. The RTSS
integration reads matching FPS samples and can temporarily set the per-game limit. Overlay settings stay unchanged.

## Game tuning and RTSS

Run the x64 installer over the previous version. It keeps your games, CPU policies,
HWiNFO selection and history under `%LOCALAPPDATA%\VictusPointerGuardV11`.
The installed executable and data directory retain the earlier names for compatibility.
The two previews below use illustrative data.

> **How the limit is written.** RTSS keeps its profiles in Program Files, so since 15.2.1 a
> short elevated helper makes each change, to that one game's profile. Setting it takes about a
> second. Where Windows asks for consent to elevate, Victus reports *Measuring only* and changes
> nothing. From 15.0 to 15.2.0 the limit was not applied at all.

![Game tuning](images/tuning.png)

Choose a title in **Game tuning**. Changes are saved per game and apply from its
next session. The 90 FPS goal, RTSS per-game control, Balanced CPU guidance and
frame capture are selected initially. All enabled helpers start in tray mode as
before. The global switches on **Sensors** take priority.

- **FPS control** uses your machine-installed RTSS and its 64-bit profile API.
  Victus looks for a matching live RTSS installation under Program Files. It uses
  only an eligible executable's own profile and preserves a stricter existing
  profile limit. Choose **Measure only** to keep the goal without a profile write.
  A missing or incompatible SDK leaves monitoring available. See RTSS status and
  Events. A verified profile is a settings readback. The measured rate still
  depends on the game, its detection and the counting method.
- **Frame generation** defaults to Unspecified. Use Off or final FPS if the
  counter and limiter see the desired output rate. Choose base FPS ×2, ×3 or
  ×4 only when they work on pre-generation frames. For example, 90 with base
  ×2 asks RTSS for 45. Fractional results round down. The multiplier is a
  user selection. Victus neither detects nor enables generated frames. If the
  limiter and counter operate on different stages, use Measure only and keep
  the limiter in your game.
- **Graphics for comparisons** records resolution, preset, scaling and laptop
  mode. Set them to match the game. The display fallback uses the primary
  Windows display mode at launch. The last System check supplies the NVIDIA
  driver when available. Label changes, different CPU profiles, limiter status,
  different drivers and power modes separate the comparisons. Unspecified fields
  cannot identify an unreported in-game change. Mixed power sessions are excluded.
- **Eco** starts HWiNFO according to Sensors. It skips Afterburner unless Eco +
  MSI is selected. RTSS is used for limiting, raw frame times, an overlay, or
  after six missing FPS polls in the measurement-only, sensor-polls mode.
  Select Eco, Measure only and Sensor polls only to minimize helper launches.
  External startup choices and tools opened by other programs remain independent.
- On a game switch the active title gets its own report. With overlapping titles
  the selected original game retains priority until it exits. The last exit
  uses the usual close delay. Only helpers that Victus started are closed.
  Limiter management can also temporarily affect the per-game RTSS profile of
  an RTSS instance already open. It never changes the global profile.
- Before a limiter change the program saves `rtss-session.json`. At exit or
  startup recovery it verifies and restores the old limit, including the divisor
  if supported. A new temporary profile is removed only if the saved bytes
  still match. External limiter edits are preserved. When other properties
  change, the new file may remain with its prior limit. Leave any pending
  journal in place and reopen Victus with the same RTSS installation to retry.
  A pending restore prevents a second override.

## Session review

Version 13.1 pairs PresentMon readings with contiguous RTSS frame intervals
from the same game during active play. The two counters can measure different
parts of the rendering pipeline. If at least 12 windows are paired and at
least 75% differ by more than 20% of the larger rate, the report calls out
the disagreement. Victus skips mismatched windows for performance learning
and does not infer a frame-generation multiplier or rewrite your FPS target.
The comparison uses adjacent intervals, so the two clocks need not align exactly.
Older reports stay readable without inventing missing pairs.

![Session review](images/review.png)

Keep Auto on, use the Balanced plan on AC power and enable HWiNFO sensor
sharing. A completed session requires at least a minute and ten usable samples.
**Session review** shows the selected game's latest run, advice and changes
against a comparable earlier session. **Open data folder** includes
`last-session.txt` for the most recently completed game and
`session-reports.json` for structured history. Older reports stay readable.
Older data can contribute aggregate comparisons when context matches. It cannot supply missing individual frames or phase labels.

- Active FPS statistics use foreground samples for the game's PID at 30 W or
  more and at least 35% GPU load. Six consecutive active readings over 105%
  of the measured target trigger a post-game check. A sustained lower plateau
  with spare GPU capacity suggests another limiter. The program keeps the
  configured target. A possible limit inferred from older summary statistics
  requires two matching sessions.
- With linked adaptive caps, an increase needs a minute of stable play below
  the temperature target, measurable lows, an FPS shortfall and indications
  of CPU pressure with GPU headroom. Each trial can add at most 100 MHz.
  The controller checks FPS, short-window lows and hitches at comparable load.
  A raise without a gain is rolled back. A cheaper trial that hurts smoothness
  can be restored only when temperature permits. Inconclusive tests are
  reported separately. A failed step or a thermal cut delays another attempt
  at that frequency for five minutes. The most recent matching session also
  supplies initial cooldowns.
- At a 78 °C target, sustained averages above 82 °C can trigger a comfort
  reduction. Two adjacent readings at 87 °C or more, a reading at 90 °C or
  more, or a throttle flag can prompt a faster cut. The original safety checks
  and the configured minimum still apply. These thresholds guide the CPU cap
  and do not guarantee a particular temperature.
- A heat cut is handed back only when speed could help: of the last 24 readings of play, at least
  three missed the goal with GPU load under 95%, or had hitches. Without FPS it is always handed
  back. It returns 100 MHz at a time, up to the cap before it: after two calm minutes
  for a spike, five for sustained heat. The 20-second average must be below the target and the
  game in front. Heat within five minutes of a return doubles the wait, up to 15 minutes.
- Comparisons pair adjacent caps in the same session, FPS and low sources,
  5 W GPU power groups and ten-point load groups. A candidate needs at least
  60 matched samples in two runs. At least 90% of the paired weight must
  reach 97% of the FPS target and preserve short-window lows within 5%,
  with checks on heat, CPU power and hitches. Throttled lower caps are excluded.
  Each attempted frequency retains its own burst history and subsequent waits.
  A learned starting ceiling stays inside the profile range. The original
  recovery snapshot is preserved.
- When a compatible RTSS frame-time ring is updating, the app reads it once a
  second for the exact game name and PID. Coverage and gaps are reported.
  Lows use the reciprocal of the mean duration of the slowest 1% and 0.1% of
  collected frames, with a minimum of 100 and 1,000 frames respectively. Missing
  intervals contribute no frames. HWiNFO window lows are labeled separately.
- The per-phase view requires agreement between adjacent foreground and
  sensor observations. Ambiguous transitions, gaps and unobserved tails stay
  separate. Low-load menus, pauses and loading are estimates. A heavy menu
  can look like play and a quiet scene can look like a menu.
- `last-hitches.json` in the data folder is replaced for each completed
  session. It includes phase statistics, estimated offsets in milliseconds
  from session start, burst durations in microseconds and neighboring sensor
  readings when available. The detail list stops at 16,384 events. Totals
  include later events and the report records how many details were omitted.
  Check Game and SessionStartUnix when comparing files.
- A hitch groups consecutive frames longer than both 33.333 ms and two target
  intervals. Total time is the sum of those frame durations. The nearest sensor
  window can show coincident thermal flags, high temperatures, power limits,
  clock dips, CPU cap changes or near-full memory. These associations do not
  establish a cause. Loading transitions can contribute.
- Memory pressure is sustained at six consecutive readings of 95% or higher.
  A separate rising trend needs four increasing quarter-session medians and
  at least eight percentage points of growth over 120 or more polls. An isolated
  peak alone does not trigger the new memory warning.

## OMEN Gaming Hub

The switch is initially off. The new page automates HP's English **VICTUS Laptop →
Performance Control** page, including Power Mode and Thermal Control. The illustration below uses example data.

![OMEN Gaming Hub page](images/omen.png)

1. Connect the charger and close all listed games. Open the OMEN Gaming Hub page
   in Victus Control Center. **Check mode** reads the highlighted tile. It can
   open the HP app and navigate to Performance Control.
2. Start with **Balanced** and **Auto** selected in the HP app. Enable
   **Allow mouse clicks in OMEN** for custom-drawn controls. Run **Test both modes**.
   It requests Performance with Manual and the saved Dynamic fan curve, then
   Balanced with Auto. A pass requires two readings of each combination.
   Starting in Performance prompts a second test from Balanced. A failed
   request keeps its explanation even after Balanced has been confirmed.
3. For some games only, open **My games > Game tuning**, choose the game and enable
   **OMEN Performance and fan curve**. For every listed game, enable
   **Switch OMEN with games** here. The first listed game on AC requests
   Performance with the saved curve, by default only when it needs it (see below). The first successful process scan with no listed games requests
   Balanced with Auto independently of the delay for other tools. The regular scan runs
   about every five seconds. A second open game keeps Performance active.
   Unplugging, disabling the rule during a managed game, or using Exit completely
   also requests Balanced with Auto. The rule works when Auto CPU is off, unless it is automatic.
4. If a selection is unconfirmed, open the HP app on the page shown above,
   dismiss any setup prompt and try again. **Sync now** repeats the pending
   action. Events records which controls were found and how the mode was read.
   A pending Balanced request is tried again once after a short delay, on
   charger reconnection or at the next start. Leave the recovery marker in place.

### Only when the game needs it

This switch is on by default and applies to the games you allow OMEN for. Victus decides from
readings of play in front, about one every five seconds, so it needs Auto CPU, HWiNFO and the
game's FPS. Without them OMEN stays in Balanced, or returns to it after three minutes. Hitches
while another program was busy are not counted.

- **Start.** Over two minutes, the GPU was at 90% load or more, at its power limit and below 95%
  of the FPS goal in at least half of the readings, with averages up to 78 °C (GPU) and 85 °C (CPU).
- **Keep.** After five minutes of play the game must reach its FPS goal, or the GPU must draw 4 W
  more with its clock and the FPS both at least 3% above the Balanced play just before. A session
  that starts in Performance is not compared by FPS, because the scenes differ.
- **Stop.** It is not faster, it averages over 83 °C (GPU) or 90 °C (CPU) for two minutes, or it
  stayed within the Balanced power for nine of ten readings over ten minutes. It also stops when
  the last five minutes hold over 1.5 times the hitches of Balanced plus five, or three throttled
  CPU readings and twice the Balanced share. Hitches need RTSS frames in **Frame detail**.

The answer is kept per game and FPS goal. Where Performance helped, the next session starts with
it. Where it did not, or ran hot, the game is measured again after a week. A session starts
Performance twice at most. A session that switches during play is left out of comparisons.
The reason for the present mode is under OMEN status and in Events. Switch the option off to hold
Performance for the whole game.

**Allow mouse clicks in OMEN** uses the same saved permission as the old visible tap.
It is off on new installations. Enable it for a hands-free test from Balanced with
the charger connected. Keep the mouse and keyboard idle. The HP window may become
visible. Victus checks the target and clicks the device entry, Performance Control
and the requested power and fan controls as needed. It attempts to restore the cursor if you have
not moved it. Windows can deny foreground activation. Busy input, menus or a
covered button can block a click. The background controls remain available.

**Mouse test passed** requires a submitted mouse click and two confirmations
for each mode. The general test can also pass through background controls.
Events shows the dispatch method. **Check mode** never uses desktop clicks.

The status chip on this page follows **Switch OMEN with games**. Auto CPU is
a separate setting. Neither OMEN switch changes a saved game FPS target.

Without mouse clicks, and always with **Quiet start** when a game starts or ends, Victus runs
OMEN on a separate Windows desktop that is never shown. It opens Performance Control through
HP's own link, presses the buttons there and closes OMEN. It then opens a second, new OMEN
the same way to read the mode HP stored. This takes about 25 seconds. OMEN allows one
instance, so an open OMEN window is closed first. If you open OMEN during those seconds, it
closes too; open it again afterwards. HP's background service keeps the mode and the fan
curve running without the window. If the worker stops early, Windows ends the hidden OMEN.

HP's installed app must expose its controls to Windows UI Automation or match
the supported three-tile layout. The application can become visible during a
launch or restore. Victus minimizes windows it opened or restored after a normal
attempt. An already visible window stays open. This is an experimental UI
integration. A Gaming Hub update, device restriction, language change, dialog
or unavailable controls can prevent switching. Only the selection in the UI
is checked. This does not measure firmware state. HP's own rules or a manual
selection can change the mode later. The rule runs at transitions and does
not override a manual change continuously.

The thermal step selects Manual before checking the Dynamic fan curve box.
A clearly unchecked box can be enabled once. A checked box is left alone.
An unreadable box cannot authorize a click. If the fan check fails after
Performance is selected, Victus requests Balanced with Auto and reports the
problem. Use Sync now or start another session to retry Performance. Check
the HP controls yourself if a restore cannot be confirmed. Curve points,
temperature source, fan speed slider, advanced settings and the Windows
power scheme are outside this integration. Existing Auto CPU controls are separate. The **Laptop mode** label on
Game tuning is still metadata. A confirmed OMEN session is labelled in Session
review, and unconfirmed sessions are excluded from matched comparisons.

## GPU measurements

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
