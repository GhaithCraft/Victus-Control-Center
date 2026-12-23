//! A journaled per-game RTSS override. The caller supplies the installed SDK
//! operations. Never request a global profile or replace a stricter limit.
use serde::{Deserialize, Serialize};
use std::{fs, io::ErrorKind, path::Path};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Limit {
    pub value: u32,
    pub denominator: Option<u32>,
}
impl Limit {
    fn for_goal(self, target: u32) -> Self {
        Self {
            value: target,
            denominator: self.denominator.map(|_| 1),
        }
    }
    fn divisor(self) -> u32 {
        self.denominator.unwrap_or(1).max(1)
    }
    fn valid(self) -> bool {
        self.value <= 10_000_000 && self.divisor() <= 1_000_000
    }
    fn same(self, other: Self) -> bool {
        self.value == other.value && self.divisor() == other.divisor()
    }
}
pub fn valid_name(name: &str) -> bool {
    name.len() > 4
        && !name.bytes().any(|c| c.is_ascii_uppercase())
        && !matches!(
            name.split('.').next(),
            Some("con" | "nul" | "prn" | "aux" | "conin$" | "conout$")
        )
        && name.len() <= 200
        && name.ends_with(".exe")
        && name.trim() == name
        && name.as_bytes()[0].is_ascii_alphanumeric()
        && !name.contains("..")
        && name.bytes().all(|ch| ch.is_ascii_alphanumeric() || b" ._-+()".contains(&ch))
        && !matches!(
            name,
            "global.exe" | "rtss.exe" | "dwm.exe" | "explorer.exe" | "msiafterburner.exe"
        )
}
/// One change to a game's profile, as handed to the elevated helper. Only the two edits the
/// journal code makes exist here, for one checked game name and until a deadline.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Edit {
    Write(Limit),
    Remove,
}
impl Edit {
    pub fn text(self) -> String {
        match self {
            Edit::Remove => "remove".into(),
            Edit::Write(Limit { value, denominator: None }) => format!("{value}"),
            Edit::Write(Limit { value, denominator: Some(d) }) => format!("{value}/{d}"),
        }
    }
    /// `until` and `now` are in milliseconds. A late helper must not act: the program that
    /// asked has given up by then and has removed its recovery record.
    pub fn parse(game: &str, text: &str, until: &str, now: i64) -> Option<Self> {
        let left = until.parse::<i64>().ok()?.checked_sub(now)?;
        if !valid_name(game) || !(1..=EDIT_WAIT_MS).contains(&left) {
            return None;
        }
        if text == "remove" {
            return Some(Edit::Remove);
        }
        let (value, denominator) = match text.split_once('/') {
            Some((v, d)) => (v, Some(d.parse().ok()?)),
            None => (text, None),
        };
        let limit = Limit { value: value.parse().ok()?, denominator };
        limit.valid().then_some(Edit::Write(limit))
    }
}
/// How long a helper may take to start writing.
pub const EDIT_WAIT_MS: i64 = 4000;
/// Methods are only invoked after checking the profile name.
pub trait Profiles {
    fn file(&self, name: &str) -> Result<Option<Vec<u8>>, String>;
    fn read(&self, name: &str) -> Result<Limit, String>;
    fn write(&self, name: &str, value: Limit) -> Result<(), String>;
    fn remove_created(&self, name: &str) -> Result<(), String>;
}
#[derive(Debug, Serialize, Deserialize)]
struct Change {
    game: String,
    before: Limit,
    during: Limit,
    new_profile: bool,
    created_bytes: Option<Vec<u8>>,
}
impl Change {
    fn save(&self, path: &Path) -> Result<(), String> {
        let bytes = serde_json::to_vec(&self).map_err(|e| e.to_string())?;
        crate::store::write_atomic(path, &bytes).map_err(|e| format!("cannot journal RTSS limit ({e})"))
    }
}
pub fn apply(api: &impl Profiles, path: &Path, game: &str, target: u32) -> Result<String, String> {
    apply_inner(api, path, game, target, None)
}
fn apply_inner(api: &impl Profiles, path: &Path, game: &str, target: u32, expected: Option<Limit>) -> Result<String, String> {
    if !valid_name(game) || !(1..=360).contains(&target) {
        return Err("unsupported game name or FPS".into());
    }
    if path.try_exists().map_err(|e| e.to_string())? {
        return Err("restore still pending".into());
    }
    let file = api.file(game)?;
    let before = api.read(game)?;
    if expected.is_some_and(|v| !v.same(before) || file.is_none()) {
        return Err("external FPS change kept".into());
    }
    if !before.valid() {
        return Err("unsupported prior limit".into());
    }
    if before.value > 0 && before.value as u64 <= target as u64 * before.divisor() as u64 {
        return Ok(format!(
            "Existing limit {:.2} FPS kept",
            before.value as f64 / before.divisor() as f64
        ));
    }
    let during = before.for_goal(target);
    let mut change = Change {
        game: game.to_owned(),
        before,
        during,
        new_profile: file.is_none(),
        created_bytes: None,
    };
    change.save(path)?;
    if !matches!((api.file(game),api.read(game)),(Ok(ref original),Ok(limit)) if file==*original && limit==before) {
        fs::remove_file(path).map_err(|e| e.to_string())?;
        return Err("profile changed before apply".into());
    }
    let result = (|| {
        api.write(game, during)?;
        let saved = api
            .file(game)?
            .ok_or_else(|| "RTSS did not save a game profile".to_string())?;
        if change.new_profile {
            change.created_bytes = Some(saved);
            change.save(path)?;
        }
        if !api.read(game)?.same(during) {
            return Err("limit verification failed".into());
        }
        Ok(format!("RTSS profile verified at {target} FPS"))
    })();
    if result.is_err() {
        restore(api, path)?;
    }
    result
}

