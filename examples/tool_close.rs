//! Windows check: starts each installed companion as Quiet start does, reports every window it
//! shows on the desktop, then closes only that copy. Exit code 1: a window stayed over 100 ms or a
//! tool did not close.
//! cargo run --example tool_close -- <HWiNFO64.exe> <RTSS.exe> <MSIAfterburner.exe>
#[cfg(windows)]
fn main() {
    use std::collections::BTreeMap;
    use std::{thread::sleep, time::Duration, time::Instant};
    use victus::{policy::game_tools::Tool, win::hwinfo::Owned, win::sys::from_wide};
    use windows_sys::Win32::Foundation::{BOOL, HWND, LPARAM, RECT};
    use windows_sys::Win32::UI::WindowsAndMessaging::*;
    struct Seen {
        pid: u32,
        list: Vec<String>,
    }
    unsafe extern "system" fn look(w: HWND, arg: LPARAM) -> BOOL {
        let seen = &mut *(arg as *mut Seen);
        let (mut pid, mut r, mut b) = (0, std::mem::zeroed::<RECT>(), [0u16; 200]);
        GetWindowThreadProcessId(w, &mut pid);
        if pid == seen.pid && IsWindowVisible(w) != 0 && GetWindowRect(w, &mut r) != 0 && r.right > r.left && r.bottom > r.top {
            GetWindowTextW(w, b.as_mut_ptr(), 200);
            let title = from_wide(&b);
            GetClassNameW(w, b.as_mut_ptr(), 200);
            let state = if IsIconic(w) != 0 { "minimized" } else { "on screen" };
            seen.list.push(format!("{title:?} class {:?} {}x{} {state}", from_wide(&b), r.right - r.left, r.bottom - r.top));
        }
        1
    }
    let args: Vec<String> = std::env::args().collect();
    if args.get(1).is_some_and(|a| a.starts_with("--")) {
        return victus::win::entry::main();
    }
    let mut failed = false;
    for path in &args[1..] {
        let Some(tool) = Tool::from_process(path.rsplit('\\').next().unwrap_or_default()) else { continue };
        let mut owned = Owned::default();
        if let Err(e) = owned.start_with(tool, path, false, true) {
            println!("{}: not started: {e}", tool.name());
            failed = true;
            continue;
        }
        let pid = owned.live_pid().unwrap_or_default();
        if let Err(e) = victus::win::guard_process::tool_request("hide", pid) {
            println!("{}: hide request failed: {e}", tool.name());
        }
        let mut shown: BTreeMap<String, Vec<(u128, u128)>> = BTreeMap::new();
        let begin = Instant::now();
        let mut closing = None;
        let mut alive = false;
        while owned.running() && closing.is_none_or(|t: Instant| t.elapsed().as_secs() < 5) {
            let mut seen = Seen { pid, list: Vec::new() };
            unsafe { EnumWindows(Some(look), (&mut seen as *mut Seen) as LPARAM) };
            let ms = begin.elapsed().as_millis();
            for text in seen.list {
                let spans = shown.entry(text).or_default();
                match spans.last_mut() {
                    Some(span) if ms - span.1 < 200 => span.1 = ms,
                    _ => spans.push((ms, ms)),
                }
            }
            if closing.is_none() && begin.elapsed().as_secs() >= 14 {
                alive = true;
                if tool == Tool::Hwinfo {
                    println!("HWiNFO still shares readings: {}", victus::win::hwinfo::sharing(victus::win::sys::now_ms() / 1000));
                }
                owned.request_close();
                closing = Some(Instant::now());
            }
            sleep(Duration::from_millis(5));
        }
        let closed = !owned.running();
        println!("{}: alive={alive} closed={closed} windows shown={}", tool.name(), shown.len());
        for (text, spans) in &shown {
            println!("    {spans:?} ms {text}");
        }
        failed |= !alive || !closed || shown.values().flatten().any(|(from, to)| to - from > 100);
    }
    std::process::exit(failed as i32);
}
#[cfg(not(windows))]
fn main() {}
