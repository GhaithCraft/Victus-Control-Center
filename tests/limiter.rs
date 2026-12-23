//! Test the same journal and restoration code as Windows with an in-memory SDK.
use std::{cell::Cell, fs, path::PathBuf};
use victus::policy::limiter::*;
const GAME: &str = "rdr2.exe";
fn limit(v: u32) -> Limit {
    Limit {
        value: v,
        denominator: Some(1),
    }
}
struct Mock {
    path: PathBuf,
    now: Cell<Limit>,
    exists: Cell<bool>,
    writes: Cell<u32>,
    fail: Cell<bool>,
    edits: Cell<u8>,
    saves: Cell<u32>,
    rejected: Cell<bool>,
    remove_fails: Cell<bool>,
}
impl Mock {
    fn new(x: Limit, exists: bool) -> Self {
        static ID: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
        let dir = std::env::temp_dir().join(format!(
            "victus-test-{}-{}",
            std::process::id(),
            ID.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
        ));
        fs::create_dir(&dir).unwrap();
        Self {
            path: dir.join("rtss.json"),
            now: Cell::new(x),
            exists: Cell::new(exists),
            writes: Cell::new(0),
            fail: Cell::new(false),
            edits: Cell::new(0),
            saves: Cell::new(0),
            rejected: Cell::new(false),
            remove_fails: Cell::new(false),
        }
    }
    fn apply(&self) -> Result<String, String> {
        apply(self, &self.path, GAME, 90)
    }
    fn restore(&self) -> Result<String, String> {
        restore(self, &self.path)
    }
}
impl Drop for Mock {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(self.path.parent().unwrap());
    }
}
impl Profiles for Mock {
    fn file(&self, name: &str) -> Result<Option<Vec<u8>>, String> {
        assert_eq!(name, GAME);
        Ok(self.exists.get().then(|| {
            format!("Timestamp={}\r\nOther={}\r\nLimit={}\r\n", self.saves.get(), self.edits.get(), self.now.get().value).into_bytes()
        }))
    }
    fn read(&self, name: &str) -> Result<Limit, String> {
        assert_eq!(name, GAME);
        Ok(self.now.get())
    }
    fn write(&self, name: &str, v: Limit) -> Result<(), String> {
        assert_eq!(name, GAME);
        assert!(self.path.is_file(), "journal must precede every write");
        if self.fail.get() {
            return Err("mock refusal".into());
        }
        if !self.rejected.get() {
            self.now.set(v);
            self.exists.set(true)
        }
        self.saves.set(self.saves.get() + 1);
        self.writes.set(self.writes.get() + 1);
        Ok(())
    }
    fn remove_created(&self, name: &str) -> Result<(), String> {
        assert_eq!(name, GAME);
        if self.remove_fails.get() {
            return Err("locked".into());
        }
        self.exists.set(false);
        Ok(())
    }
}
#[test]
fn original_limits_and_fractional_precision() {
    for l in [
        limit(0),
        limit(165),
        Limit {
            value: 14401,
            denominator: Some(100),
        },
        Limit {
            value: 150,
            denominator: None,
        },
        Limit {
            value: 150,
            denominator: Some(0),
        },
    ] {
        let a = Mock::new(l, true);
        a.apply().unwrap();
        assert_eq!(a.now.get().value, 90);
        assert!(a.path.exists());
        assert!(a.apply().is_err());
        a.restore().unwrap();
        assert!(!a.path.exists());
        assert_eq!(a.now.get(), l);
        assert_eq!(a.writes.get(), 2);
        assert!(a.exists.get());
    }
}
#[test]
fn never_relax_a_lower_cap() {
    for l in [
        limit(90),
        limit(60),
        Limit {
            value: 5994,
            denominator: Some(100),
        },
    ] {
        let a = Mock::new(l, true);
        assert!(a.apply().unwrap().contains("kept"));
        assert_eq!(a.writes.get(), 0);
        assert!(!a.path.exists());
    }
}
#[test]
fn only_remove_unchanged_new_profile() {
    let a = Mock::new(limit(0), false);
    a.apply().unwrap();
    assert!(a.exists.get());
    a.restore().unwrap();
    assert!(!a.exists.get());
    assert!(!a.path.exists());
    let b = Mock::new(limit(0), false);
    b.apply().unwrap();
    b.edits.set(1);
    b.restore().unwrap();
    assert!(b.exists.get());
    assert_eq!(b.now.get().value, 0);
}
#[test]
fn preserve_external_limit_or_removed_profile() {
    for exists in [false, true] {
        let a = Mock::new(limit(144), exists);
        a.apply().unwrap();
        a.now.set(limit(72));
        a.restore().unwrap();
        assert_eq!(a.now.get(), limit(72));
        assert!(a.exists.get())
    }
    let a = Mock::new(limit(144), true);
    a.apply().unwrap();
    a.exists.set(false);
    a.restore().unwrap();
    assert_eq!(a.writes.get(), 1);
    assert!(!a.exists.get());
}
#[test]
fn restoration_retries_after_failure_or_restart() {
    let a = Mock::new(limit(144), true);
    a.apply().unwrap();
    a.fail.set(true);
    assert!(a.restore().is_err() && a.path.exists());
    let b = Mock::new(limit(90), true);
    fs::copy(&a.path, &b.path).unwrap();
    b.restore().unwrap();
    assert_eq!(b.now.get(), limit(144));
    assert!(!b.path.exists());
    let c = Mock::new(limit(0), false);
    c.apply().unwrap();
    c.remove_fails.set(true);
    assert!(c.restore().is_err() && c.path.exists());
    c.remove_fails.set(false);
    c.restore().unwrap();
    assert!(!c.exists.get());
}
#[test]
fn readback_or_journal_failure_never_claims_success() {
    let a = Mock::new(limit(120), true);
    a.rejected.set(true);
    assert!(a.apply().is_err());
    assert_eq!(a.now.get(), limit(120));
    let b = Mock::new(limit(144), true);
    fs::write(&b.path, b"bad record").unwrap();
    assert!(b.apply().is_err() && b.restore().is_err());
    assert_eq!(b.writes.get(), 0);
    assert!(b.path.exists());
    let c = Mock::new(limit(144), true);
    let path = c.path.join("invalid");
    assert!(apply(&c, &path, GAME, 90).is_err());
    assert_eq!(c.writes.get(), 0);
}
#[test]
fn never_pass_global_or_path_to_sdk() {
    let a = Mock::new(limit(0), true);
    for name in [
        "",
        "Global",
        "global.exe",
        "..\\rdr2.exe",
        "rdr2.exe.cfg",
        "game:bad.exe",
        "/bad.exe",
        "rtss.exe",
        "rdr2.exe\0.exe",
        "dwm.exe",
        "x..exe",
    ] {
        assert!(apply(&a, &a.path, name, 90).is_err(), "{name}");
    }
    assert!(!a.path.exists());
    assert!(valid_name("game-win64_shipping.exe"));
}
#[test]
fn helper_accepts_only_one_fresh_edit_of_a_game() {
    let now = 1_000_000;
    let until = (now + EDIT_WAIT_MS).to_string();
    for edit in [
        Edit::Remove,
        Edit::Write(limit(120)),
        Edit::Write(Limit { value: 0, denominator: None }),
        Edit::Write(Limit { value: 5994, denominator: Some(100) }),
    ] {
        assert_eq!(Edit::parse(GAME, &edit.text(), &until, now), Some(edit));
    }
    for name in ["", "global.exe", "..\\x.exe", "RDR2.exe", "rtss.exe"] {
        assert_eq!(Edit::parse(name, "120/1", &until, now), None, "{name}");
    }
    for text in ["", "x", "120/", "/1", "-1", "120/1/1", "10000001", "delete"] {
        assert_eq!(Edit::parse(GAME, text, &until, now), None, "{text}");
    }
    for late in [now, now - 1, now + EDIT_WAIT_MS + 1] {
        assert_eq!(Edit::parse(GAME, "120/1", &late.to_string(), now), None);
    }
    assert_eq!(Edit::parse(GAME, "120/1", "soon", now), None);
}
#[test]
fn a_background_limit_does_not_leave_the_new_profile_behind() {
    let a = Mock::new(limit(0), false);
    let child = a.path.with_file_name("child.json");
    a.apply().unwrap();
    scoped(&a, &a.path, &child, GAME, 90, 30).unwrap();
    assert_eq!(a.now.get().value, 30);
    restore(&a, &child).unwrap();
    assert_eq!(a.now.get().value, 90);
    a.restore().unwrap();
    assert!(!a.exists.get());
}
