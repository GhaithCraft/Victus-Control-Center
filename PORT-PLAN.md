# Porting Victus Pointer Guard 11.11.3 (Go) to Rust 12.0.0

Goal: the Rust program replaces the Go one as the program in daily use, with every feature
and setting, in the dark design. Go stays in use until 12.0.0 is complete and verified.

## Decisions
- Same product identity, so 12.0.0 upgrades 11.11.3 in place: exe `VictusPointerGuardV11.exe`,
  task `VictusPointerGuardV11`, HKLM uninstall key `VictusPointerGuardV11`, install folder
  `Program Files\Victus Pointer Guard`, data `%LOCALAPPDATA%\VictusPointerGuardV11`.
- File formats unchanged (settings.json, auto-cpu-session.json, pending.json, events.log,
  session dirs): users can roll back to Go and keep their settings.
- Port faithfully: every Go policy module and its tests (88 test functions) become Rust
  modules with the same tests. Behavior changes only where noted below.
- Fix while porting: Emergency Restore shortcut gets `--restore` (Go used IShellLinkW slot 10).
- The 12.0.0 installer removes the per-user Victus Dashboard 0.1.x if present.

## Module map (Go -> Rust), status
| Go | Rust | Status |
|---|---|---|
| power_policy.go | src/policy/power.rs || done (2 tests) |
| thermal_policy.go | src/policy/thermal.rs || done (4) |
| selection.go | src/policy/selection.rs || done (5) |
| guard_health.go | src/policy/guard_health.rs || done (4; TestSuspendActionUnchanged in protected.rs) |
| display_guard.go | src/policy/display_guard.rs || done (4) |
| protected_policy.go | src/policy/protected.rs || done (8) |
| auto_cpu_policy.go | src/policy/auto_cpu.rs || done (5) |
| cpu_topology.go | src/policy/cpu_topology.rs || done (4; parser test in sensors.rs; report test pending with hwinfo_check) |
| hwinfo_launch.go | src/policy/hwinfo_launch.rs || done (4; check-report parts pending with hwinfo_check) |
| auto_profile_policy.go | src/policy/auto_profile.rs || done (9) |
| builtin_sensors.go | src/policy/builtin_sensors.rs | done (7) |
| hwinfo_check.go | src/policy/hwinfo_check.rs | done (9, incl. deferred report tests) |
| adaptive_policy.go | src/policy/adaptive.rs || done: sensors.rs (12) + adaptive.rs (19, simulations on gorand.rs = Go math/rand bit-exact) |
| *_windows.go, device.go, ui.go | src/win/{app,auto,device,power,hwinfo,builtin,window,entry}.rs | done (Wine end to end, see DEVELOPMENT.md) |
| common.go, setup.go, uninstall.go | src/win/{install,wizard}.rs, src/bin/ | done (Wine end to end) |

## Notes for continuing
- Times are `Ms` (Unix milliseconds) in policy code; Go's zero time.Time is `Option<Ms>`.
- `policy::sensors::read_sensors` returns (sample, Option<SmError>) like Go (partial sample on error).
- `policy::gorand::GoRand` reproduces Go's math/rand v1 bit-exactly (checked against Go output).
- src/cpu.rs, src/hwinfo.rs, src/config.rs are the 0.1 dashboard's modules: to be replaced by
  policy::{cpu_topology, sensors} and the new settings module when the UI is ported.

## Status
- 2026-12-12: 12.8.0: `policy::game_finder` (`Finder::look`, `gpu_3d`, `not_a_game`);
  `builtin::GpuEngines` reads `\GPU Engine(*)\Utilization Percentage` (`pdh_array` shared
  with `PdhQuery`); `window::full_screen_pid`; `App::look_for_game` in the idle branch of
  `auto_cpu_tick`; `Settings::suggested_games`; `window::game_notice` and
  `Event::BalloonClick` (NIN_BALLOONUSERCLICK) open the Games page.
