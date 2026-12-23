# Victus Control Center 15.0.0

This is a Windows x64 test release for the Victus 16. Device support and performance gains are pending local verification. The installer is unsigned.

## Evidence available

| Area | What was checked |
|---|---|
| Regression tests | 337 portable Rust tests passed, including 32 in tests/center.rs. |
| Compatibility | The history reader parsed the supplied V14 settings and 79 reports. The Far Cry 5 preset round trip restored the settings in memory. |
| Historical trace | The replay counted 200 active-play events grouped into 68 episodes with a 1,500 ms gap. Total slow time was 15.209 s. The largest episode contained 90 events and 8.589 s of slow frames in 11.672 s. The worst individual frame was 502.2 ms. The source trace contains no per-process attribution. |
| Behavioral tests | Simulated processes distinguish idle Blender, GPU and CPU contention, missing data, focus changes, a reused PID and another adapter. Tests also cover stale commands, manual edits, interrupted transactions, independent RTSS journals and restoration. |
| Learning | Tests exercise the original and shadow thermal outputs, raw frame windows, A-B-A qualification, the 3% low-FPS and 2 percentage point goal thresholds, interrupted trials, missing inputs and delayed prediction scoring. |
| UI | Arabic catalog and mirrored hit regions tested in Rust. Offline previews use fictional telemetry. |
| Windows build | The app, uninstaller and setup were cross-built for x86_64-pc-windows-gnu. PE architecture, Windows GUI subsystem, version 15.0.0, icon, manifest and embedded binary equality were checked. |

The historical readings describe one earlier session. The application does not ship the user's raw measurements or profile. The example screenshot does not estimate the effect of Blender on that session.

## Reproducing the checks

From the root of the extracted source tree, run these commands with the locked dependencies. Use the Rust version documented below. Two commands accept an optional local V14 data folder and trace.

```sh
cargo test --locked
cargo test --locked --test center
cargo check --locked --all-targets --target x86_64-pc-windows-gnu
cargo run --locked --example check_history -- "<data-folder>" farcry5.exe
cargo run --locked --example replay_v15 -- "<data-folder>/last-hitches.json"
bash tools/release.sh
cargo check --locked --all-targets --features setup --target x86_64-pc-windows-gnu
```

The build used Rust 1.97.0, cargo-zigbuild 0.24.1 and Python ziglang 0.17.1. The release script creates the icon, the embedded payloads and the files in dist. The installer includes the controller and uninstaller. It does not bundle HWiNFO, RTSS, MSI Afterburner or OMEN Gaming Hub.

## Windows acceptance checks still open

1. Test an upgrade from a backed-up V14 installation. Check the Start menu, normal and read-only launches, safe startup, sign-in task, saved CPU profiles, RTSS recovery files and uninstall. Test both consent and cancellation for the dedicated USB helper. Use an independent working keyboard or touchpad for recovery.
2. Check the GPU engine and per-process CPU counters with a repeatable scene on AC. Keep Balanced and the same resolution, driver, graphics quality and 120 FPS target. After warm-up repeat solo play, idle Blender, active render and solo play again for equal durations. Reverse the order in another run. The task labels and workload thresholds are estimates.
3. Compare V14 mode against Observe. Record multiple runs of app CPU, private memory, frame-time lows, and slow milliseconds per minute of active play. Targets are under 0.5% average app CPU and under 50 MiB incremental private memory. No runtime measurements of those targets are available from this build host.
4. Enable one optional control at a time. Check leaving and returning to the game, unplug/reconnect, sleep/resume, a manually edited cap, RTSS or HWiNFO loss, and startup after an interrupted restore. Check the Windows CPU profile and the real RTSS profile separately from actual frame throughput. Verify that tighter manual limits survive. Check the visible OMEN mode only when its integration was explicitly selected.
5. Confirm the A-B-A results and thermal error scores across matched sessions before relying on them. CPU temperatures, actual render completion, battery health, fan noise and frame pacing require measurements on the target device. No HP certification or manufacturer access is implied.
