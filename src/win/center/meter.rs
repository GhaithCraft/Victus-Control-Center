//! Privilege-free measurement path. A single worker owns PDH and drops
//! superseded requests. No process handles or window text leave this module.
use crate::policy::center::*;
use crate::win::{
    builtin::GpuEngines,
    sys::{from_wide, mono_ms, Handle},
};
use std::collections::VecDeque;
use std::sync::{mpsc, Arc, Mutex};
use windows_sys::Win32::{
    Foundation::FILETIME,
    System::{Diagnostics::ToolHelp::*, Power::*, SystemInformation::GetSystemTimeAsFileTime, Threading::*},
    UI::WindowsAndMessaging::*,
};

#[derive(Default, Clone, Debug)]
pub(super) struct Request {
    pub pid: u32,
    pub epoch: u64,
    pub marked: bool,
    pub games: Vec<String>,
    pub at: i64,
}
pub(super) fn supply() -> Option<bool> {
    let mut s: SYSTEM_POWER_STATUS = unsafe { std::mem::zeroed() };
    if unsafe { GetSystemPowerStatus(&mut s) } == 0 {
        return None;
    }
    match s.ACLineStatus {
        1 => Some(true),
        0 => Some(false),
        _ => None,
    }
}
pub(super) fn focus() -> Option<u32> {
    let mut pid = 0;
    unsafe {
        GetWindowThreadProcessId(GetForegroundWindow(), &mut pid);
    }
    (pid != 0).then_some(pid)
}
fn ticks(t: FILETIME) -> u64 {
    ((t.dwHighDateTime as u64) << 32) | t.dwLowDateTime as u64
}
/// The CPU's (idle, total) time so far; Windows counts idle time in the kernel's.
fn system_times() -> Option<(u64, u64)> {
    unsafe {
        let (mut i, mut k, mut u): (FILETIME, FILETIME, FILETIME) = std::mem::zeroed();
        (GetSystemTimes(&mut i, &mut k, &mut u) != 0).then(|| (ticks(i), ticks(k) + ticks(u)))
    }
}
fn times(id: u32) -> Option<(u64, u64)> {
    unsafe {
        let h = Handle::new(OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, id))?;
        let (mut c, mut e, mut k, mut u): (FILETIME, FILETIME, FILETIME, FILETIME) = std::mem::zeroed();
        if GetProcessTimes(h.0, &mut c, &mut e, &mut k, &mut u) == 0 {
            return None;
        }
        Some((ticks(c), ticks(k) + ticks(u)))
    }
}
pub(super) fn same_process(id: u32, stamp: u64) -> bool {
    stamp != 0 && times(id).is_some_and(|(v, _)| v == stamp)
}
fn processes(clock: &mut CpuTimes, ms: i64, threads: u32) -> Option<Vec<Process>> {
    let mut processes = Vec::with_capacity(240);
    unsafe {
        let snapshot = Handle::new(CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0))?;
        let mut entry: PROCESSENTRY32W = std::mem::zeroed();
        entry.dwSize = std::mem::size_of_val(&entry) as u32;
        let mut next = Process32FirstW(snapshot.0, &mut entry);
        while next != 0 {
            let pid = entry.th32ProcessID;
            if pid > 4 && pid != std::process::id() {
                let name = from_wide(&entry.szExeFile).to_lowercase();
                let mut p = Process {
                    pid,
                    name,
                    parent: entry.th32ParentProcessID,
                    ..Default::default()
                };
                if let Some((born, value)) = times(pid) {
                    p.born = born;
                    p.cpu = clock.measure(pid, born, value, ms, threads);
                    let mut t: FILETIME = std::mem::zeroed();
                    GetSystemTimeAsFileTime(&mut t);
                    let first = || CpuTimes::since_start(born, value, ticks(t), threads);
                    p.recent = p.cpu.or_else(first).unwrap_or(0.);
                    if p.cpu.is_none() && p.render() {
                        p.cpu = first();
                    }
                }
                processes.push(p);
            }
            next = Process32NextW(snapshot.0, &mut entry);
        }
        if crate::win::sys::last_error() != windows_sys::Win32::Foundation::ERROR_NO_MORE_FILES {
            return None;
        }
    }
    clock.prune(ms);
    Some(processes)
}
#[derive(Default)]
pub(super) struct Sampler {
    cpu: CpuTimes,
    gpu: Option<GpuEngines>,
    detector: Detector,
    seq: u64,
    epoch: u64,
    previous: i64,
    miss: u32,
    system: Option<(u64, u64)>,
    heavy: Heavy,
}
impl Sampler {
    pub fn read(&mut self, r: Request) -> Snapshot {
        let at = mono_ms();
        let expired = self.epoch != r.epoch;
        if expired {
            self.gpu = None;
            self.cpu = CpuTimes::default();
            self.detector = Detector::default();
            self.system = None;
            self.heavy = Heavy::default();
            self.epoch = r.epoch;
        }
        self.seq += 1;
        let front = focus();
        let mut s = Snapshot {
            epoch: r.epoch,
            seq: self.seq,
            at,
            front,
            ac: supply(),
            marked: r.marked,
            ..Default::default()
        };
        let Some(processes) = processes(&mut self.cpu, at, super::super::setup_check::cpu_threads()) else {
            s.gap = true;
            return s;
        };
        let mut games = processes.iter().filter(|p| r.games.contains(&p.name));
        let game = if r.pid > 0 {
            r.pid
        } else {
            games.next().filter(|_| games.next().is_none()).map_or(0, |p| p.pid)
        };
        let need = game != 0 || r.marked || processes.iter().any(Process::render);
        let eng = if need {
            let raw = self.gpu.get_or_insert_with(GpuEngines::open).read(game);
            if raw.is_empty() {
                self.miss += 1;
                if self.miss >= 5 {
                    self.gpu = None;
                    self.miss = 0;
                }
            } else {
                self.miss = 0;
            }
            raw.into_iter().filter_map(|(id, n)| engine(&id, n)).collect::<Vec<_>>()
        } else {
            self.gpu = None;
            vec![]
        };
        attribute(&mut s, game, &processes, &eng);
        let now = system_times();
        if let Some(((i, t), (i0, t0))) = now.zip(self.system).filter(|(a, b)| a.1 > b.1) {
            let busy = 100. - 100. * i.saturating_sub(i0) as f64 / (t - t0) as f64;
            s.heavy = self.heavy.update(&processes, front, busy);
        }
        self.system = now;
        s.gap = expired
            || at - r.at > 1600
            || mono_ms() - at > 1500
            || !same_game_focus(r.pid, s.front, focus())
            || (game != 0 && at - self.previous > 2600);
        self.previous = at;
        self.detector.update(&mut s);
        s
    }
}
type Queue = Arc<Mutex<VecDeque<Snapshot>>>;
pub(super) struct Worker {
    tx: mpsc::SyncSender<Request>,
    out: Queue,
}
impl Worker {
    pub fn spawn() -> Option<Self> {
        let (tx, rx) = mpsc::sync_channel::<Request>(1);
        let out: Queue = Arc::default();
        let shared = out.clone();
        std::thread::Builder::new()
            .name("Victus measurements".into())
            .spawn(move || {
                let mut sampler = Sampler::default();
                while let Ok(r) = rx.recv() {
                    if mono_ms() - r.at > 1700 {
                        continue;
                    }
                    let mut s = sampler.read(r);
                    if let Ok(mut queue) = shared.lock() {
                        if queue.len() >= 4 {
                            queue.pop_front();
                            s.gap = true;
                        }
                        queue.push_back(s);
                    }
                }
            })
            .ok()?;
        Some(Self { tx, out })
    }
    pub fn submit(&self, r: Request) -> bool {
        !matches!(self.tx.try_send(r), Err(mpsc::TrySendError::Disconnected(_)))
    }
    pub fn take(&self) -> VecDeque<Snapshot> {
        self.out
            .try_lock()
            .map(|mut q| std::mem::take(&mut *q))
            .unwrap_or_default()
    }
}