- 2026-12-12: 12.7.1: `Recorder` keeps the GPU's power on a 20-second average
  (`CTL_FILTER_TAU`) and marks play from it, or every reading without the power.
  `ThermalController::probe_wait` (from `adaptive::probe_wait` of
  `health::probe_failures`) is the play before a probe; a burst on a probe doubles it, up to
  `CTL_PROBE_MAX`, and a probe that holds its hour clears it. `ThermalController::probe`
  goes into `Report::probe`.
- 2026-12-11: 12.7.0: `session_report::Row::play` (the reading's GPU power at least
  `GUARD_GPU_MIN`) and `Report::by_cap_play`; `health::play_caps` and `play_throttling` take
  those, or for older reports the GPU-bound caps. `safe_cap` pools the readings at the cap
  and below against those above, after an isotonic fit of the rates (`monotone_rates`), and
  `SafeCap::start` bounds it by `CTL_BURST_SPAN` (500 MHz). In `ThermalController::step`, with
  a limit in force and the cap at or below it where cuts buy little (`gpu_heat`), only a
  throttled reading at the safety line or with sustained throttling (`thr_hot`), the
  `CTL_CEILING` or a spike cut, 100 MHz at a time, and the comfort loop stays off;
  `limit_played` counts a limit's wait in play (`until` gives the time shown); the comfort
  loop needs the 20-second average above the target too where cuts buy little. `v126` keeps
  12.6.0's rules for the simulations; `SessionStats::gpu_hot_n` feeds the summary.
- 2026-12-10: 12.6.0: `health::cuts_buy` takes each session's per-cap readings and compares
  within them (each session's weighted mean taken away; `wls` without an intercept, a degree
  of freedom per session). `health::safe_cap` finds the highest cap with ten minutes of
  readings, at most 1 in 500 throttled, where the caps above throttled more by more than
  chance (`fewer_by_chance`, Fisher's exact test, 1 %); `SafeCap::start` bounds it by the
  profile. `ThermalController::learn` starts the limit there for `CTL_LEARN_WAIT`; at or above
  it each step waits an hour ("probe"). A burst is every safety cut in a hold's pause
  `CTL_BURST_GAP` after the last (`last_safety`), whatever the comfort average; `v125` keeps
  12.5.x's rule for the simulations, `SimPlant::thr_scale` the steep throttling of the last
  sessions. `App::floor_since` delays the minimum-cap notice by `FLOOR_NOTICE_AFTER`.
- 2026-12-10: 12.5.2: `release_for_session_event(protected, lock_screen_exit, event)` keeps a
  display-off guard through a lock (7) when the key lock is on and the keyboard's desktop is
  readable; `App::session_locked` and `locked_wake` end it when the lock screen lights twice
  within `REWAKE_WINDOW` without input. `session_event_name` names session changes in the log.
- 2026-12-09: 12.5.1: `tray_ready` adds the notification-area icon (NIM_ADD, or NIM_MODIFY
  when a late add went through) and tries again every 3 s (`TIMER_TRAY`) until it is in;
  `hide_window` minimizes only while it is missing (`tray_fallback`), and the window moves to
  the notification area once it is in. `ChangeWindowMessageFilterEx` lets "TaskbarCreated"
  into the administrator's window.
- 2026-12-09: 12.5.0: short bursts. A safety cut that breaks a hold on a comfortable
  three-minute average (at most 1.5 °C above the target) is a burst (`ThermalController::burst`):
  raises stop 100 MHz below the cap it happened at (`top`), a burst under the limit takes it
  100 MHz lower, never more than `CTL_BURST_SPAN` (300 MHz) below the profile's cap; it rises
  100 MHz after `burst_wait` (15 minutes, 30 or 60 with bursts in the last hour). After a hold
  paused, the throttling share cuts again only after a new throttled reading (`thr_new`).
  `v124` (tests only) runs 12.4.0; `simulation_short_bursts` compares them with cap-dependent
  and cap-independent bursts (`SimPlant::burst`). `wait_reason` takes HWiNFO's first minute
  (`hwinfo_starting`, from `process_age` or `Owned::started_secs`) as "starting", which
  `SessionStats::wait` leaves out. `CapStat` keeps `CpuTMax` and `Thr`. `health::little_of`
  keeps "cuts buy little" once an earlier measure said so, until the estimate itself reaches
  `BUY_LITTLE`; `game_cuts_little` feeds the engine and `health` the card.
- 2026-12-09: 12.4.0: comfort and safety in the adaptive engine. The target is held on a
  three-minute average (`ThermalController::comfort`, the plain mean of the readings for its
  first three minutes): 1.5 °C above it, 100 to 200 MHz at most once a minute after a minute
  of readings ("warm"). The 20-second average cuts at once only for safety (5 °C above the
  target, the throttling share at its allowance, a 98 °C spike), sized as before. Raises as
  before, unless the three-minute average is 1.5 °C above the target. `legacy` (tests only)
  runs the engine before; `simulation_comfort_and_safety` compares them with battles.
- 2026-12-09: 12.3.1: no NVIDIA driver calls during a game session. The session report's GPU
  limits and video memory come from HWiNFO's readings (`SensorSample::gpu_limit_power`,
  `gpu_limit_heat`, `vram_mb`, `vram_pct`; `session_report::gpu_strain`); `Nvml::strain` and
  the session's NVML handle are gone, and the Windows fallback no longer reads the GPU. NVML
  stays for the setup check (deferred during play) and Check sensors.
