//! A user preference shared by the control center and both setup wizards.
//! It lives separately so changing the language never rewrites game profiles.
use std::{
    path::PathBuf,
    sync::{
        atomic::{AtomicBool, Ordering},
        OnceLock,
    },
};
fn path() -> Option<PathBuf> {
    let dir = PathBuf::from(std::env::var_os("LOCALAPPDATA")?);
    dir.is_absolute()
        .then(|| dir.join("VictusPointerGuardV11").join("ui-language.txt"))
}
fn preference() -> &'static AtomicBool {
    static VALUE: OnceLock<AtomicBool> = OnceLock::new();
    VALUE.get_or_init(|| {
        let stored = path().and_then(|p| std::fs::read_to_string(p).ok());
        AtomicBool::new(crate::arabic::preferred_arabic(stored.as_deref()))
    })
}
pub fn arabic() -> bool {
    preference().load(Ordering::Relaxed)
}
pub fn toggle() -> std::io::Result<()> {
    let new = !preference().fetch_xor(true, Ordering::Relaxed);
    let p = path().ok_or_else(|| std::io::Error::other("LocalAppData unavailable"))?;
    if let Some(dir) = p.parent() {
        std::fs::create_dir_all(dir)?
    }
    crate::store::write_atomic(&p, if new { b"ar" } else { b"en" })
}
pub fn display(text: &str) -> String {
    if arabic() {
        crate::arabic::tr(text)
    } else {
        text.to_owned()
    }
}
pub fn flags(flags: u32) -> u32 {
    use windows_sys::Win32::UI::WindowsAndMessaging::{MB_RIGHT, MB_RTLREADING};
    if arabic() {
        flags | MB_RIGHT | MB_RTLREADING
    } else {
        flags
    }
}
