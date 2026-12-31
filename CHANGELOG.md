# Changelog

Every version of Victus Control Center, newest first. Each one installs over the one
before it, keeping settings, game library and logs.

## 15.12.1 • The CPU limit ends with the work

- In 15.12.0 the limit could stay after heavy work had ended, because a quiet PC with many programs open
  still uses 13 to 19% of the CPU. The work now counts as over below 25%.

## 15.12.0 • Any heavy background work is cooled, not only a render

- Victus now notices heavy work behind the window you use, whatever program does it: hidden browsers
  that run tests, a build, an export. After 10 to 15 seconds it holds the CPU at 2.6 GHz, and the
  notification names the program. Your settings return about 20 to 35 seconds after the work ends.
- The limit during a render is now 2.6 GHz too. At 3 GHz a load on every core still reached 98 °C.
- In a test with hidden browsers, the hottest core averaged 66 °C at 2.6 GHz and 84 °C without a limit,
  for the same amount of work.
- It leaves the CPU alone while the window you use needs it, such as a game that is not in your list.
- The switch is now called "Keep heavy work cool". It needs AC power, Auto CPU and Smart control, and
  only a render keeps Windows awake, as before.

## 15.11.2 • A render is cooled from its first seconds

- A render behind the window you use, such as one another program started, is cooled as soon as it is
  seen, within about 10 seconds instead of 20. The CPU is hottest in the first seconds. In the window you
  work in, and for FFmpeg, the 10 seconds of steady work still apply.

## 15.11.1 • A long render stays cooled

- In 15.11.0 the CPU limit went back after about 20 seconds although the render was still running, and
  then came again. It now stays until the render ends.

## 15.11.0 • The screen rests while you are away, and a cooler CPU while a render runs

- New, and separate from the display guard: **Turn the screen off by itself** (Device & protection, Sleep
  guard). After 15 minutes without mouse or keyboard, or the time you set from 1 to 120 minutes, the
  screen goes off and your work goes on. Touching the mouse, touchpad or keyboard wakes it. The charger
  and devices do not. It needs no administrator permission and switches no mouse off. Off by default.
- It waits while a program asks Windows to keep the screen on, such as a video, or a listed game is in
  front.
- While it is on, Windows' own shorter screen and sleep times do not apply, on battery too.

- While Blender, Cycles, V-Ray or FFmpeg renders and no listed game runs, Victus holds the CPU at
  3 GHz, or at your global cap if that is lower. It starts after 10 seconds of steady work and gives
  the earlier CPU settings back at least 20 seconds after the render ends. AC power only.
- A listed game keeps its own settings: starting one during a render switches to the game's profile.
- For another program, turn on "A render is running now".
- It needs Auto CPU and Smart control. The switch "Stay awake during a render" is now "Keep a render
  cool and awake" and covers both.
- In a short test render on the CPU, the cap cut CPU power from 48 W to 36 W and made the render about
  15% slower.

## 15.10.2 • The FPS goal follows yours, and no false mouse warning

- A game without its own goal now follows the Max Frame Rate in NVIDIA App, or 120 FPS when there is
  none. It was 90. Goals you chose stay as they are.
- NVIDIA App's limit is read again when you add a game and when you plug in the charger, because
  NVIDIA App can hold another limit on battery.
- After the PC shut down during the display guard, the next start asked for administrator permission
  and said "Recovery pending" although the mouse already worked. It now checks the mouse first.
- The event log no longer gets a line for every process WhatsApp starts.

## 15.10.1 • Lighting switch removed

- 15.10.0 had a switch that ran OMEN Light Studio in Windows' efficiency mode. A longer comparison
  showed no clear saving, so it is gone. Everything else is as in 15.9.1.

## 15.9.1 • The graphics card notice asks directly

- The notification now asks whether to fix the card. Clicking it opens only the Yes/No question, in
  front, without opening the Victus window.

## 15.9.0 • Finds a graphics card stuck after a replug

- After you plug the charger back in, the RTX 4060 can stay at 210 MHz with a wrong power reading,
  and games are very slow until a restart. Victus now checks for five minutes after the charger is
  plugged in, after a resume and at its start, and shows a notification if the card is stuck.
- Click the notification, or open Victus, and it offers to **hibernate**. On the test laptop that
  fixed the card and kept every program open. Victus never hibernates without your Yes.
- If the card is stuck again right after that, Victus advises a restart.
- This repairs the fault. It does not prevent it: the cause is not known yet.

## 15.8.0 • WhatsApp stays fast on a busy PC

- **Keep WhatsApp fast** (System page, on by default). WhatsApp in the background can run at the
  lowest priority in Windows' efficiency mode, and then waits whenever something heavy runs.
  Victus keeps it above normal work and out of efficiency mode, all day and not only in games.
- During a listed game WhatsApp stays at normal priority, so the game comes first.
- Other programs are not slowed down or closed. Nothing is installed in Windows, and the first
  values come back when you switch it off or exit Victus.

## 15.7.2 • Display off is only the screen

- Windows no longer asks for sign-in after **Turn display off**. On Modern Standby laptops it
  locked the session once the screen had been off for the time set under "If you've been away"
  (15 minutes on the test laptop), although the PC never slept. Victus turns that off during the guard and
  puts your setting back afterwards.
- A real sleep during the guard still locks the PC. So does Win+L.

## 15.7.1 • Control modes that explain themselves

- Activity shows the control modes from the most automatic to off, each with what it does. "V14
  mode" is now called **Basic**: your game settings apply and nothing is recorded.
- The options of Smart control have their own section with switches and one line each. The three
  priorities are separate buttons instead of one button that changed on every press.

## 15.7.0 • Suggested FPS goals

- Game tuning suggests a better FPS goal from the game's own sessions, says why, and sets it with
  one button. Two reasons count: a full graphics card that cannot hold the goal, and a limit
  inside the game. Otherwise the page says how often the goal was met.
- Victus reads what NVIDIA App sets for each listed game: Max Frame Rate, forced VSync and maximum
  performance. The stricter FPS limit wins, so Victus does not add CPU speed or OMEN Performance
  for frames that NVIDIA stops. It reads between games and never changes NVIDIA's settings.
- After a game with a better goal, Home points to it. Nothing changes until you press the button.

## 15.6.3 • Rules that agree with each other

- Automatic OMEN returns to Balanced after three minutes without readings, and does not start
  from memory while Auto CPU is off. It could hold Performance with nothing watching the heat.
- Hitches while another program was busy no longer count against Performance.
- Texts match the rules: the Balanced and Efficiency hints when Activity gives the game priority,
  the review note after an automatic switch, and the tools listed as starting with games.

## 15.6.2 • Nothing extra while the goal is met

- CPU speed taken by heat returns only if more of it could help: frames below the goal with GPU
  load to spare, or hitches. Since 15.5.0 it also returned while the game met its goal.
- A session that starts in Performance from memory returns to Balanced after five minutes if the
  game meets its goal within the Balanced power. Before, that took ten.
- Automatic OMEN starts Performance below 95% of the goal instead of 97%, and at most twice a
  session.

## 15.6.1 • Performance must be faster and as smooth

- Automatic OMEN compares five minutes in Performance with the play before it. It stays only if
  the game reaches its FPS goal, or if GPU power, clock and FPS all rise, the last two by 3%.
- Return to Balanced when hitches increase or the CPU starts to throttle, also later in the
  session. Before, 4 W more GPU power was enough to stay.

## 15.6.0 • OMEN Performance and Afterburner only when they help

- **Only when the game needs it**, on the OMEN page, decides Performance from the game's readings.
  It starts when the GPU sits at its power limit below your FPS goal for two minutes and is cool
  enough. It stays while the GPU really draws more power. It returns to Balanced when that adds
  nothing, when Balanced would do for ten minutes, or when the GPU or CPU runs hot.
- Remember the answer per game and FPS goal. A game it helped starts in Performance next time. A
  game it did not help is measured again after a week. This is on by default for the games
  you allow OMEN for; switch it off to keep Performance for the whole game as before.
- Do not start MSI Afterburner when its own settings give it nothing to do: no values applied at
  its start, no automatic profile or fan curve, no hotkey, overlay or log. **Eco + MSI** still
  starts it for one game.

## 15.5.0 • Speed comes back after a heat spike

- Hand back the CPU speed a heat spike took. The cap used to stay down for the rest of the
  session whenever the OMEN mode was unconfirmed or another program was busy. It now returns
  100 MHz after two calm minutes, or five after sustained heat. If the heat comes back within
  five minutes, the wait doubles, up to 15 minutes. Every heat cut works as before.
- Name the program that was busy when hitches came at least twice as often as in solo play.
- Suggest lower Textures only when hitches gather at full video memory. Full memory alone no
  longer sends a notice.
