//! Files in the program's folder: atomic writes and the event log (device.go writeAtomic,
//! ui.go logf).

use crate::policy::{civil, Ms};
use std::io::Write;
use std::path::Path;

/// Writes `path` through `path.tmp`, flushed to disk, then renamed over it (Windows: a
/// replacing MoveFileEx), so a crash never leaves half a file.
pub fn write_atomic(path: &Path, data: &[u8]) -> std::io::Result<()> {
    let mut tmp = path.as_os_str().to_owned();
    tmp.push(".tmp");
    let tmp = std::path::PathBuf::from(tmp);
    let result = (|| {
        let mut f = std::fs::File::create(&tmp)?;
        f.write_all(data)?;
        f.sync_all()?;
        drop(f);
        std::fs::rename(&tmp, path)
    })();
    if result.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    result
}

/// Go's time.RFC3339 in local time: "2026-11-29T21:03:05+03:00" (or "Z" for UTC).
pub fn rfc3339(ms: Ms, offset_min: i32) -> String {
    let (y, m, d, h, mi, s) = civil(ms, offset_min);
    let zone = if offset_min == 0 {
        "Z".to_string()
    } else {
        let o = offset_min.unsigned_abs();
        format!("{}{:02}:{:02}", if offset_min < 0 { '-' } else { '+' }, o / 60, o % 60)
    };
    format!("{y:04}-{m:02}-{d:02}T{h:02}:{mi:02}:{s:02}{zone}")
}

/// One line of events.log, as logf writes it.
pub fn log_line(ms: Ms, offset_min: i32, text: &str) -> String {
    format!("{} {text}\n", rfc3339(ms, offset_min))
}

/// Appends one line to the log; failures are ignored, as in Go.
pub fn append_log(path: &Path, ms: Ms, offset_min: i32, text: &str) {
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(path) {
        let _ = f.write_all(log_line(ms, offset_min, text).as_bytes());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn log_lines_match_go() {
        assert_eq!(log_line(1_796_397_000_000, 180, "Victus Pointer Guard 12.0.0 started"), "2026-12-04T18:10:00+03:00 Victus Pointer Guard 12.0.0 started\n");
        assert_eq!(rfc3339(0, 0), "1970-01-01T00:00:00Z");
    }

    #[test]
    fn atomic_write_replaces() {
        let dir = std::env::temp_dir().join(format!("vcc-store-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let p = dir.join("settings.json");
        write_atomic(&p, b"one").unwrap();
        write_atomic(&p, b"two").unwrap();
        assert_eq!(std::fs::read(&p).unwrap(), b"two");
        assert!(!dir.join("settings.json.tmp").exists());
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