/// RTSS stamps the time of every save into the profile. The temporary limit saves it again, so
/// that line alone does not mean someone edited it.
fn same_profile(a: &[u8], b: &[u8]) -> bool {
    let settings = |bytes: &[u8]| -> Vec<Vec<u8>> {
        bytes.split(|c| *c == b'\n').filter(|l| !l.starts_with(b"Timestamp=")).map(<[u8]>::to_vec).collect()
    };
    settings(a) == settings(b)
}

pub fn restore(api: &impl Profiles, path: &Path) -> Result<String, String> {
    let record = match fs::read(path) {
        Ok(v) => v,
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(String::new()),
        Err(e) => return Err(e.to_string()),
    };
    let c: Change = serde_json::from_slice(&record).map_err(|_| "unreadable RTSS recovery record")?;
    if !valid_name(&c.game)
        || !c.before.valid()
        || !(1..=360).contains(&c.during.value)
        || c.during != c.before.for_goal(c.during.value)
    {
        return Err("invalid RTSS recovery record".into());
    }
    let mut status = "previous RTSS limit restored";
    if let Some(bytes) = api.file(&c.game)? {
        let now = api.read(&c.game)?;
        if !now.same(c.during) {
            status = if now.same(c.before) {
                "RTSS already restored"
            } else {
                "external FPS change kept"
            };
        } else if c.new_profile && c.created_bytes.as_ref().is_some_and(|created| same_profile(created, &bytes)) {
            // Never delete a pre-existing profile or a generated profile subsequently edited.
            api.remove_created(&c.game)?;
            if api.file(&c.game)?.is_some() {
                return Err("temporary profile still present".into());
            }
        } else {
            api.write(&c.game, c.before)?;
            if !api.read(&c.game)?.same(c.before) {
                return Err("RTSS restore not verified".into());
            }
        }
    } else if !c.new_profile {
        status = "externally removed profile left alone";
    }
    fs::remove_file(path).map_err(|e| e.to_string())?;
    Ok(format!("{} · {status}", c.game))
}

/// A child limit can only be installed on a verified profile we own.
/// Its independent journal restores the game limit before session recovery.
pub fn scoped(api: &impl Profiles, main: &Path, child: &Path, game: &str, goal: u32, fps: u32) -> Result<String, String> {
    let record: Change = serde_json::from_slice(&fs::read(main).map_err(|e| e.to_string())?).map_err(|_| "invalid parent limit")?;
    if !valid_name(game)
        || game != record.game
        || goal > 360
        || fps >= goal
        || !matches!(fps, 30 | 60)
        || !record.during.same(Limit {
            value: goal,
            denominator: None,
        })
        || api.file(game)?.is_none()
        || !api.read(game)?.same(record.during)
    {
        return Err("external FPS change kept".into());
    }
    apply_inner(api, child, game, fps, Some(record.during))
}