- Show each session suggestion on its own line, in Arabic too.
- Read a page file setting that Windows keeps as plain text. It was shown as "None".
- Setup warns before it replaces a newer version. Enter does not confirm it.

## 15.4.0 • OMEN switches out of sight

- Victus runs OMEN on a hidden Windows desktop for the seconds a switch takes, then closes it.
  Nothing appears on screen or in the taskbar, and the game keeps the keyboard. OMEN no longer
  has to be open. If its window is open, Victus closes it first.
- Really switch to Performance. Without mouse clicks, earlier versions only recolored the tile
  inside OMEN: the fans changed, the power mode did not, and Victus reported success. It now
  presses the real button.
- Confirm the result in a second, new OMEN window, which loads the mode HP stored.
- **Allow mouse clicks in OMEN** still uses the visible window, for manual tests and for games
  when Quiet start is off.

## 15.3.1 • OMEN opens by itself

- With Quiet start, open OMEN on Performance Control behind the game. Replaced by 15.4.0.

## 15.3.0 • OMEN Performance for the games you choose

- **Game tuning** has a new switch per game, **OMEN Performance and fan curve**. Victus switches
  OMEN to Performance with your fan curve for those games only, then back to Balanced with Auto
  fans. Earlier settings keep switching for every listed game until you take one out.
- Confirm the fan curve in Gaming Hub 1101.2612 again. HP renamed its checkbox, so Victus could
  not read it and returned to Balanced during the game.
- With Quiet start, OMEN has to be open on Performance Control and not minimized. It can stay
  behind the game. This Gaming Hub version no longer opens that page from background controls.

## 15.2.2 • HWiNFO closes reliably

- Ask HWiNFO to close again when it ignores the first request, up to four times, four seconds
  apart. Victus used to ask once and leave it running. HWiNFO is still never ended by force.

## 15.2.1 • The frame limit works again

- Apply and restore the RTSS limit of a game again, and the 30 FPS background limit with it.
  Since 15.0 Victus runs without administrator rights and could not write RTSS profiles in
  Program Files, so it only measured. A short elevated helper now makes that one change to that
  one game's profile. Victus still makes the decision and keeps the recovery record.
- It needs Windows to elevate without a consent prompt. Otherwise Victus measures only and
  says why.
- Remove a temporary profile after a background limit too. RTSS writes the save time into the
  file, which looked like an edit by the user and left an unlimited profile behind.

## 15.2.0 • Tools close again, quietly

- Close HWiNFO, RTSS and MSI Afterburner after the last game again. Since 15.0 Victus runs
  without administrator rights and Windows dropped its requests to these elevated tools.
  A short elevated helper now closes, hides or shows only the copy Victus started.
- Quiet start opens the tools again where Windows elevates without a consent prompt, and
  hides their windows as they appear. Recognize the sensor window title of HWiNFO 8.60.
  Where Windows asks for consent, Quiet start still leaves the tools to you.
- The game library shows each game's own icon from its executable.
- New angular neon look for all pages. Their order and controls are unchanged.
- New README in English and Arabic, detailed guides under `docs` and new screenshots.
  `tools/build-windows.ps1` now builds from a fresh clone.

## 15.1.0 • Game dashboard and quiet startup

- Consolidate navigation into five sections and keep game profile drafts tied to the selected game.
- In Smart control, wait five continuous minutes away before applying a verified 30 FPS RTSS cap. Restore the session limit on foreground changes, with periodic polling as a fallback.
- Quiet start is on by default. Companion tools request hidden startup and skip automatic elevation prompts. Automatic OMEN switching is limited to the controls of a verified open window.
- During Quiet start, authorize automatic sleep protection for the current session in Sleep guard. Recovery and manual controls retain their permission prompts.

## 15.0.0 • Smart center for Windows x64

- Arabic and English views for live activity, verified device settings, play analysis and local diagnostics.
- Separate per-process CPU and GPU measurements. Game, build, desktop, render, focus and power transitions are tracked separately.
- Hitch episodes with raw counts, total slow time, worst frame, and time-normalized comparisons. Added a bounded trace and a read-only replay example.
- Observe, Smart control, V14 mode and Safe mode. Optional RTSS background and render caps use a second recovery journal and honor tighter existing limits.
- Reversible 100 MHz comparisons across matched sessions, smoothness vetoes and a local 20-second forecast measured against the recent trend.
- User-level dashboard and sign-in task. Device protection and recovery use separate operations. New Victus Monitor and Victus Safe Mode shortcuts.
- The installer and hardware integrations require a trial on Windows. See the V15 validation notes.

## 14.0.0 • Game-specific CPU control and frame timing

- Choose Efficiency, Balanced, Performance or Heat only per game. Apply the optional, reversible Far Cry 5 preset from Game tuning with games closed. Existing FPS targets remain intact until a change is requested.
- Check measured demand during recovery as well as normal play. Wait for a minute of stable readings, test 100 MHz steps, undo unsuccessful increases and remember failed trials. Throttling and thermal limits take priority.
- Start eligible sessions at an efficient cap learned from matched workloads. Keep the saved restore settings separate from the temporary cap.
- Flag evidence of a lower FPS limit without changing it. Compare lows and hitch counts for estimated play against the full session and save adjacent readings in `last-hitches.json`.
- Keep older reports readable. The optional read-only history check and regression tests are described in DEVELOPMENT.md.

## 13.3.1 • Switches that say what they do

- Keep awake, Protect sleep and the wake-shortcut switch return to their
  previous position and explain why when settings.json cannot be saved.
  Before, the change showed but was lost on the next start.
- Sensors shows when the running game's Companion policy keeps a tool
  closed although its switch is on, and when a switched-off tool stays open
  because Victus did not start it. Game tuning explains when RTSS starts
  only on demand.
- Changing Companion policy during play starts or closes tools at once.
  Other per-game preferences still apply from the next session.
- Adaptive and Windows notifications on Game profile say they still need
  Save, and saving says whether the running game keeps its profile.
- Turning Auto CPU off lists the tools and OMEN that still start with games.
  A paused Auto (CPU settings changed by another program) is notified once
  and says how to resume.
- OMEN mouse clicks, Check and Test report that OMEN is busy instead of
  ignoring the click.

## 13.3.0 • OMEN fan curve and automatic cooling

- Confirm Performance and Manual on AC, enable Dynamic fan curve only when
  clearly unchecked, then confirm the combined settings twice.
- Restore Balanced and Auto after the last managed game. Retain the recovery
  record until both settings are confirmed.
- Attempt recovery if the thermal check fails after entering Performance.
  Explain the failure even after a successful recovery.
- Include fan checks in Test both modes, manual synchronization, the Arabic
  and English interface, and the events log. Preserve stored game settings,
  the existing switches and the user's fan curve.

## 13.2.2 • OMEN mouse clicks and Afterburner startup

- Use ordinary mouse clicks for device navigation and power modes when the
  saved visible-click permission is enabled. Check progress at each step.
- Distinguish a two-click test from a general successful OMEN mode test.
- Verify that Afterburner remains open and allow one delayed shell retry
  after an early exit. Log exit status when Windows provides it.
- Preserve game settings, frame rates, language and saved switches.

## 13.2.1 • OMEN startup timing

- Allow up to 40 seconds to obtain the first readable mode, including device navigation.
  A slow launch leaves at least 15 seconds for the request and confirmation.
  The worker returns as soon as it confirms the mode.
- Log when the mode first became readable. Tell the user when no switch was sent
  because the selection did not stabilize.
- No changes to game profiles, frame limits or fan settings.

## 13.2.0 • Arabic and English

- The Control Center, installer and uninstaller open in Arabic by default.
  The language button changes the interface immediately and saves the choice.
- All twelve pages support right-to-left layout, including controls, lists,
  menus, scroll regions and the game name input. The tray menu uses the same language.
- Game settings, the saved FPS cap, external applications and all automation
  policies keep the behavior of 13.1.1. Diagnostic logs retain their original text.

## 13.1.1 • OMEN startup and switching

- Recheck the HP window after a splash screen closes. Wait for the Power Mode
  buttons when the tile image loads first. Retry with newly available controls
  if the requested selection has stayed unchanged.
- Verify the result twice and report conflicting readings or an unchanged tile.
  Keep the original Performance error after confirming Balanced. The OMEN
  page now shows its own on/off state.
- Add a separate, optional foreground tap for HP versions that ignore the
  background actions. The new setting defaults to off on installation and upgrade.
- Retain existing game profiles, FPS settings, history and the Balanced recovery record.

## 13.1.0 • Optional OMEN Gaming Hub automation

