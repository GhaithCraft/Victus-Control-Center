use serde::{Deserialize, Serialize};
use std::collections::HashMap;

#[derive(Default, Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub enum Mode {
    Legacy,
    #[default]
    Observe,
    Managed,
    Safe,
}
#[derive(Default, Clone, Copy, Debug, Eq, Hash, PartialEq, Serialize, Deserialize)]
pub enum Priority {
    #[default]
    Both,
    Game,
    Render,
}
#[derive(Default, Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "PascalCase")]
pub struct Options {
    pub mode: Mode,
    pub priority: Priority,
    pub background_limit: bool,
    pub keep_render_awake: bool,
    pub private_export_names: bool,
}
impl Options {
    pub fn is_default(&self) -> bool {
        *self == Self::default()
    }
    pub fn collecting(self) -> bool {
        matches!(self.mode, Mode::Observe | Mode::Managed)
    }
    pub fn managed(self) -> bool {
        self.mode == Mode::Managed
    }
}
#[derive(Default, Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub enum Task {
    #[default]
    Unknown,
    Desktop,
    Development,
    Build,
    Render,
    Game,
    Away,
}
#[derive(Default, Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub enum Load {
    #[default]
    Unknown,
    Clear,
    Cpu,
    Gpu,
    Both,
    Marked,
}
impl Load {
    pub fn label(self) -> &'static str {
        match self {
            Self::Unknown => "Coverage incomplete",
            Self::Clear => "No competing load",
            Self::Cpu => "Other CPU load",
            Self::Gpu => "Other GPU load",
            Self::Both => "Other CPU and GPU load",
            Self::Marked => "Render marked by user",
        }
    }
    pub fn external(self) -> bool {
        !matches!(self, Self::Clear | Self::Unknown)
    }
}
impl Task {
    pub fn label(self) -> &'static str {
        match self {
            Self::Unknown => "Waiting for activity",
            Self::Desktop => "Everyday use",
            Self::Development => "Development",
            Self::Build => "Building a project",
            Self::Render => "Render workload",
            Self::Game => "Game in focus",
            Self::Away => "Game in background",
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
pub struct Process {
    pub pid: u32,
    pub born: u64,
    pub name: String,
    pub cpu: Option<f64>,
    pub gpu: Option<f64>,
    pub adapter: String,
    pub engine: String,
    #[serde(skip)]
    pub parent: u32,
    /// `cpu`, or the average since its start for a program seen for the first time.
    #[serde(skip)]
    pub recent: f64,
}
impl Process {
    pub fn render(&self) -> bool {
        matches!(
            self.name.as_str(),
            "blender.exe" | "blender-launcher.exe" | "cycles.exe" | "ffmpeg.exe" | "render.exe" | "vray.exe"
        )
    }
    pub fn build(&self) -> bool {
        matches!(
            self.name.as_str(),
            "cargo.exe"
                | "rustc.exe"
                | "msbuild.exe"
                | "ninja.exe"
                | "clang.exe"
                | "cl.exe"
                | "link.exe"
                | "javac.exe"
                | "gcc.exe"
                | "cc1plus.exe"
                | "dotnet.exe"
                | "cmake.exe"
        )
    }
    pub fn dev(&self) -> bool {
        matches!(
            self.name.as_str(),
            "code.exe"
                | "devenv.exe"
                | "idea64.exe"
                | "rider64.exe"
                | "claude.exe"
                | "cursor.exe"
                | "pycharm64.exe"
                | "webstorm64.exe"
                | "windowsterminal.exe"
        )
    }
    fn busy(&self) -> bool {
        self.cpu.is_some_and(|v| v >= 4.) || self.gpu.is_some_and(|v| v >= 8.)
    }
    pub fn hide(&mut self) {
        self.pid = 0;
        self.born = 0;
        self.name.clear();
        self.adapter.clear();
        self.engine.clear();
    }
}
#[derive(Debug, Clone, PartialEq)]
pub struct Engine {
    pub pid: u32,
    pub adapter: String,
    pub engine: String,
    pub usage: f64,
}
/// Instance example: pid_123_luid_0x00000000_0x0000D15C_phys_0_eng_1_engtype_Compute_0.
pub fn engine(s: &str, usage: f64) -> Option<Engine> {
    if !(0.0..=100.01).contains(&usage) || s.len() > 240 {
        return None;
    }
    let (pid, rest) = s.strip_prefix("pid_")?.split_once("_luid_")?;
    let (adapter, en) = rest.split_once("_eng_")?;
    let (id, kind) = en.split_once("_engtype_")?;
    let (luid, phys) = adapter.split_once("_phys_")?;
    let (hi, lo) = luid.split_once('_')?;
    let hex = |s: &str| u32::from_str_radix(s.strip_prefix("0x")?, 16).ok();
    let adapter = format!("{:08x}.{:08x}.{}", hex(hi)?, hex(lo)?, phys.parse::<u32>().ok()?);
    if kind.is_empty() || !kind.bytes().all(|v| v.is_ascii_alphanumeric() || b" _-#".contains(&v)) {
        return None;
    }
    Some(Engine {
        pid: pid.parse().ok()?,
        adapter,
        engine: format!("{} {}", id.parse::<u32>().ok()?, kind),
        usage: usage.min(100.),
    })
}
#[derive(Debug, Default)]
pub struct CpuTimes {
    last: HashMap<u32, (u64, u64, i64)>,
}
impl CpuTimes {
    pub fn measure(&mut self, pid: u32, born: u64, total_100ns: u64, ms: i64, threads: u32) -> Option<f64> {
        let (b, t, then) = self.last.insert(pid, (born, total_100ns, ms))?;
        let dt = ms.checked_sub(then)?;
        if born == 0 || born != b || !(250..=20000).contains(&dt) || threads == 0 {
            return None;
        }
        let pct = total_100ns.checked_sub(t)? as f64 / (dt as f64 * 100. * threads as f64);
        (pct <= 101.).then_some(pct.min(100.))
    }
    /// A program seen for the first time has no earlier reading: its average since it started.
    pub fn since_start(born: u64, total_100ns: u64, wall_100ns: u64, threads: u32) -> Option<f64> {
        let age = wall_100ns.checked_sub(born).filter(|&v| v > 0 && born != 0 && threads != 0)?;
        Some((total_100ns as f64 * 100. / (age as f64 * threads as f64)).min(100.))
    }
    pub fn prune(&mut self, ms: i64) {
        self.last.retain(|_, x| x.2 == ms);
    }
}

/// Heavy work behind the window you use, whatever program does it (15.12.0): hidden browsers under
/// test, a build, an export. Judged on three readings, so a program that opens does not count.
#[derive(Debug, Default)]
pub struct Heavy {
    recent: Vec<f64>,
    on: Option<String>,
}
impl Heavy {
    /// `total`: the CPU's use in percent; `front`: the program of the window you use. A program
    /// and its own child processes count together, so your browser and a hidden one stay apart.
    pub fn update(&mut self, processes: &[Process], front: Option<u32>, total: f64) -> Option<String> {
        let by_pid: HashMap<u32, &Process> = processes.iter().map(|p| (p.pid, p)).collect();
        let root = |mut p: u32| {
            for _ in 0..16 {
                match by_pid.get(&p).and_then(|x| by_pid.get(&x.parent).filter(|y| y.name == x.name && y.pid != p)) {
                    Some(up) => p = up.pid,
                    None => break,
                }
            }
            p
        };
        let front = front.map(root);
        let (mut own, mut names) = (0., HashMap::<&str, f64>::new());
        for p in processes {
            if front == Some(root(p.pid)) {
                own += p.recent;
            } else {
                *names.entry(&p.name).or_default() += p.recent;
            }
        }
        if self.recent.len() == 3 {
            self.recent.remove(0);
        }
        self.recent.push((total - own).max(0.));
        let mean = self.recent.iter().sum::<f64>() / self.recent.len() as f64;
        // The window you use needs the CPU itself, such as a game that is not in the list. A quiet
        // PC with its usual programs open can use up to 20%, so the work is over below 25%.
        if own >= 15. || mean < 25. {
            self.on = None;
        } else if self.on.is_none() && self.recent.len() == 3 && mean >= 35. {
            self.on = names.into_iter().max_by(|a, b| a.1.total_cmp(&b.1).then_with(|| b.0.cmp(a.0))).map(|(n, _)| n.to_string());
        }
        self.on.clone()
    }
}

#[derive(Clone, Debug, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
pub struct Snapshot {
    pub at: i64,
    pub seq: u64,
    pub epoch: u64,
    pub front: Option<u32>,
    pub game: Option<Process>,
    pub cpu: Option<Process>,
    pub gpu: Option<Process>,
    pub task: Task,
    pub load: Load,
    pub renderer: Option<Process>,
    pub marked: bool,
    pub valid_gpu: bool,
    pub valid_cpu: bool,
    pub gap: bool,
    pub other_cpu: f64,
    pub ac: Option<bool>,
    #[serde(skip)]
    pub heavy: Option<String>,
}
impl Snapshot {
    pub fn redact(&mut self) {
        self.front = None;
        for p in [&mut self.game, &mut self.cpu, &mut self.gpu, &mut self.renderer]
            .into_iter()
            .flatten()
        {
            p.hide();
        }
    }
    /// The program behind the external load, by its executable's name.
    pub fn rival(&self) -> Option<String> {
        let p = match self.load {
            Load::Cpu => self.cpu.as_ref(),
            Load::Gpu | Load::Both => self.gpu.as_ref(),
            Load::Marked => self.renderer.as_ref(),
            Load::Clear | Load::Unknown => None,
        }?;
        (!p.name.is_empty()).then(|| p.name.clone())
    }
    /// The render to cool (15.11.0). In the window you work in, a first look waits for 10 s of
    /// steady work (`since`), so moving a scene around does not count. One behind it counts at
    /// once (15.11.2): the CPU is hottest in a render's first seconds. FFmpeg always waits, as
    /// other programs use it for a moment. `held` is the render already cooled, kept through a
    /// change of renderer. One marked by the user counts at once.
    pub fn render_to_cool(&self, now: i64, since: i64, held: Option<&str>) -> Option<String> {
        // Sampled every 5 s and read a step later: a reading in use is up to 10 s old.
        if self.seq == 0 || self.gap || !(0..12_000).contains(&(now - self.at)) || self.game.is_some() {
            return None;
        }
        let found = match &self.renderer {
            Some(p)
                if held.is_some()
                    || (self.front != Some(p.pid) && p.name != "ffmpeg.exe")
                    || (since > 0 && self.at - since >= 10_000) =>
            {
                p.name.as_str()
            }
            _ if self.marked => "Render",
            _ => self.heavy.as_deref()?,
        };
        Some(held.unwrap_or(found).to_string())
    }
    pub fn fresh(&self, now: i64) -> bool {
        self.seq != 0 && !self.gap && (0..=2600).contains(&(now - self.at))
    }
}
/// Use the game process's busiest engine to select the adapter, then select
/// the busiest outside engine on that adapter. Percentages are not additive.
pub fn attribute(s: &mut Snapshot, game: u32, processes: &[Process], engines: &[Engine]) {
    let mut by_pid: HashMap<u32, &Process> = HashMap::new();
    for p in processes {
        by_pid.insert(p.pid, p);
    }
    let own = by_pid.get(&game).copied();
    let largest = |a: &&Engine, b: &&Engine| {
        a.usage
            .total_cmp(&b.usage)
            .then_with(|| b.pid.cmp(&a.pid))
            .then_with(|| b.engine.cmp(&a.engine))
    };
    let main = engines.iter().filter(|e| e.pid == game && game != 0).max_by(largest);
    let info = |e: &Engine| {
        let mut p = by_pid.get(&e.pid).map(|x| (*x).clone()).unwrap_or(Process {
            pid: e.pid,
            ..Default::default()
        });
        p.adapter = e.adapter.clone();
        p.gpu = Some(e.usage);
        p.engine = e.engine.clone();
        p
    };
    s.game = main.map(info).or_else(|| own.cloned());
    s.valid_gpu = game != 0
        && main.is_some_and(|m| {
            m.usage > 0.0
                && !engines
                    .iter()
                    .any(|e| e.pid == game && e.adapter != m.adapter && e.usage >= 5.)
        });
    let ext = engines
        .iter()
        .filter(|e| e.pid != game && e.pid > 0 && main.is_none_or(|m| m.adapter == e.adapter));
    s.gpu = ext.clone().filter(|e| e.usage > 0.).max_by(largest).map(info);
    let others = processes.iter().filter(|p| p.pid != game && p.pid > 4);
    s.other_cpu = others.clone().filter_map(|p| p.cpu).sum::<f64>().min(100.);
    s.cpu = others
        .clone()
        .filter(|p| p.cpu.is_some())
        .max_by(|x, y| {
            x.cpu
                .unwrap()
                .total_cmp(&y.cpu.unwrap())
                .then_with(|| y.pid.cmp(&x.pid))
        })
        .cloned();
    s.valid_cpu = own.is_some_and(|p| p.born != 0 && p.cpu.is_some()) && others.clone().any(|p| p.cpu.is_some());
    s.renderer = others
        .clone()
        .filter(|p| p.render())
        .map(|p| {
            ext.clone()
                .filter(|e| e.pid == p.pid)
                .max_by(largest)
                .map(info)
                .unwrap_or_else(|| p.clone())
        })
        .find(Process::busy);
    let front = s.front.and_then(|p| by_pid.get(&p).copied());
    s.task = if game != 0 {
        match (own, s.front) {
            (Some(_), Some(v)) if game == v => Task::Game,
            (Some(_), Some(_)) => Task::Away,
            _ => Task::Unknown,
        }
    } else if s.renderer.is_some() || s.marked {
        Task::Render
    } else if others.clone().any(|p| p.build() && p.cpu.is_some_and(|v| v >= 3.)) {
        Task::Build
    } else if front.is_some_and(|p| p.dev() || p.build()) {
        Task::Development
    } else if front.is_some() {
        Task::Desktop
    } else {
        Task::Unknown
    };
}
#[derive(Default, Debug)]
pub struct Detector {
    last: Option<(u64, u32, u64, String)>,
    cpu: u8,
    gpu: u8,
    release: u8,
    state: Load,
    base: f64,
}
impl Detector {
    pub fn update(&mut self, s: &mut Snapshot) {
        let id = s.game.as_ref().map(|p| (s.epoch, p.pid, p.born, p.adapter.clone()));
        if self.last != id || s.gap {
            *self = Self {
                last: id,
                ..Default::default()
            };
        }
        if s.marked {
            s.load = Load::Marked;
            self.release = 0;
            self.state = Load::Marked;
            return;
        }
        if s.gap || !s.valid_cpu || !s.valid_gpu || s.ac.is_none() {
            self.cpu = 0;
            self.gpu = 0;
            self.release = 0;
            self.state = Load::Unknown;
            s.load = Load::Unknown;
            return;
        }
        let c = s.cpu.as_ref().and_then(|p| p.cpu).unwrap_or(0.) >= 6.0
            || s.other_cpu >= (self.base + 9.).clamp(12., 23.)
            || s.renderer.as_ref().and_then(|p| p.cpu).is_some_and(|v| v >= 4.);
        let g = s.gpu.as_ref().and_then(|p| p.gpu).unwrap_or(0.) >= 8.;
        self.cpu = if c { self.cpu.saturating_add(1) } else { 0 };
        self.gpu = if g { self.gpu.saturating_add(1) } else { 0 };
        if c || g {
            self.release = 0;
            self.state = match (self.cpu >= 3, self.gpu >= 3) {
                (true, true) => Load::Both,
                (true, false) => Load::Cpu,
                (false, true) => Load::Gpu,
                _ => Load::Unknown,
            };
        } else {
            self.base = self.base * 0.94 + s.other_cpu.min(12.) * 0.06;
            self.release = self.release.saturating_add(1);
            if self.release >= 5 {
                self.state = Load::Clear;
            }
        }
        s.load = self.state;
    }
}
