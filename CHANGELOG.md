# Changelog

Every version of Victus Control Center, newest first. Each one installs over the one
before it, keeping settings, game library and logs.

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