- Request Performance during listed games on AC and Balanced after the last
  one closes. Run the transition independently of Auto CPU and helper settings.
- Verify the HP application identity and selection, and recover interrupted
  Balanced requests. Add a read-only check, a two-mode test and event details.
- Label OMEN sessions separately. Compare PresentMon with adjacent active RTSS
  frame windows and flag persistent disagreements without adjusting the FPS cap.
- Keep existing games, CPU settings, saved FPS goals and session history.

## 13.0.0 • Game tuning and session review

- Configure target FPS, frame generation labels, graphics context and companion
  policy per game. The default target is 90 FPS.
- Add temporary, verified per-game RTSS limits with restoration on game exit
  and recovery after interruption. Preserve lower caps and user edits.
- Learn CPU efficiency from paired loads, power, FPS, smoothness and heat.
  Keep independent trial records for each frequency.
- Process available RTSS frame intervals. Show coverage, lows, hitch duration
  and nearby sensor conditions. Distinguish brief and sustained VRAM pressure.
- Compare sessions with matching settings and save a local text summary.
  Existing reports, game library and tray startup remain available.

## 12.10.1 • Start game tools in the tray

- HWiNFO, MSI Afterburner and RTSS start with their initial window hidden when
  launched by Victus. A temporary check catches delayed main and sensor panels.
- Right-click the Victus tray icon to show a managed tool. The startup check
  stops when you use Show, when shutdown begins or after 12 seconds.
- The existing game list, startup switches, GPU settings and close delay are unchanged.
  Copies that were already running remain under your control.

## 12.10.0 • Game tools

- The Sensors page now manages HWiNFO, MSI Afterburner and RTSS across the entire
  game list. Their lifecycle is independent of the CPU profile. Each new GPU tool has
  a switch. Existing HWiNFO start choices and game-specific settings are preserved.
- Start each missing helper once. Keep a handle to the exact process. Leave earlier
  copies alone. Use the first game's restore delay after the last game closes.
- The Sensors page shows discovery, current state and shutdown problems. Rescan tools
  retries manually. An optional forced exit for hidden MSI and RTSS is off by default.
- The visible dashboard can show live RTSS FPS without a temperature source. It
  checks the executable name, process ID and freshness and keeps missing sensors blank.
- Fresh installs and library resets include AC Odyssey and RE8. Existing lists stay intact.
  No third-party executables, GPU tuning commands or external profile changes are included.

## 12.9.0 • GPU measurements and game FPS

- Overview now shows RTX core voltage, clock and watts. Health shows the mean core and
  effective clocks and the clock actually observed at the most common high-load voltage.
- Session reports separate all samples from those at 90% GPU load or higher. They include
  memory clock, memory junction temperature, power and thermal limit shares when measured.
- PresentMon must identify the session game. Other processes, including dwm.exe, never
  supply game FPS. The optional read-only RTSS fallback verifies both PID and executable.
- FPS per watt uses simultaneous samples. The report keeps sample counts by source and
  distinguishes per-window frame metrics from a whole-session frame percentile.
- The CPU controller, game profile settings, power plan, sleep guard and GPU settings
  are unchanged. Existing settings and reports remain readable.

## 12.8.0: a game not in the library

Auto applies profiles only to the games you list, by their EXE names. A new game you had not
added ran at the global settings, without its profile and without the adaptive engine.

- **The app notices a possible game.** While Auto waits for a listed game, on AC, it looks
  every 5 seconds at the program in front. When one fills a screen (full screen or a
  borderless window) and keeps the GPU's 3D engine 40 % busy or more for a minute without a
  break, the log names it, and its name goes into the Games page's box with "press Add
  name". The first time ever for that program, a quiet Windows notification says so too;
  clicking it opens the Games page.
- **Nothing changes until you add it.** A guess never applies a profile; once added, the
  game uses the global profile, or its own if you make one, and the engine learns it from
  its first sessions.
- **What it leaves alone:** browsers, video players, PowerPoint, OBS, Discord, Steam and
  Epic's launchers, and Windows itself; a program that hardly uses the GPU (video uses its
  decoder, not the 3D engine); each program is named once per run of the app.
- The GPU's use comes from Windows' own counters (GPU Engine, by process), read only while
  something fills the screen and no listed game runs; HWiNFO is not needed.
- Tested in Wine: see DEVELOPMENT.md. 160 tests.

## 12.7.1: play counted on the GPU's average, and probes that keep failing wait longer

The first two sessions with 12.7.0 (57 and 92 minutes of Red Dead Redemption 2) went as
planned: 14 and 3 changes instead of 92, 2 % and 0 % of the time at the minimum cap, a cap
of 3.0 and 3.1 GHz on average. The second held 3.1 GHz for its first hour without a cut;
then the probe of 3.2 GHz throttled within 90 s (92 °C) and the cap went back. Two things
were wrong:

- **That throttled reading was not counted as play.** A reading counted as play when the
  GPU drew 30 W or more in it. But a throttled CPU starves the GPU for that moment: its
  power dipped under 30 W just then, and the only throttled reading of the session dropped
  out of what the safe cap learns from. Readings that throttle were the ones most likely to
  be left out. Play is now judged on the GPU's 20-second average, as the engine reads it: a
  dip stays in, and a pause still leaves within half a minute. Without the GPU's power,
  every reading counts, as for the engine's waits.
- **The probe would have come back an hour later.** 3.2 GHz had throttled in 12 of about
  1100 play readings, and 3.1 GHz and below in none of 2365 (under 0.01 % likely by
  chance): each try cost a 92 °C burst to learn what was known. Each probe that brings a
  burst now doubles the play before the next one: an hour, then two, then four at most, in
  the session and in the next ones. Each report keeps its probes (`Probe`: the cap, the
  tries, how many brought a burst, whether one held its hour); one that holds its hour, or a
  new safe cap, starts the waits over. The session start says so: "3.2 GHz is tried after 2
  hours of play without a short burst (its last try brought one)".
- Tested in Wine with the user's reports: see DEVELOPMENT.md. 158 tests.

## 12.7.0: throttling, not the GPU's heat

The next long Red Dead Redemption 2 session, with 12.6.0 (2 h 51 min), throttled less: 3 of
2051 readings, all at 3.2 GHz, up to 94 °C, 85 °C at the 95th percentile. But the engine was
busy for nothing:

- In hot scenes the GPU drew 87 W and held the CPU's three-minute average at 81 to 82 °C at
  every cap. The 20-second average crossed the 83 °C safety line every couple of minutes,
  and the engine cut 29 times (92 changes in all), 28 of them to 2.9 GHz or lower: 13 % of
  the session at the minimum cap, the speed given back in between.
- While the game played, the CPU package drew 19 to 21 W at every cap from 2.8 to 3.5 GHz,
  in every session. Those cuts cooled nothing.
- The safe cap's hour-long probe of 3.3 GHz started after 55 minutes of a paused game, and
  a burst at 3.3 GHz (91 °C) 25 minutes later brought it back.
- Learned from every reading, the next session would have started at 3.3 GHz: the paused
  hour's cool readings made it look safe. And the measure would have risen to 0.22 °C per
  100 MHz, close to the quarter degree where cuts count again.

What the cap did change was throttling in a burst: in those hot scenes 3.2 GHz throttled 3
times in about 150 readings, and 3.1 GHz and below never, in about 600.

- **Throttling cuts, not the GPU's heat.** Where cuts buy little, once a limit is in force
  (the safe cap, or a burst's) and the cap is at or below it, a 20-second average between
  the safety line and the owner's ceiling (5 to 7 °C above the target: 83 to 85 °C with
  78 °C) no longer cuts. A lower cap would not cool it.
  - A throttled reading cuts 100 MHz when the average is at the safety line or throttling
    is sustained, and as a burst takes the limit 100 MHz lower. The limit may now go down to
    500 MHz below the profile's cap (300 before), so a burst at the safe cap can still take
    it lower.
  - The ceiling cuts at once, 100 MHz every 10 s while it lasts, and a 98 °C spike as
    before. The comfort loop's cuts stay off there.
  - After a pause, the hold resumes under the ceiling with throttling under 5 %.
- **Learned from play only.** Each report now also keeps its per-cap readings while the GPU
  drew 30 W or more (`ByCapPlay`), and the safe cap and the measure use only those. For
  older reports, the caps where the GPU was busy in at least half of the readings.
  - The safe cap keeps the same standard (at most 1 in 500 throttled, by more than chance),
    on the readings at the cap and below, against those above. For Red Dead Redemption 2
    that is 3.1 GHz: none of 781 readings at 3.1 GHz and below throttled, and 12 of 1083 at
    3.2 GHz and above did (0.14 % likely by chance).
  - The measure: 0.07 °C per 100 MHz (within 0.20), 3502 readings in 5 sessions. Cuts still
    buy little.