- 2026-12-09: 12.3.0: what a cut buys. `health::cuts_buy` fits the CPU's temperature (and
  power) over a game's caps with the GPU's power as the scenes' stand-in (weighted least
  squares on the per-cap sums, two standard errors); at a session start the engine reads it
  (`ThermalController::weak_cuts`) and, under 0.25 °C per 100 MHz with the GPU at two thirds
  of the power, holds while the GPU makes most of the heat and is calm (hysteresis on
  resume). A one-minute trial of its own cuts was built first and dropped: in closed loop
  its verdicts did not tell the two kinds of laptop apart. Health: the cap card measures
  that, frames only where measured, the process PresentMon followed (`FpsFollowed`), small
  shares as counts, cooling per watt of CPU and GPU; alerts after a session (silent, told
  once until cleared, `health-alerts.json`). System: optimizations for windowed games; the
  setup check also waits for borderless full-screen windows. The clock check words the
  E-cores staying above lower caps from the readings.
- 2026-12-08: 12.2.1: lighter while playing: the window's live view and device checks rest
  while another program's full-screen window covers it (resumes on WM_ACTIVATE); session
  extras (NVML strain, battery) every 30 s; coalescable timers for Auto, the window refresh
  and the setup check; each session report keeps the program's own CPU share.
- 2026-12-08: 12.2.0: the Health page, from the session reports, all reading only: what
  comfort costs (readings per frequency cap merged over a game's sessions; the lowest cap
  that kept the frames within 3 %), the GPU's strain (NVML clock event reasons, video
  memory, HWiNFO hot spot), cooling over the months (degrees per watt above the session's
  start temperature, first three comparable sessions against the last three, two weeks
  apart), and the battery while playing (charge, plugged in, temperature, full-charge
  capacity). New modules policy/health.rs and win/battery.rs; 300 reports kept.
- 2026-12-08: 12.1.0: from an optimization list, only what measures: the System page (14 facts
  read the way Windows and the NVIDIA driver report them, compared with a saved setup; a
  change is told once after a second look 2 min later, never undone; automatic checks every
  6 h, deferred during games, full-screen programs and the guard), a report for every game
  session (temperature mean, P95 and max, power, FPS, FPS/W, what set the pace, comfort bands
  80/90 °C CPU and 75/82 °C GPU), and the program's own CPU and memory use. Nothing changes
  a setting. New modules policy/setup_check.rs, policy/session_report.rs, win/setup_check.rs.
