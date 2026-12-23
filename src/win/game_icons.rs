//! Icons of the listed games, read from their own executables. A path comes from Browse EXE,
//! from the running game or from the shell's record of started programs.
use crate::policy::hwinfo_launch::win_base;
use crate::win::app::App;
use crate::win::hwinfo::file_exists;
use crate::win::sys::wide;
use std::collections::{BTreeMap, BTreeSet};
use std::ptr::{null, null_mut};
use windows_sys::Win32::System::Registry::{RegCloseKey, RegEnumValueW, RegOpenKeyExW, HKEY_CURRENT_USER, KEY_READ};
use windows_sys::Win32::UI::Shell::ExtractIconExW;

/// The program named by a MuiCache value, such as `C:\Games\a.exe.FriendlyAppName`.
fn started_program(value: &str) -> Option<&str> {
    value.strip_suffix(".FriendlyAppName")
}

fn started_programs() -> Vec<String> {
    let key = wide(r"Software\Classes\Local Settings\Software\Microsoft\Windows\Shell\MuiCache");
    let mut out = Vec::new();
    unsafe {
        let mut h = null_mut();
        if RegOpenKeyExW(HKEY_CURRENT_USER, key.as_ptr(), 0, KEY_READ, &mut h) != 0 {
            return out;
        }
        let mut name = vec![0u16; 16384];
        for i in 0.. {
            let mut n = name.len() as u32;
            if RegEnumValueW(h, i, name.as_mut_ptr(), &mut n, null(), null_mut(), null_mut(), null_mut()) != 0 {
                break;
            }
            out.extend(started_program(&String::from_utf16_lossy(&name[..n as usize])).map(str::to_owned));
        }
        RegCloseKey(h);
    }
    out
}

/// A local file with an icon. Network paths could stall the window.
fn has_icon(path: &str) -> bool {
    path.as_bytes().get(1..3) == Some(b":\\")
        && file_exists(path)
        && unsafe { ExtractIconExW(wide(path).as_ptr(), -1, null_mut(), null_mut(), 0) } > 0
}

/// Game name to the executable that supplies its icon. A saved path comes first.
pub fn find(names: &BTreeSet<String>, saved: &BTreeMap<String, String>) -> BTreeMap<String, String> {
    let mut icons = BTreeMap::new();
    for path in saved.values().cloned().chain(started_programs()) {
        let name = win_base(&path).to_lowercase();
        if names.contains(&name) && !icons.contains_key(&name) && has_icon(&path) {
            icons.insert(name, path);
        }
    }
    icons
}

impl App {
    pub(super) fn refresh_icons(&mut self) {
        self.game_icons = find(&self.game_names, &self.saved.game_paths);
    }

    pub(super) fn learn_game(&mut self, path: &str) {
        let name = win_base(path).to_lowercase();
        if self.game_names.contains(&name) && self.saved.game_paths.get(&name).is_none_or(|p| p != path) {
            self.saved.game_paths.insert(name, path.into());
            if let Err(e) = self.save_settings() {
                crate::logf!("Could not save the game's location: {e}");
            }
            self.refresh_icons();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn saved_path_supplies_the_icon_and_missing_files_do_not() {
        assert_eq!(started_program(r"C:\Games\a.exe.FriendlyAppName"), Some(r"C:\Games\a.exe"));
        assert_eq!(started_program(r"C:\Games\a.exe.ApplicationCompany"), None);
        let explorer = format!(r"{}\explorer.exe", std::env::var("SystemRoot").unwrap());
        let names = BTreeSet::from(["explorer.exe".to_string(), "victus-no-such-game.exe".to_string()]);
        let saved = BTreeMap::from([
            ("explorer.exe".to_string(), explorer.clone()),
            ("victus-no-such-game.exe".to_string(), r"C:\none\victus-no-such-game.exe".to_string()),
        ]);
        assert_eq!(find(&names, &saved), BTreeMap::from([("explorer.exe".to_string(), explorer)]));
    }
}