- **Waits count play.** The 15 minutes after a burst and the safe cap's hour count only time
  with the GPU busy (or its power unknown), and the times shown move on while the game is
  paused.
- **No comfort cut at a pause.** Where cuts buy little, the comfort loop cuts only while the
  20-second average is above the target too. At 11:23 in that session, the three-minute
  average the GPU's heat had left behind cut 100 MHz with the CPU at 69 °C and cooling, and
  the speed came back 30 s later.
- **Replayed on that session's log:** of the 29 safety cuts, 4 would have come under these
  rules, three on throttling (10:34:43, 10:38:39, 11:01:16) and one at the ceiling
  (13:17:36). The other 25 were the GPU's heat.
- **Closed-loop simulations,** eight one-hour sessions each, against 12.6.0:
  - hot scenes (the GPU holding the CPU near 80 °C), both from a learned 3.2 GHz, with
    bursts 3 °C lower per 100 MHz: mean cap 2955 to 3021 MHz, time at the minimum 29 to
    4 %, changes 62 to 18, throttling 0.18 to 0.17 %, readings of 94 °C or more 109 to 112;
    without bursts: 2978 to 3049 MHz, 25 to 3 %, 58 to 15 changes, the same throttling;
  - hot scenes with bursts that depend little or not at all on the cap: 41 and 36 MHz
    more, a third to a half of the time at the minimum, and a little more throttling (0.55
    to 0.62 %, 1.57 to 1.74 %), which the time at the minimum had bought by cooling the CPU
    a few tenths of a degree;
  - a lighter GPU load, where throttling follows this laptop's fitted curve: 27 to 39 MHz
    less where there are bursts (the limit goes deeper), with less throttling (1.43 to
    1.39 %, 1.83 to 1.65 %, 2.16 to 2.05 %) and less than half the changes; 7 MHz more
    without.
- **What you see:**
  - the status line: "cap held: the GPU's heat holds the CPU at 84 °C, and a lower cap would
    not cool it (CPU 20 W, GPU 87 W)";
  - the summary: "the GPU's heat held the 20 s average 5 to 7 C above the target in 44% of
    the session, and the cap stayed: a lower one would not cool it";
  - limits say "until about 11:28" and "15 min of play";
  - the Health card: "The GPU drew 81 % of the power, so the engine cuts for throttling, not
    for the GPU's heat. 3.2 GHz and above throttled in 12 of 1083 readings, 3.1 GHz and
    below in none of 781: sessions start there."
- Tested in Wine with the user's real reports: see DEVELOPMENT.md. 156 tests.

## 12.6.0: every burst counts, and each game starts at its safe cap

The next Red Dead Redemption 2 session, with 12.5.2 (38 minutes), went worse than the one
before: throttling in 2 % of the readings (8), up to 97 °C, 87 °C at the 95th percentile, and
the Health alert. The limit after a short burst let the speed back too soon:

- 65 s after the first burst a second one came at 3.3 GHz (97 °C, throttled). The hold was
  still paused, and only the cut that paused it counted.