- 2026-12-06: GitHub upload: `Upload to GitHub.cmd` runs tools/upload-to-github.ps1 (first
  upload with gh or an empty repository, then updates), with .gitignore and .gitattributes
  (LF everywhere, CRLF for .cmd and .ps1). No program change: the files build the same 12.0.7.
  Then: the README rewritten for users with screenshots of the program (history moved to
  CHANGELOG.md, build and tests to DEVELOPMENT.md), and the script updates the repository
  from any copy of the folder (address in tools/github-remote.txt, fetch + soft reset).
- 2026-12-05: 12.0.7: Windows lights the screen for a swallowed key (before any hook) and for
  devices and the charger: with the shortcut-only setting, a black topmost layer on its own
  thread (watchdog as the hooks) covers every screen while the guard has it off, and the
  brightness of the active plan is saved and set to 0 at the first display-off, written back
  with the display timeout (crash-safe, repaired to 50 % if the file was lost).
- 2026-12-05: 12.0.6: the shortcut always wakes: Ctrl and Alt held from before the lock count
  (GetAsyncKeyState), extra Shift or Windows keys and any press order are accepted; a wake you
  asked for sends a software pointer nudge with SC_MONITORPOWER and checks it, up to 3.6 s;
  Ctrl+Alt+F9 in the dark or within 3 s of a wake or guard end only wakes; hooks set again
  every 30 s, thread restarted, 10 s grace for held keys; on another desktop (lock screen,
  Ctrl+Alt+Del) recent input ends the guard; every shortcut logged; display timeout restored
  before the overrides.
- 2026-12-05: 12.0.5: "Wake only with Ctrl+Alt+F9 or F12" (on by default): keys and the touchpad
  neither end a display guard nor reach programs while the screen is off (low-level hooks on
  their own thread, shortcut recognised in the hook, watchdog), new setting WakeShortcutOnly.
- 2026-12-05: 12.0.4: screen off without stopping work: never a direct display-off on a Modern
  Standby PC with keep awake on, sleep and unattended sleep set to never during the guard,
  display requests of programs overridden while the guard is on, no settle delay, 24-hour
  guards.
- 2026-12-05: 12.0.3: on Modern Standby PCs the display guard turns the display off through
  Windows' display timeout (1 s while the guard is on, saved and written back), since
  SC_MONITORPOWER put the user's laptop to sleep and ended every guard. Only you end a
  display guard (the program stands in for a broken lid sensor): every other wake is turned off again with no limit, a display still on is turned
  off again on a schedule, the display state is checked every 20 s, USB input right after a
  device change is not you, no mouse ends an armed guard, events.log rotates at 2 MB.
- 2026-12-04: 12.0.2: connecting or removing any device, or the charger, never ends the display
  guard (device notices for all interface classes, late explanations, new-device input); an
  unplugged guarded mouse leaves the recovery record; re-disables limited per minute.
- 2026-12-04: 12.0.1: a mouse plugged in again while the display guard is armed no longer
  ends the guard (arrival notifications in the worker; raw input tells input sources apart).
- 2026-12-04: 12.0.0 complete: Windows layer, Control Center UI (7 pages), installer; tests,
  clippy and Wine end-to-end runs listed in DEVELOPMENT.md.
- 2026-12-04: logic layer complete: 98 Rust tests, all 88 Go tests matched by name and passing
  (`cargo test --lib policy`). Next: Windows layers (settings file, power settings, device
  guard worker, sleep/display orchestration, HWiNFO read/launch, sensors, Auto CPU loop), then
  the dark Control Center UI with every setting, then the 12.0.0 installer.

