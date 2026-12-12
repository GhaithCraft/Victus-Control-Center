//! A game not in the library (12.8.0). Auto applies profiles only to the games you list. When
//! another program fills the screen (full screen or a borderless window) with the GPU's 3D
//! engine busy for a minute, the app says so once and puts its name in the Games page's box.
//! Nothing changes until you add it: a guess never applies a profile.

use super::{Ms, SECOND};
use std::collections::BTreeSet;

/// How busy the program keeps the GPU's 3D engine, %. A game in play keeps it at 60 to 100 %;
/// video, a desktop app or a browser in full screen at a few percent.
pub const FIND_BUSY: f64 = 40.0;
/// For how long, without a break.
pub const FIND_FOR: Ms = 60 * SECOND;
/// A longer gap between looks (the app paused Auto, the screen went off) starts over.
pub const FIND_GAP: Ms = 15 * SECOND;

/// Programs that fill the screen without being games, or that run games without being one:
/// browsers, video players, presentations, streaming and launchers, and Windows itself.
const NOT_GAMES: &[&str] = &[
    "explorer.exe",
    "dwm.exe",
    "applicationframehost.exe",
    "searchhost.exe",
    "startmenuexperiencehost.exe",
    "shellexperiencehost.exe",
    "lockapp.exe",
    "chrome.exe",
    "msedge.exe",
    "firefox.exe",
    "opera.exe",
    "opera_gx.exe",
    "brave.exe",
    "vivaldi.exe",
    "vlc.exe",
    "mpc-hc64.exe",
    "mpc-hc.exe",
    "mpc-be64.exe",
    "potplayermini64.exe",
    "potplayermini.exe",
    "wmplayer.exe",
    "video.ui.exe",
    "microsoft.media.player.exe",
    "powerpnt.exe",
    "obs64.exe",
    "discord.exe",
    "steam.exe",
    "steamwebhelper.exe",
    "epicgameslauncher.exe",
    "nvidia app.exe",
    "nvidia overlay.exe",
    "victuspointerguardv11.exe",
];

pub fn not_a_game(exe: &str) -> bool {
    NOT_GAMES.contains(&exe.to_lowercase().as_str())
}

/// Follows the program in front from one look to the next (every 5 s while Auto waits for a
/// listed game).
#[derive(Debug, Default)]
pub struct Finder {
    exe: String,
    since: Ms,
    last: Ms,
    /// Named in this run of the app: each program once.
    told: BTreeSet<String>,
}

impl Finder {
    /// One look: the program filling the screen and its GPU 3D use (None: no such program, or
    /// its use unknown). Gives the program's name once it has kept the GPU busy for a minute.
    pub fn look(&mut self, now: Ms, front: Option<(&str, f64)>) -> Option<String> {
        let Some((exe, _)) = front.filter(|(e, b)| *b >= FIND_BUSY && !e.is_empty() && !not_a_game(e)) else {
            self.exe.clear();
            return None;
        };
        let exe = exe.to_lowercase();
        if exe != self.exe || now - self.last > FIND_GAP {
            self.exe = exe.clone();
            self.since = now;
        }
        self.last = now;
        if now - self.since >= FIND_FOR && !self.told.contains(&exe) {
            self.told.insert(exe.clone());
            return Some(exe);
        }
        None
    }
}

/// The GPU 3D engine's use by one process, %, from `\GPU Engine(*)\Utilization Percentage`
/// instances ("pid_1234_luid_..._engtype_3D"): the busiest of its 3D engines.
pub fn gpu_3d(instances: &[(String, f64)], pid: u32) -> Option<f64> {
    let pre = format!("pid_{pid}_");
    instances.iter().filter(|(n, _)| n.starts_with(&pre) && n.ends_with("engtype_3D")).map(|(_, v)| *v).fold(None, |m: Option<f64>, v| Some(m.map_or(v, |m| m.max(v))))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_minute_of_a_busy_gpu() {
        let mut f = Finder::default();
        let run = |f: &mut Finder, from: Ms, to: Ms, front: Option<(&str, f64)>| -> Vec<(Ms, String)> {
            (from..to).step_by(5).filter_map(|t| f.look(t * SECOND, front).map(|e| (t, e))).collect()
        };
        // A minute at 85 %: named once, at the minute.
        assert_eq!(run(&mut f, 0, 200, Some(("Cyberpunk2077.exe", 85.0))), [(60, "cyberpunk2077.exe".to_string())]);
        // A video player, a browser, or a program that hardly uses the GPU: never.
        assert!(run(&mut f, 200, 400, Some(("vlc.exe", 90.0))).is_empty());
        assert!(run(&mut f, 400, 600, Some(("chrome.exe", 70.0))).is_empty());
        assert!(run(&mut f, 600, 800, Some(("Photoshop.exe", 12.0))).is_empty());
        // Another game: a dip under the mark, or a minute away, starts the minute over.
        let busy = |t: Ms| -> Option<(&'static str, f64)> {
            match t {
                1030 => Some(("eldenring.exe", 20.0)),
                1080..=1110 => None,
                _ => Some(("eldenring.exe", 95.0)),
            }
        };
        let got: Vec<Ms> = (1000..1300).step_by(5).filter(|t| f.look(t * SECOND, busy(*t)).is_some()).collect();
        assert_eq!(got, [1175]);
        // The same game again in this run: not named twice.
        assert!(run(&mut f, 2000, 2200, Some(("eldenring.exe", 95.0))).is_empty());
    }

    #[test]
    fn the_gpu_engines_of_a_process() {
        let i = |n: &str, v: f64| (n.to_string(), v);
        let all = [
            i("pid_4120_luid_0x00000000_0x0000C2D6_phys_0_eng_0_engtype_3D", 72.0),
            i("pid_4120_luid_0x00000000_0x0000F0A1_phys_0_eng_0_engtype_3D", 3.0),
            i("pid_4120_luid_0x00000000_0x0000C2D6_phys_0_eng_1_engtype_Copy", 99.0),
            i("pid_41200_luid_0x00000000_0x0000C2D6_phys_0_eng_0_engtype_3D", 50.0),
            i("pid_812_luid_0x00000000_0x0000C2D6_phys_0_eng_4_engtype_VideoDecode", 40.0),
        ];
        assert_eq!(gpu_3d(&all, 4120), Some(72.0));
        assert_eq!(gpu_3d(&all, 812), None);
        assert_eq!(gpu_3d(&all, 7), None);
        assert!(not_a_game("MSEDGE.EXE") && !not_a_game("rdr2.exe"));
    }
}