- Two more came while the three-minute average stood at 79.6 and 80.3 °C, just above the
  1.5 °C mark (the GPU's heat keeps it near there in heavy scenes), so they did not count
  either.
- The limit lifted on time, and bursts came back at 3.5 and 3.4 GHz.

Over both sessions with per-cap throttling, readings at 3.2 GHz or less never throttled (815)
and 9 of 577 at 3.3 GHz or more did. The owner's rule is 80 °C to work at and nothing above 85.

- **Every burst counts**, where cuts buy little: the safety cut that pauses a hold, and one in
  a pause 30 s or more after the last, whatever the three-minute average. A cut 10 s after
  another is the same burst, still in the 20-second average.
- **Each game starts at its safe cap.** From the per-cap throttling of a game's earlier
  sessions (12.5.0 and later), the engine finds the highest cap with ten minutes of readings
  and no more than 1 in 500 throttled, where the caps above it throttled more, and by more
  than chance (Fisher's exact test, 1 %). For Red Dead Redemption 2 that is 3.2 GHz: none of
  its 678 readings throttled, 9 of 577 at 3.3 GHz and above did (0.09 % likely by chance).
  - The session starts there, never more than 300 MHz below the profile's cap.
  - After an hour without a short burst it tries 100 MHz more, and a burst there brings it
    back for another hour.
  - Only where cuts buy little; the profile's cap itself never changes.
  - After the first of those sessions alone there was none: one throttled reading is no
    evidence.
- **The measure compares within each session.** Pooled across sessions, a warmer afternoon
  read as the doing of the caps it ran at. With the fourth and fifth sessions, Red Dead
  Redemption 2's measure went from 0.10 to 0.24, then 0.29 °C per 100 MHz, past a quarter of
  a degree, so the next session would have cut as usual: down toward 2.8 GHz in heavy scenes,
  for little cooling. Compared within each session it is 0.08 (within 0.20), and cuts still
  buy little. For one session the two measures are the same.
- **The minimum-cap notice waits a minute.** A burst's cut can land on the minimum cap with
  its throttling still in the average, and "CPU still throttling at the minimum cap, check
  the cooling" came at once. Now it needs a minute there.
- **Replayed on that session's log:** the second burst would have taken the limit to 3.2 GHz
  for 30 minutes, to the end of the session, so the later bursts at 3.3, 3.4 and 3.5 GHz
  would have met 3.2 GHz instead, where the session before never throttled. From the next
  session on, the start is 3.2 GHz.
- **Closed-loop simulations,** eight one-hour sessions each, where cuts buy little:
  - throttling only near 97 °C and steeply, as in this laptop's last sessions, with bursts
    3 °C lower per 100 MHz: 3.2 GHz learned; starting there, throttling 0.19 % to 0.04 %,
    readings of 94 °C or more 61 to 23, changes 14 to 8, for 98 MHz of mean cap;
  - where throttling does not depend on the cap: nothing learned, nothing changed;
  - bursts only 1 °C lower per 100 MHz: 3.2 GHz learned at first, but once sessions start
    there it throttles too, and the next measure finds no safe cap. The learning undoes
    itself where it buys little.
  - Counting every burst costs 16 to 24 MHz against 12.5.x where there are bursts (nothing
    without), with 2 to 6 fewer readings of 94 °C or more.
- **What you see:**
  - the log at a session's start says what was learned and where the session starts;
  - the status line shows "learned from earlier sessions: up to 3.2 GHz until ...", or
    "trying" for the step above;
  - the summary: "started at 3.2 GHz, the highest cap that did not throttle in earlier
    sessions";
  - the Health card: "3.3 GHz and above throttled in 9 of 577 readings, 3.2 GHz in none of
    678: sessions start there."
- Tested in Wine with the user's real reports: see DEVELOPMENT.md. 153 tests.

## 12.5.2: the screen stays off while you are away

A user left the laptop with the screen off and came home to find it on. Their logs showed
why. On two evenings the guard ended exactly 15 minutes after the screen went off
("Restoring mouse: session changed"), when Windows locked the session, as it does a set time
after the screen goes off when it asks for sign-in after you have been away. A lock ended
every guard ("fail-open"), so the USB mouse came back on and the display timeout went back to
never on AC. Hours later Windows logged "exiting Modern Standby, Reason: Input Mouse" (a
wireless mouse can send a signal by itself), and the screen stayed on until the user
returned.

- **A lock no longer ends the guard**, when a key on the lock screen can end it: with
  **Wake only with Ctrl+Alt+F9 or F12** on and the keyboard's desktop readable, as on that
  laptop. The mouse stays off, the screen dark and the brightness at 0. Otherwise a lock ends
  the guard as before.
- **You are never shut out.** On the lock screen no program hears keys, the shortcut
  included. A key or the touchpad there lights the screen, and with input in the last 5 s
  the guard ends (12.0.6). If the lock screen lights twice within two minutes without input
  the program can see, that is taken as you too, and the guard ends.
- Unlocking, signing out, a remote session and every other session change still end it.
- The log names each session change: "Session locked while the screen is off ... the guard
  continues", "Restoring mouse: session unlocked".
- Tested in Wine with a fake lock screen: see DEVELOPMENT.md. 148 tests.

## 12.5.1: closing the window no longer leaves it on the taskbar

A user saw the window go to the taskbar when closed, instead of into the notification area.
Closing hides the window only while the app's notification-area icon is there; without it,
the window waits minimized on the taskbar so the app stays reachable. The icon goes missing
when the sign-in task starts the app before the taskbar is ready, the likely case here: the
add fails, and the taskbar's "TaskbarCreated" message, which says when to add icons again,
never comes in, because Windows keeps messages from programs that do not run as
administrator (the taskbar) out of the windows of programs that do (this one) unless they
are let in.

- The window lets "TaskbarCreated" in (`ChangeWindowMessageFilterEx`), so the icon also comes
  back after Explorer restarts.
- A missing icon is tried again every 3 seconds until Windows takes it. An add that Windows
  answered late but carried out is recognized (the icon can then be changed).
- Once the icon is in, a window that waits minimized for it moves there, and the log says
  after how many tries.
- Closing the window, the tray menu and the rest are unchanged. In Wine, with a test hook that
  keeps the taskbar from taking icons for 8 seconds: a close left the window on the taskbar,
  and three tries later it was in the notification area.

## 12.5.0: short bursts, and no cut on an old throttling moment

The first Red Dead Redemption 2 session with 12.4.0 (69 minutes) did what 12.4.0 promised:
half as many changes a minute as the session before (31, against 100 in 114 minutes), a mean
cap of 3.44 GHz against 3.11, never at the minimum. But throttling went from one reading in
two hours to ten (1.2 %), and the hottest reading from 93 to 96 °C. Each was a short burst:
the CPU jumped to 94 to 96 °C for a few seconds while the three-minute average was
comfortable (67 to 78.5 °C). In the heavy last 25 minutes five came in 11 minutes at 3.5 GHz,
and none in 15 minutes at 3.0 to 3.4 GHz in the same scenes. The cap hardly moves the
average in that game (the GPU's heat does), but it seems to set how high a short burst
peaks; and the owner of this laptop works at 80 °C and wants nothing above 85.

- **A limit after a short burst.** When a safety cut breaks the hold while the
  three-minute average is comfortable (at most 1.5 °C above the target), it counts as a
  short burst: speed comes back only to 100 MHz below the cap where it happened (3.4 GHz
  after a burst at 3.5), and a burst under that limit takes it another 100 MHz lower, never
  more than 300 MHz below the profile's cap. After 15 minutes without a burst the limit
  rises 100 MHz; after a second burst within the hour, 30 minutes; from the third, 60. Heat
  that stays is still the three-minute average's job, and games where cuts work as usual
  (no hold) are not affected.
- **No cut on an old throttling moment.** After a hold paused, a further cut on the
  throttling share needs a new throttled reading. Twice in that session the hold lost 400
  and 500 MHz within 25 seconds, the last cuts on the fading tail of one throttling moment.
- **Replayed on that session's log**, if 3.4 GHz stays free of bursts as it did there: two
  bursts instead of six, 7 changes instead of 31, and the same mean speed (3.43 GHz against
  3.44), as the engine spent minutes at 3.2 or 3.3 GHz after each cut anyway.
- **Closed-loop simulations** of that game's plant (the GPU's heat, the hold on), an hour
  with a burst every five minutes, eight runs each, against 12.4.0:
  - where a burst peaks 3 °C lower for each 100 MHz less: 41 % fewer readings of 94 °C or
    more, 16 % less throttling and 44 % fewer changes, for 115 MHz of mean cap;
  - 1 °C lower for each 100 MHz: 21 % fewer of those readings and 5 % less throttling, for
    113 MHz;
  - bursts that do not depend on the cap: nothing gained, for 120 MHz; without bursts,
    36 MHz (the plant's own scatter pauses the hold now and then);
  - the simulations where cuts work as usual give the same results as 12.4.0.
  How much less a burst peaks at a lower cap is what that session could not measure, so:
- **Reports keep each cap's highest CPU reading and its throttled readings**, and the log's
  "by cap" part shows them. The next sessions show whether 3.4 or 3.3 GHz keeps bursts away.
- The session summary counts the bursts and the share of the session under a limit. The
  status line shows the limit and until when, and the log tells each burst, each lower
  limit and each rise. The Game profile page and the Health card say it in one line.
- **"Cuts buy little" stays measured.** With that session added, Red Dead Redemption 2's
  measure went from 0.10 °C per 100 MHz within 0.14 to 0.10 within 0.17: the same estimate
  with a wider range, as a session run by the engine puts its lower caps in its hottest
  moments. The rule asked for "surely under a quarter of a degree", so the next session would
  have cut as usual again; in a test with that data, one burst took the cap from 3.4 to
  2.9 GHz, and it stayed there. Once a game's measure said cuts buy little, it now takes the
  estimate itself reaching a quarter of a degree to undo it, for the engine and the Health
  page alike; the log says when the earlier measure was kept.
- **HWiNFO starting is no fault.** HWiNFO shares its readings 6 to 10 s after it starts on
  this laptop, and every session's log began with "turn on Shared Memory Support". In
  HWiNFO's first minute (its process's age, or the time since this program started it) the
  log now says it is starting, and the session summary leaves those readings out. A real
  fault (a layout it cannot read) is still told.
- `v124` (tests only) runs the engine of 12.4.0, for the comparison. 147 tests.

## 12.4.0: smart in battles, the same target

A battle heats the CPU for a minute or two, and that is when its speed matters most; what
wears a laptop is heat that stays. The engine before held the target on a 20-second average,
so it cut within seconds of a heavy scene: in the middle of the battle. It kept the
temperature well, often under the target.

- **The target on a three-minute average.** 1.5 °C above the target on a three-minute
  average, the engine cuts 100 MHz (200 MHz from 3 °C), at most once a minute and after a
  minute of readings; the log calls it "warm". For its first three minutes the average is
  the plain mean of the readings, so the first one does not weigh for minutes. A battle of
  a minute or two keeps its speed; heat that stays is brought down.
- **Safety stays immediate**, on the 20-second average and sized to the error as before:
  five degrees above the target, throttling in 10 % of readings, or a 98 °C reading.
- **Speed comes back as before**, 100 MHz every 30 s when the 20-second average is 2.5 °C
  under the target, unless the three-minute average is still 1.5 °C above it.
- **Closed-loop simulations of this laptop**, an hour with a two-minute battle every ten
  minutes, eight runs each, against the engine before:
  - where throttling is rare, as in this laptop's recent sessions: 35 to 250 MHz more
    during battles and 50 to 170 MHz more on average, 32 to 45 % fewer changes; the mean
    0.1 to 0.7 °C warmer and still under the 78 °C target (the engine before kept it 0.7
    to 2.7 °C under), and throttling 0.1 to 0.4 points more;
  - where throttling is common (the plant fitted on the first sessions): the same within
    0.1 °C, as throttling decides.
- The log and the status line show the three-minute average beside the 20-second one. The
  Game profile page says in one line how the engine works.
- One of the Go program's engine tests pinned the cut at once between 1.5 and 5 °C above
  the target; it now pins the comfort cut after a minute. `legacy` (tests only) runs the
  engine before, for the comparison.

## 12.3.1: nothing asked of the NVIDIA driver while you play

After updating to 12.2.1, a user noticed the frame rate drop twice, for a fraction of a
second, in a heavy battle. From 12.2.0 the program had asked the NVIDIA driver, during play,
why the GPU held its clocks and how much of its video memory was in use: every 5 s in
12.2.0, every 30 s in 12.2.1, and it opened the driver's library at the start of each
session. On current drivers such monitoring calls can take tens of milliseconds now and then,
and frame drops from monitoring tools are reported (HWiNFO's author advises turning off the
GPU power sensors when they show up). Whether these calls caused those two drops cannot be
told from here; they are gone now, so they cannot cause one.

- **The GPU's limits and video memory come from HWiNFO's readings**, which it takes anyway:
  "Performance Limit - Power" and "- Thermal", "GPU Memory Allocated" and "GPU Memory
  Usage", at every 5-second reading instead of every 30 s. The program makes no calls into
  the NVIDIA driver while a game runs.
  - Measured under Wine with a stand-in driver library that logs each call: a two-minute
    session called it 13 times with 12.3.0 (open, then two calls every 30 s, close) and not
    once with 12.3.1, and its report still had the GPU's limits and video memory.
- The NVIDIA library is now used only by the setup check and Check sensors: the automatic
  checks wait while a game or a full-screen window is in front, and the others run when you
  open the System page or press a button.
- The Windows-sensor fallback (a calibrated thermal zone, when HWiNFO does not share) no
  longer reads the GPU through the driver either: the report then has no GPU readings.
- Hardware slowdowns of the GPU are no longer counted, as HWiNFO does not show them. They
  were 0 % in every session on this laptop.

## 12.3.0: what a cut buys

From your own data: in a two-hour Red Dead Redemption 2 session the engine changed the cap
100 times, while the CPU's temperature followed the scenes and the GPU's heat more than the
cap. This version measures what a cut buys, and holds where it buys little.

- **Cuts that buy little (adaptive engine).** At the start of a session, the game's earlier
  session reports give what 100 MHz of cap bought, compared at the same GPU power: a weighted
  fit of the CPU's temperature over the caps, with the GPU's power standing for the scenes
  (the engine cuts when it is hot, so heavier scenes sit at lower caps). In that session each
  100 MHz bought 0.1 °C and 0.2 W, with the GPU drawing 81 % of the power of both. Where each
  100 MHz bought less than a quarter of a degree (two standard errors included) and the GPU
  drew two thirds of the power or more, the cap holds while the GPU makes most of the heat
  (the CPU package under a third of the power of both, the GPU at 30 W or more), and gives
  back speed it took, 100 MHz a minute. Five degrees above the target, sustained throttling
  or a 98 °C reading pause the hold and the engine cuts as before; it resumes a degree lower
  and below half that throttling. A game without that measure, or where cuts cool, runs as
  before. The log says what was measured at the start of each session, and each pause.
  - First tried and dropped: judging the engine's own cuts after a minute. Readings scatter
    about 4 °C and scenes move the average more than the cuts, so in closed-loop simulations
    the verdict was the same, about one time in six, where cuts cool well and where they do
    not.
  - Closed-loop simulation of this laptop: where the CPU follows the GPU's heat, 77 changes an
    hour fell to 11 and the mean cap rose from 3.19 to 3.47 GHz for 0.2 °C; where cuts cool
    (about a degree per 100 MHz), the measure came out 0.7 to 0.9 and nothing changed.
- **Health: what each cap buys.** The card measures what 100 MHz bought at the same GPU
  power, the GPU's share of the power, and whether the engine holds in this game. Frames are
  claimed only where HWiNFO measured the game's FPS; otherwise the head says the GPU set the
  pace, not "no frames lost".
- **Which process HWiNFO followed.** When the free HWiNFO's PresentMon followed another
  program than the game (dwm.exe, the one with the most frames), the session report keeps
  its name, and the log, the last-session card and the cap card say so.
- **Small shares as counts.** One throttled reading in 1369 reads "once in 1369 readings"
  instead of "0 %", and marks the session only from 1 % (from 10 %, worth a look). The
  session summary in the log does the same for throttling and missing temperature data.
- **Cooling per watt of both.** Cooling over time divides each temperature's rise by the
  power of the CPU and the GPU together, which share the cooling; before, the CPU's figure
  was set against its own power and followed the GPU's heat.
- **Alerts after a session.** What the Health page points out is also told after a session,
  never during one, in a notification without sound: the cooling a tenth warmer per watt,
  the GPU slowed by heat or a hardware signal in 5 % of busy readings, video memory 95 % full,
  a hot spot 20 °C above the GPU, the CPU throttling in 1 % of readings. Each is told once,
  again only after it cleared (health-alerts.json keeps what was told). The profile's
  Notifications option covers them too.
- **System: optimizations for windowed games.** A 15th row: Windows' flip model for DirectX 10
  and 11 games in a window or a borderless window (SwapEffectUpgradeEnable in
  DirectXUserGlobalSettings; "Windows default" when it is not set, which differs between PCs).
  Save your setup again to include it.
- **The setup check waits for borderless games.** Its automatic checks also wait while any
  window covers a whole monitor, which Windows' own full-screen test misses.
- **The clock check, worded from the readings.** In every session on this laptop the
  P-cores kept to each lower cap and the E-cores kept the clock of the highest one. The
  session summary now says that ("the E-cores did not follow the lower caps") instead of
  "another tool may be overriding the cap", which stays for when both core types are above.

## 12.2.1: lighter while you play

Nothing new to look at: the program does less while you play, and shows that it does.

- **The window rests behind a game.** While another program's full-screen window covers the
  Control Center on its screen, the window no longer reads live data or the mouse list every
  2 s, and draws nothing. It refreshes at once when it is back in front. The desktop and the
  taskbar do not count as covering it.
- **Fewer calls into drivers during a session.** The GPU's strain (NVIDIA driver) and the
  battery are read every 30 s instead of at each 5-second step; over a session the shares
  come out the same. A battery that does not report its temperature is asked once a session.
- **Fewer wake-ups.** Auto's step, the window's refresh and the setup check use coalescable
  timers (SetCoalescableTimer, with a tenth of their period): Windows may run them with its
  own wake-ups, so the processor wakes less often. The guard's timers stay exact.
- **Measured at every session.** Each session report keeps the program's own share of the
  CPU (all processor threads) during the session: in events.log, and on the System page as
  "During the last game session (rdr2.exe, 1 h 12 min): 0.01 % of the CPU."

## 12.2.0: what your games cost the laptop

A new **Health** page answers, game by game, the question behind the balance of comfort and
performance: how much heat each bit of speed costs, and whether the laptop holds up over the
months. It reads only; a suggestion is shown, never applied.

- **What comfort costs.** Each session now keeps its readings per frequency cap: frames, CPU
  power and temperature, GPU power, and how often the GPU was at full load. Over every
  session of a game, the page shows a table of the caps and the lowest cap that kept the
  frames (within 3 %), with the power and degrees it saved. With one cap only, it says
  whether the GPU set the pace (a step lower is then worth a try) or the CPU did. Going down,
  it stops at the first cap that lost frames. When the GPU drew more power at a lower CPU cap,
  it says so: Dynamic Boost may have given it what the CPU left.
- **The GPU's strain**, from the NVIDIA driver every 5 s during a session: why it held its
  clocks (its power limit, normal under full load, or heat and hardware slowdowns), its
  video memory at the peak, and its hot spot where HWiNFO shows it. Heat slowdowns, nearly
  full video memory and a hot spot 20 °C or more above the GPU temperature are pointed out.
- **Cooling over the months.** How many degrees each watt adds above the temperature a
  session started from, for the CPU and the GPU, in sessions of 10 minutes or more that
  started cool (60 °C or less). The first three are compared with the last three, at least
  two weeks apart: steady, a little warmer (10 %), or clearly warmer (20 %), which points to
  dust or drying thermal paste. A small chart shows every comparable session.
- **The battery while playing**, over the last 10 sessions of every game: the charge, how
  much of the time it was full and plugged in, its temperature where the battery reports it,
  and its full-charge capacity across the months.
- Session reports keep these as well, and the last 300 are kept (12.1.0 kept 60); reports
  from 12.1.0 still read. The log line of each session has them too.
- The System page's battery reading moved to a module shared with sessions; with no battery,
  the row says "No battery".

## 12.1.0: your setup checked, every game session reported

From a list of optimization ideas, only what measures and changes nothing was taken. NVIDIA
App settings (DLSS, frame limits, Smooth Motion), the GPU's voltage and power limits, game
settings, services, the registry, memory, BIOS, the EC and the fans are left alone.

- **System page: your setup, checked.** A new page lists 14 facts, read the way Windows and
  the NVIDIA driver report them:
  - the screen: resolution; refresh rate, and the highest it offers at that resolution;
    scaling as it is now (GetDpiForMonitor, not the value from sign-in); and the adapter
    that drives it (the NVIDIA GPU in Discrete GPU mode);
  - the GPU, through nvml.dll: driver version; Resizable BAR (on when BAR1 is as large as
    the video memory); the PCIe link (the most it runs at is compared; the current link
    drops when the GPU idles, and is only shown);
  - Windows: hardware-accelerated GPU scheduling, Game Mode and TRIM (the registry values
    Settings and fsutil read); memory compression (whether Windows runs its Memory
    Compression process); the page file; the active power plan;
  - battery wear (full charge against design capacity, and cycles), for information only.
- **Save as my setup** keeps what a fresh check reads in setup-baseline.json. Checks run a
  minute after the program starts, every 6 hours, when the page opens, and on **Check
  now**, each on a thread of its own. Automatic checks wait while a listed game, a
  full-screen program or the sleep guard runs, or the screen is off, because a game may set
  its own display mode.
- **A change is told once, and never undone.** A change is looked at again 2 minutes later
  and reported only if it is still there: one line in events.log and one notification. Its
  row shows the value you saved beside the new one, and a dot marks System in the
  navigation. When it goes back, the log says so. If you made the change yourself, save
  your setup again. A fact that cannot be read shows as Unknown and never counts as a
  change.
- **A report for every game session.** When a listed game closes, its readings give:
  - CPU and GPU temperature (mean, 95th percentile, maximum);
  - CPU package and GPU power, and FPS per watt of the two;
  - FPS (mean, median, lowest reading) and throttling;
  - what set the pace: the GPU (95 % load or more for most of the session) or a frame cap
    (FPS steady within 3 % below full GPU load);
  - a verdict from the 95th percentiles: comfortable up to 80 °C for the CPU and 75 °C for
    the GPU, worth watching up to 90 °C and 82 °C, worth a look above.

  The Games page shows the selected game's last session, events.log every number, and
  session-reports.json keeps the last 60. A session needs a minute and 10 readings. For
  this, sessions with a fixed profile now read HWiNFO's shared data every 5 s when HWiNFO
  shares it, and HWiNFO's "GPU Power" (or "Total Board Power") is read for the GPU.
- **This program**: on the System page, the program's own CPU use (an average since it
  started, across all processor threads) and memory, as Windows measures them.

## 12.0.7: when Windows lights the screen, it shows nothing

On the laptop, a key press still lit the screen while the key lock swallowed the key. Windows
does that by itself, before any hook sees the key, and turns the screen off again about a
second later; some USB devices and the charger do the same. No program can stop it. So with
**Wake only with Ctrl+Alt+F9 or F12** on, what Windows lights is now dark:

- **A black layer** covers every screen from the first display-off until the guard ends. It
  sits on top of other windows, takes no focus and hides the pointer. It has a thread of its
  own, apart from the hooks, so a slow window operation cannot hold up keys. It is under the
  same watchdog as the hooks: if the program stops answering for 5 s, the layer goes, so a
  hung program never leaves the screen black.
- **Brightness 0.** At the first display-off, the display brightness of the active power plan
  (on AC and on battery) is saved to display-timeout.json and set to 0. This uses
  PowerWriteACValueIndex and PowerWriteDCValueIndex, the way Microsoft asks programs to change
  the brightness. It goes back with the display timeout, before the screen is woken for you.
  After a crash it goes back at the next start; if the file was lost, a 0 % beside a 1 s
  display timeout is set to 50 %.
- So a key, the cooling pad or the charger lights a black screen at the lowest backlight for
  about a second.

## 12.0.6: the shortcut always wakes the screen

With **Wake only with Ctrl+Alt+F9 or F12** on, the shortcut must never be taken for a stray
key, and the screen must come on when it ends the guard.

- **Ctrl and Alt count however they were pressed.** Pressed before the screen went off, they
  reach Windows before the lock starts. The lock now asks Windows whether they are held
  (GetAsyncKeyState); 12.0.5 knew only the keys it had swallowed itself, and swallowed F12 as
  a stray key. An extra Shift or Windows key no longer spoils the shortcut, and the order
  does not matter: F12 first, then Ctrl and Alt, wakes on the last press.
- **The screen is turned on for sure.** SC_MONITORPOWER -1 alone often leaves the screen dark
  since Windows 8. Now a one-pixel software pointer move there and back goes with it
  (software input passes the lock), and the display idle timer is reset. The screen's state
  is then checked every 0.6 s, and the wake sent again while it still reports off, for up to
  3.6 s; the log says "Screen on (...) after N tries". The display timeout is written back
  before the slower removal of display-request overrides.
- **Ctrl+Alt+F9 never turns the screen off when you meant to wake it.** With no guard
  running, it starts one only when the screen is on, has been on for 3 s, and no guard ended
  in the last 3 s. In the dark, or pressed twice, it only wakes the screen.
- **The key lock repairs itself.** Windows silently removes a low-level hook that answers too
  slowly. The hooks are now set again every 30 s, and the lock's thread is started again if
  it ends. RegisterHotKey stays registered as a second path, which takes the shortcut
  whenever the hooks are gone. Keys still held 10 s after waking are let go.
- **You are never shut out.** No program hears keys on the lock screen, the Ctrl+Alt+Del
  screen or a secure UAC prompt, the shortcut included (and Delete is near F12). If the screen
  comes on while one of those has the keyboard, with input in the last 5 s, the guard ends as
  it would without the setting. Locking the PC already ended a guard.
- **Every shortcut is logged**, with its path: "Shortcut Ctrl+Alt+F12 (heard by the key lock;
  Ctrl and Alt held from before the lock)", or "(hotkey)".

