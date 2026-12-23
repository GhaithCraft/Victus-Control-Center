//! Passive fallback only. The existing game timer supplies PIDs. No services or hooks.
use crate::win::sys::{wide, Handle};
use windows_sys::Win32::System::Memory::*;
use windows_sys::Win32::System::SystemInformation::GetTickCount;

struct View(MEMORY_MAPPED_VIEW_ADDRESS);
impl Drop for View {
    fn drop(&mut self) {
        unsafe { UnmapViewOfFile(self.0) };
    }
}

pub fn fps(game: &str, pids: &[u32]) -> Option<f64> {
    read(game, pids, |len, w, now| {
        crate::policy::rtss::game_rate(len, w, game, pids, now)
    })
}
pub fn frames(game: &str, pids: &[u32]) -> Option<crate::policy::frame_stream::Snapshot> {
    read(game, pids, |len, w, now| {
        crate::policy::frame_stream::snapshot(len, w, game, pids, now)
    })
}
fn read<R>(game: &str, pids: &[u32], f: impl FnOnce(usize, &dyn Fn(usize) -> u32, u32) -> Option<R>) -> Option<R> {
    if pids.is_empty() || game.is_empty() {
        return None;
    }
    let name = wide("RTSSSharedMemoryV2");
    let h = Handle::new(unsafe { OpenFileMappingW(FILE_MAP_READ, 0, name.as_ptr()) })?;
    let mapped = unsafe { MapViewOfFile(h.0, FILE_MAP_READ, 0, 0, 0) };
    if mapped.Value.is_null() {
        return None;
    }
    let view = View(mapped);
    let base = view.0.Value.cast::<u8>();
    let mut info: MEMORY_BASIC_INFORMATION = unsafe { std::mem::zeroed() };
    let size = std::mem::size_of::<MEMORY_BASIC_INFORMATION>();
    if unsafe { VirtualQuery(base.cast(), &mut info, size) } != size
        || info.State != MEM_COMMIT
        || info.BaseAddress != view.0.Value
        || ![PAGE_READONLY, PAGE_READWRITE, PAGE_WRITECOPY].contains(&info.Protect)
        || !(36..=64 << 20).contains(&info.RegionSize)
    {
        return None;
    }
    // Avoid a Rust slice over memory that is changing without a reader mutex.
    let word = |offset: usize| {
        if offset % 4 != 0 || offset > info.RegionSize - 4 {
            return 0;
        }
        // The view stays mapped and the start is page aligned until game_rate returns.
        unsafe { std::ptr::read_volatile(base.add(offset).cast::<u32>()) }
    };
    f(info.RegionSize, &word, unsafe { GetTickCount() })
}