## Windows layer: inventory of the Go files (what to port, controls to recreate)
Architecture: Go globals -> one `App` struct (src/win/app.rs) with methods named like the Go
functions; Go UI texts (autoMessage, thermalText, sensorStatus, state, guardNotice) -> String
fields shown by the new UI; Win32 calls in thin modules. Message boxes and file pickers stay
native (MessageBoxW, GetOpenFileNameW).

- cpu_topology_windows.go: readCPUSets/detectCores at startup (logf "Processor: ..."),
  coreLabel(detected, generic), limitsText(c0,c1,boost) ("" if types unknown).
- thermal_windows.go: reads/writes the BALANCED plan (381b4222-...) AC values for keys
  class0 cap (..e100), class1 cap (..e101), boost (be337238-...). activate(): fails "active plan
  changed; select Balanced in Windows" unless the active plan is Balanced, then
  PowerSetActiveScheme(Balanced). Panel "03 CPU profiles" ("Balanced plan / plugged in only"):
  buttons Default / Work (0), Gaming 4.2 GHz, Balanced 4.0 GHz, Cool 3.8 GHz, Quiet 3.5 GHz,
  Refresh; status = thermalDescribe(v) (texts in code); highlighted button = matching preset.
  Command: blocked while guard active ("Restore the mouse first; CPU settings are unchanged."),
  requires Balanced active ("Select the Windows Balanced power plan first; nothing changed."),
  finishAutoSession() first ("Automatic recovery pending: ..."), applyThermal, autoCPUManual(),
  logf "CPU profile applied (Balanced AC): [v]", refresh.
- auto_cpu_windows.go: panel "02 Game library": checkbox "Auto: apply your selected game
  profile" (saved.AutoCPU), count label "%d registered games / executable names", list of games
  (caption "name  [capName(cap)]" when the game has its own profile), "+ Browse EXE"
  (GetOpenFileNameW, *.exe, title "Select the game's executable (EXE)", basename), "Remove
  selected" ("Select a game to remove first."), "Reset list" (Yes/No box "Replace your game library
  with the four built-in names?" / "Reset game library"), edit box (cue "Or enter name, e.g.
  game.exe", max 259) + "Add name", status label. commitGames: drops profiles of removed games,
  saveSettings (rollback on error "Could not save game library: ..."), resets cpuState, "Game
  library saved.". Timer 5 s while AutoCPU or a session exists. autoCPUTick: full logic (skip when
  guard active/releasing/display off/paused; sessionError; recoveryOnStartup; not AutoCPU ->
  finish session; AC only when no session ("Auto ready: AC only", sensorStatus "Battery | sensor
  polling off"); Balanced required; scanGames (chooseGame); no game -> ready(delay) then
  finishAutoSession; game -> startAutoSession, verify or applyProfile, Balanced check,
  sessionVerified + notice "Gaming mode active" "%s: %s. AC CPU settings verified.",
  adjustSession, status "Auto: %s -> %s / boost %d[ / EPP %d]"). autoCPUManual turns Auto off.