## 12.0.5: only the shortcut wakes the screen

New setting on the Sleep guard page, on by default: **Wake only with Ctrl+Alt+F9 or F12**.

- **Only the shortcut ends a display guard.** Keys and the touchpad no longer do, for example
  keys pressed by a closed lid or in a bag. Ctrl+Alt+F9 and Ctrl+Alt+F12 end it and turn
  the screen on, and so does Wake / restore.
- **Keys and the touchpad do not reach programs while the screen is off.** Low-level keyboard
  and mouse hooks swallow hardware input from the first display-off until the guard ends.
  They run on a thread of their own, since Windows waits for them on every key. Windows
  never passes keys that a hook swallowed to RegisterHotKey, so the hook recognises the
  shortcut itself. The releases of swallowed keys are swallowed too, also after waking, so no
  program sees a release without its press.
- **Safety:**
  - Software input (injected, for example from remote tools) always passes.
  - If the program's window thread stops answering for 5 s, nothing is swallowed.
  - Windows removes the hooks if the program ends.
  - Ctrl+Alt+Del cannot be hooked.
  - The power button still works: by default it puts the PC to sleep, which ends the guard,
    and pressing it again wakes the PC with the screen on.
- **What a key press can still do:** Windows itself may light the screen for about a second
  on a key press. Whether a swallowed key does so was not checked on real hardware. The 1 s
  display timeout, or turning the display off directly on other PCs, then turns it off again.
- Turned off, the guard behaves as in 12.0.4: any key or the touchpad wakes the screen.

## 12.0.4: the screen goes off, your work goes on

What is wanted is not Sleep but a quick screen-off while everything keeps running. 12.0.3
still had ways into a sleep on a Modern Standby PC, and could not turn the screen off while a
game or a video was holding it on.

- **The program never puts the PC to sleep.** With "keep the PC awake" on, a Modern Standby
  PC's display is never turned off directly, since that is a sleep there. 12.0.3 still did it
  7 s after setting the timeout, and from the fifth attempt after a wake.
- **No sleep while the guard is on.** "Sleep after" and "System unattended sleep timeout" are
  set to never, on AC and battery. They are saved and written back together with the display
  timeout. The keep-awake request is held from the moment the timeout is set, not only once
  the display is off.
- **Programs that keep the screen on.** A game or a video holds a display request, so the 1 s
  timeout cannot apply. If the display is still on 3 s after the timeout was set, or 4 s
  after a wake, the program asks Windows to ignore that program's display requests while the
  guard is on (`powercfg /requestsoverride PROCESS name DISPLAY`). The override is removed
  afterwards. Overrides you set yourself are left alone, and the names are saved first so a
  crash cannot leave them behind.
- **Quicker.** There is no longer a 0.7 s wait before the timeout is set. The display goes off
  about a second after the last input.