- auto_profile_windows.go: profile keys = 3 thermal keys + EPP class0 (36687f9e-e3a5-4dbf-b1dc-
  15eb381c6863) + EPP class1 (...6864), all AC on the Balanced plan; windowsProfile read/write
  ("read AC profile key %d: %w" / "write AC profile key %d: %w"), activate = thermal activate.
  Session: loadAutoSession (missing -> none; unreadable -> sessionError; invalid -> sessionError
  "invalid recovery file; no automatic writes"; valid -> autoSession + recoveryOnStartup),
  startAutoSession(name, cfg) (sessionError; existing -> nil; read before (keyCount); new session,
  Game=name; invalid -> "invalid original power settings"; JSON MarshalIndent 2 spaces ->
  writeAtomic; sessionVerified=false), finishAutoSession (Balanced required "select Balanced to
  restore saved settings"; applyProfile(Restore); remove file ("restored, but recovery file could
  not be removed: %w"); if adaptive: log "Adaptive session summary (target %d C, cap %s to %s): %s"
  + clocks summary, calibration result -> log "Windows sensor calibration: %s" + merge + save;
  closeWindowsSensors; hwinfoAct(SessionEnd); clear session; timer; sensorStatus "Idle | sensor
  polling off"; log "Auto session restored: [..]"; notice "CPU profile restored" "Restored: %s,
  boost %d. AC settings verified."; refreshThermal). capName(0) = "No frequency cap", else
  "%.1f GHz".
  UI panel "04 Automatic profile settings": Frequency cap (autoCaps; labels capLabels: 0 "No cap"),
  Boost policy ["Aggressive","Efficient enabled","Disabled (test)"] = [2,3,0], EPP ["Unchanged",
  "50 / Balanced","65 / Efficient","80 / Quiet"] = [-1,50,65,80], On game exit ["Default / Work",
  "Previous settings"], Restore delay [5,10,20,30,60 s], "Windows notifications" checkbox, "Save
  global profile", status (default "Editing global profile. Changes apply next game session."),
  "Load global", "Load selected game", "Save for selected game", "Clear game override".
  Panel "05 Adaptive thermal engine": "Choose HWiNFO...", "Test HWiNFO start", "Check sensors",
  "Adaptive (opt-in)" checkbox, P-cores cap (classCaps: 0 "Same / linked", 1 "Unlimited"),
  Target temperature [75,78,80,82,85,88] (default 80 when 0), Minimum cap [2600,2800,3000,3300,
  3500] (default 3000), EPP assist ["Off","Up to 65","Up to 80"], P-cores EPP ["Inherit",
  "Unchanged","50","65","80"] = [0,-1,50,65,80], Start HWiNFO combo, adaptive status line.
  coreLabel: P/E names when detected, else "Class 0 / game cap", "Class 0 EPP / linked",
  "Class 1 cap", "Class 1 EPP". readAutoOptions: invalid -> "Adaptive requires finite caps, class 0
  >= floor, and Turbo enabled.". Commands: Save global ("Global saved. Applies next game
  session."; tick if no session), Load global ("Editing global profile."), Load selected game
  ("Editing %s (save for selected game)."), Save for game ("Saved for %s. Applies next game
  session."), Clear override ("Override cleared for %s"); "Select an entry in Game library
  first."; "Save failed: %s". autoPreview on change: "Selected: <limits>. Applies from the next
  game session." (class1: 0 -> same as class0, 1 -> 0).
- adaptive_windows.go: readSharedMemory(tries, diagnostic, use): OpenMutexW(0x00100001,
  "Global\HWiNFO_SM2_MUTEX"); WaitForSingleObject(m, 0) per try (20 ms apart) -> acquired /
  abandoned (0x80, still owned: release) / busy; non-diagnostic: missing -> errSMNoMutex, busy ->
  "sensor publisher busy", abandoned -> "sensor publisher abandoned mutex"; OpenFileMappingW(4,
  "Global\HWiNFO_SENS_SM2") fail -> errSMUnavailable; MapViewOfFile fail -> "cannot map sensors";
  VirtualQuery: need State MEM_COMMIT, protect in {2,4,0x20,0x40}, 44 <= size <= 64 MiB else
  "invalid sensor mapping"; use(slice of the whole region). liveSensors(now) = tries 1,
  non-diagnostic. onAC(): GetSystemPowerStatus ACLineStatus == 1.
  adjustSession(s, now): port line by line (fixed profile -> "Fixed profile | no sensor polling";
  battery -> "Adaptive paused on battery"; new session -> reset controller/stats/clocks/wait/
  calibrator/warnedFloor + hwinfoAct(SessionStart); pickSource; none -> wait reason, log once per
  reason, notice after 1 min ("Adaptive engine has no temperature data"), status "No temperature
  data: <why> | fixed cap held"; windows -> NVML GPU, sample from estimate; data back -> log;
  stats/clock check; controller step with effectiveTarget; calibrator on fresh HWiNFO data; plan
  -> if changed: validate, write session JSON first, applyProfile, log "Adaptive change: ...";
  status line "Cap ..." with sources; recovery logs; floor warnings + notice "CPU still
  throttling at the minimum cap").
- builtin_sensors_windows.go: DLLs loaded BY ABSOLUTE PATH (elevated program): %SystemRoot%\
  System32\pdh.dll; nvml.dll from System32, else %ProgramW6432%|%ProgramFiles%\NVIDIA
  Corporation\NVSMI\nvml.dll. PDH (English counter paths): zones "\Thermal Zone Information(*)\
  High Precision Temperature" (tenths of K -> /10 - 273.15) else "...\Temperature" (K - 273.15),
  rounded to 0.1; "\Energy Meter(*)\Power" (raw); "\Processor Information(_Total)\% Performance
  Limit"; collect once at open; read: collect (ok or PDH_NO_DATA 0x800007D5), formatted arrays
  (PDH_FMT_DOUBLE 0x200, PDH_MORE_DATA 0x800007D2; items 24 bytes: name ptr, status (0/1 valid),
  double at 16; size <= 1 MiB); errors: "performance counters unavailable (0x%08X)", "not
  provided by this PC (0x%08X)", "performance counters did not update (0x%08X)", "no reading
  (0x%08X)", "Windows lists no thermal zones on this PC", "unavailable". NVML: nvmlInit_v2,
  nvmlDeviceGetCount_v2, GetHandleByIndex_v2 (<8), GetName (96 bytes), pick "rtx 4060"; read
  GetTemperature(h, 0) (0<t<125), GetPowerUsage mW (<400000) / 1000, GetUtilizationRates[0]
  (<=100); errors "NVIDIA driver library not found", "NVIDIA driver did not start its
  monitoring library (%d)", "the NVIDIA driver does not list an RTX 4060"; nvmlShutdown on close.
  Session-scoped: sessionPDH/sessionGPU opened on the first adaptive reading, closed with the
  session (closeWindowsSensors); calibrator `calib` per session.
- hwinfo_launch_windows.go: hwinfoProcessInfo (Toolhelp, isHWiNFOProcess), processPath
  (OpenProcess 0x1000 + QueryFullProcessImageNameW), installedHWiNFO (HKLM Uninstall both views
  0x100/0x200, DisplayName "hwinfo*" -> InstallLocation\HWiNFO64.EXE; then ProgramW6432,
  ProgramFiles, ProgramFiles(x86) \HWiNFO64\HWiNFO64.EXE), findHWiNFO, rememberRunningHWiNFO,
  missingHWiNFO, startHWiNFO (CreateProcess minimized no-activate SW 7, cwd = its folder; on 740
  -> ShellExecuteExW NOCLOSEPROCESS|NOASYNC show 7), ownedHWiNFORunning, closeOwnedHWiNFO
  (EnumWindows WM_CLOSE to its windows, wait 3 s, never forced), hwinfoAct(ev), hwinfoStartChanged,
  Test HWiNFO start (1 s timer, 30 s max, hwinfoTestDone closes its copy unless With this app or a
  session, MessageBox "Test HWiNFO start"), chooseHWiNFOFile (GetOpenFileNameW from System32
  comdlg32; filters "HWiNFO (HWiNFO64.exe)"/"HWiNFO*.exe", "All programs (*.exe)"/"*.exe"; title
  "Select HWiNFO64.exe"; initial dir = saved folder), hwinfoChooseCommand (check, save Chosen,
  Yes/No "The program will use HWiNFO from:\n%s\n\nTest starting it now?").
## Approach from here
Port each remaining Go file right after re-reading it (sources stay in /home/claude/v1112):
settings -> power -> hwinfo access/launch -> builtin sensors -> device guard (device.go) -> app
orchestration (ui.go + *_windows.go commands) -> new UI scenes -> installer.