- **Up to 24 hours per guard** (8 before), so long work with the screen off is not cut short.
- **If the screen still stays on** (input, or a driver's request), the guard ends after 11 s
  with a message. It does not put the PC to sleep.

## 12.0.3: the display guard keeps a Modern Standby laptop awake, and only you end it

The program stands in for a lid sensor that does not work, so the screen must stay off until
you come back. With 12.0.2, plugging a USB cooling pad in or out still turned the screen on.

**What the laptop's events.log showed.** Since 11.10, almost every display guard ended 0 to
2 s after the display went off: "Windows suspend notification", then "display guard
released". Windows treats turning the display off directly (SC_MONITORPOWER) on a Modern
Standby PC as a request to sleep, even while a keep-awake request is held. So the PC went to
sleep, and the guard ended at the suspend. While the PC slept, any wake source turned the
screen back on with nothing guarding it, for example:
- the cooling pad;
- the USB mouse resetting when the cooling pad was plugged in;
- the charger.

Windows keeps the screen off on such wakes only when it knows the lid is closed, and this
laptop's broken sensor never tells it.

- **On a Modern Standby PC the display goes off through Windows' own display timeout.** The
  active plan's "Turn off display after" is set to 1 s while the guard is on. Windows then
  turns the display off without sleeping, and the keep-awake request keeps the PC running.
  A second after anything wakes the display without your input, Windows turns it off again
  by itself.
  - The previous values are saved in `display-timeout.json` and written back when the guard
    ends. The recovery worker writes them back too, and so does the next program start after
    a crash. If the file is lost, a timeout of exactly 1 s is reset to Windows' defaults
    (10 min on AC, 5 min on battery).
  - If the display is still on 7 s after the timeout was set (input, or a program keeping
    the screen on), it is turned off directly, which may let the PC sleep.
  - On battery, Windows may still put the PC to sleep some minutes after its sleep timeout,
    whatever keep-awake requests are held.
  - events.log lists the plan's sleep settings at each guard, to check this on the laptop.
  - PCs without Modern Standby turn the display off directly, as before.
- **No display wake ends the guard any more.** Every time the screen comes on without your
  input, it is turned off again, however often and whatever the cause. Before, the third
  unexplained wake within two minutes ended the guard. Wakes are still counted in events.log,
  with their cause when one is known.
- **The program checks that the screen went off.** If it is still on 2 s after a wake, it
  tries again after 2, 2, 3 and 5 s, then every 10 s, until it is off or you are back. Through
  the display timeout, the first three attempts set the 1 s timeout again and the later ones
  turn the display off directly. Before, one attempt was all. In case a notification from Windows is missed,
  the program also asks Windows for the display state every 20 s while the guard is on, and
  2 s after each device or charger change.
- **Input from USB devices right after a device or charger change is not you.** Within 5 s
  of a device being connected or removed, or the charger being plugged in or out, input from
  any USB keyboard or mouse is part of that change. Examples: a device reset by the change,
  or a hub's devices coming back. The laptop keyboard and the touchpad always count.
- **No mouse ends an armed guard.** A mouse that cannot be switched off (5 failures within a
  minute), or keeps coming back by itself (30 times within a minute), is left on. Its input
  still does not end the guard. Before, either one ended the guard.
- **events.log stays small.** Past 2 MB it becomes `events.old.log`, replacing the previous
  one. A display state is logged only when it changes.

What ends the guard:
- the laptop keyboard and the touchpad;
- Bluetooth devices;
- a keyboard connected before the guard (except within 5 s of a device change);
- Ctrl+Alt+F9 and Ctrl+Alt+F12, and Wake / restore;
- sleep, and a change of session (locking, switching user).

The program cannot stop Windows from turning the screen on in the first place, for example
when a device sends input as it connects. The screen then comes on for about a second before
it goes off again.

## 12.0.2: no device connected or removed ends the display guard

12.0.1 handled one case: a USB mouse plugged in again. With the display guard on, other
USB devices could still end it: a keyboard or receiver that sent anything while it was being
connected, a device whose change Windows reported only after the screen had come on, or the
guarded mouse moved to another port. Now connecting or removing **any** device, or plugging
the charger in or out, never ends the guard. If Windows turns the screen on for it, the
screen is turned off again at once.

- **Every device change counts, in either order.** Device notifications for every interface
  class (`RegisterDeviceNotificationW`), keyboards and mice arriving (raw input
  `RIDEV_DEVNOTIFY`) and the charger (`PBT_APMPOWERSTATUSCHANGE`) explain a screen wake within
  5 s after them, and also within 5 s before them, since Windows does not always report the
  device first. Such wakes are never counted.
- **Wakes with no cause are still limited** (until 12.0.3) to two in two minutes. The third ends the guard
  5 s later, unless a device change is reported in that time. The screen is turned off for
  those 5 s as well.
- **A device connected during the guard is not you**, for 10 s after it arrived. The program
  takes a list of the keyboards and mice present when the guard is armed. A USB keyboard,
  mouse or receiver that is not on that list can send input while it is being connected,
  and that input does not end the guard. After the 10 s, typing on a newly connected
  keyboard works as usual.
- **What still ends the guard, as before:**
  - the laptop keyboard and the touchpad;
  - Bluetooth devices;
  - a keyboard that was connected before the guard;
  - Ctrl+Alt+F9 and Ctrl+Alt+F12.

  If your key is read just after a wake the program had answered, the screen is turned
  back on for you.
- **The guarded mouse unplugged or moved to another port.** Its disable ends when it is
  unplugged (it is not persistent), so:
  - it leaves the recovery record and does not count toward the limit of 8;
  - recovery no longer waits about 8 s for it;
  - it no longer leaves "Recovery pending" blocking every later guard until it went back
    into the original port, which 11.x and 12.0.1 required.
- **Replugging a mouse many times no longer ends the guard.** Until 12.0.3, a mouse that came back by
  itself 30 times within a minute did. Before, the limit was 5 re-disables per guard.

The details are in `src/policy/display_guard.rs`: `Wakes`, `input_source`, and the module
notes.

## 12.0.1: a mouse plugged in again no longer wakes the screen

With the display guard on, unplugging the USB mouse and plugging it back in turned the
screen on and ended the guard (11.11.3 did the same).

The cause: Windows treats a mouse plugged in again as a new device, and it works until the
guard switches it off again. The guard checked only once a second. Any movement in that
moment woke the screen, and the guard took it for you coming back.

The fix:

- **The worker reacts at once.** It is told when a mouse is plugged in
  (`CM_Register_Notification`) and switches it off within milliseconds. The one-second check
  stays as a fallback.
- **Input is told apart by its source** (raw input, only while a display guard is armed):
  - input from an external USB mouse does not end the guard; if it woke the screen, the
    screen is turned off again and the guard continues;
  - a key, the touchpad or any other device still wakes the screen and ends the guard, as
    before;
  - a wake right after a device is plugged in or removed is answered the same way, without
    counting toward the limit of two unexplained wakes in two minutes.

## 12.0.0: the Rust version (compared with Go 11.11.3)

- **The interface.** One window with seven pages: Overview, Sleep guard, Games, Game
  profile, CPU power, Sensors and Events. Every control of 11.11.3 is there (table below).
  - The Overview shows live readings only while the window is open: a gauge for the
    20-second average, power, GPU, FPS, the cap and a 5-minute chart.
  - The Events page shows `events.log`.
  - The notification-area icon has a menu: Open, Turn display off, Wake / restore, Exit.
- **Emergency Restore works.** 11.x created the shortcut through the wrong
  `IShellLinkW` slot (10, `GetArguments`), so it had no `--restore`. 12 uses slot 11,
  `SetArguments`.
- **Setup closes a running version for you.** It asks first, then sends the program's own
  Exit completely command: the CPU settings of a game session are restored and a running
  guard finishes. 11.x refused and asked you to do it yourself.
- **Open Control Center after setup opens the window.** 11.x started the program hidden
  through its task.
- **Setup removes the Victus Dashboard preview** (0.1.x, per user), which 12 replaces.
- **Smaller:** the program is about 1 MB and the setup 2.1 MB (11.11.3: 2.7 MB and 6.5 MB).

Everything the program decides is the Go program's logic, ported module by module with its
tests:

- the guard and its recovery worker;
- display-off and sleep handling;
- Auto CPU and game sessions with their recovery file;
- the adaptive engine and its speed recovery;
- the Windows-sensor calibration;
- HWiNFO start and the Check sensors report.

The power settings it writes are the same ones: AC values of the Balanced plan only, never
fans, BIOS or security settings.

### The same names and files as 11.x

12.0.0 replaced 11.11.3 in place, and each 12.0.x replaces the version before it the same
way. They keep the same names:

- `C:\Program Files\Victus Pointer Guard\VictusPointerGuardV11.exe` and `Uninstall.exe`;
- the sign-in task `VictusPointerGuardV11`;
- the Installed apps entry `HKLM\…\Uninstall\VictusPointerGuardV11`;
- the data folder `%LOCALAPPDATA%\VictusPointerGuardV11`.

It reads and writes the same files in the same formats: `settings.json`,
`auto-cpu-session.json`, `pending.json`, `events.log` and the `cycle-*` session folders.
Your settings, game library and adaptive calibration carry over. Running the 11.11.3 setup
again goes back to Go with them intact.

### Where each 11.11.3 control is

| 11.11.3 panel | 12.x page |
|---|---|
| 01 Sleep & pointer: device list, Refresh devices, Keep PC awake, Protect Windows Sleep, Test 20 sec, Turn display off, Wake / restore, status | **Sleep guard** (Turn display off and Wake / restore also on **Overview** and in the tray menu) |
| 02 Game library: Auto, list, + Browse EXE, Remove selected, Reset list, name box + Add name (Enter works too), status | **Games** |
| 03 CPU profiles: Default / Work, Gaming 4.2, Balanced 4.0, Cool 3.8, Quiet 3.5, Refresh | **CPU power** |
| 04 Automatic profile settings: cap, boost, EPP, on game exit, restore delay, notifications, Save global / Load global / Load selected game / Save for selected game / Clear game override | **Game profile** (the selected game can be picked there too) |
| 05 Adaptive thermal engine: Adaptive, P-cores cap, target, minimum cap, EPP assist, P-cores EPP | **Game profile** |
| 05: Choose HWiNFO..., Test HWiNFO start, Start HWiNFO, Check sensors, engine status | **Sensors** (with the calibration) |
| Exit completely | Sidebar, and the tray menu |

Hotkeys are unchanged: Ctrl+Alt+F9 toggles the guard, Ctrl+Alt+F12 restores the mouse.
