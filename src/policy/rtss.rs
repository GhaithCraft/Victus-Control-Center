//! The stable prefix of RTSSSharedMemoryV2 (RTSS SDK, RTSSSharedMemory.h).
//! Only a game already in the Auto scan can supply an FPS reading. No OSD data is read.
use super::sample::finite;

const HEADER: usize = 36;
const PREFIX: usize = 280;
const FRESH_MS: u32 = 3_000;

/// Read a bounded prefix twice. RTSS can publish a new interval while we are reading.
/// Input offsets are aligned byte offsets, with the whole word inside the mapping.
pub fn game_rate(len: usize, word: impl Fn(usize) -> u32, game: &str, pids: &[u32], now: u32) -> Option<f64> {
    if game.is_empty() || game.eq_ignore_ascii_case("dwm.exe") || pids.is_empty() || len < HEADER {
        return None;
    }
    let header = || [word(0), word(4), word(8), word(12), word(16)];
    let h = header();
    let [sig, version, stride, start, count] = h;
    if sig != u32::from_be_bytes(*b"RTSS") || version >> 16 != 2 {
        return None;
    }
    let (stride, start, count) = (stride as usize, start as usize, count as usize);
    if stride < PREFIX
        || stride % 4 != 0
        || start < HEADER
        || start % 4 != 0
        || !(1..=1024).contains(&count)
        || start.checked_add(stride.checked_mul(count)?)? > len
    {
        return None;
    }
    let mut result = None;
    for i in 0..count {
        let p = start + i * stride;
        let pid = word(p);
        if pid == 0 || !pids.contains(&pid) {
            continue;
        }
        let snapshot = || {
            let mut bytes = [0u8; PREFIX];
            for j in (0..PREFIX).step_by(4) {
                bytes[j..j + 4].copy_from_slice(&word(p + j).to_le_bytes());
            }
            bytes
        };
        let b = snapshot();
        if b != snapshot() || b[..4] != pid.to_le_bytes() {
            continue;
        }
        let name = &b[4..264];
        let Some(end) = name.iter().position(|&c| c == 0) else {
            continue;
        };
        let base = name[..end].rsplit(|&ch| ch == b'\\' || ch == b'/').next()?;
        if !base.eq_ignore_ascii_case(game.as_bytes()) {
            continue;
        }
        let get = |j| u32::from_le_bytes(b[j..j + 4].try_into().unwrap());
        let (t0, t1, frames) = (get(268), get(272), get(276));
        let dt = t1.wrapping_sub(t0);
        if t0 == 0 || !(50..=5000).contains(&dt) || now.wrapping_sub(t1) > FRESH_MS {
            continue;
        }
        let fps = 1000.0 * frames as f64 / dt as f64;
        if finite(fps, 1.0, 1000.0) {
            // More than one active instance would make attribution ambiguous.
            if result.is_some() {
                return None;
            }
            result = Some(fps);
        }
    }
    if h == header() {
        result
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const OFF: usize = 256;
    const STEP: usize = 512;
    fn put(b: &mut [u8], p: usize, v: u32) {
        b[p..p + 4].copy_from_slice(&v.to_le_bytes());
    }
    fn example() -> Vec<u8> {
        let mut b = vec![0; OFF + 2 * STEP];
        b[..4].copy_from_slice(b"SSTR");
        put(&mut b, 4, 0x20013);
        put(&mut b, 8, STEP as u32);
        put(&mut b, 12, OFF as u32);
        put(&mut b, 16, 2);
        for (i, pid, path, n) in [(0, 42, "dwm.exe", 144), (1, 75, r"C:\Games\RDR2.exe", 87)] {
            let p = OFF + i * STEP;
            put(&mut b, p, pid);
            b[p + 4..p + 4 + path.len()].copy_from_slice(path.as_bytes());
            put(&mut b, p + 268, 9000);
            put(&mut b, p + 272, 10000);
            put(&mut b, p + 276, n);
        }
        b
    }
    fn read(b: &[u8], pids: &[u32], now: u32) -> Option<f64> {
        game_rate(
            b.len(),
            |i| u32::from_le_bytes(b[i..i + 4].try_into().unwrap()),
            "rdr2.exe",
            pids,
            now,
        )
    }
    #[test]
    fn exact_name_and_live_pid_only() {
        let b = example();
        assert_eq!(read(&b, &[42, 75], 10100), Some(87.0));
        assert_eq!(read(&b, &[42], 10100), None);
        assert_eq!(read(&b, &[99], 10100), None);
        assert_eq!(read(&b, &[75], 14500), None);
        assert_eq!(read(&b, &[75], 9800), None);
    }
    #[test]
    fn validates_mapping_and_counter_rollover() {
        let mut b = example();
        for len in 0..b.len() {
            assert_eq!(read(&b[..len], &[75], 10100), None);
        }
        for (i, v) in [
            (0, 0xdead),
            (4, 0x10010),
            (8, 12),
            (8, u32::MAX - 3),
            (12, 33),
            (16, u32::MAX),
            (OFF + STEP + 276, 0),
            (OFF + STEP + 268, 10000),
            (OFF + STEP + 276, 30000),
        ] {
            let mut x = b.clone();
            put(&mut x, i, v);
            assert_eq!(read(&x, &[75], 10100), None);
        }
        put(&mut b, OFF + STEP + 268, u32::MAX - 499);
        put(&mut b, OFF + STEP + 272, 500);
        assert_eq!(read(&b, &[75], 700), Some(87.0));
    }
    #[test]
    fn skips_a_torn_update() {
        let b = example();
        let count = std::cell::Cell::new(0);
        assert_eq!(
            game_rate(
                b.len(),
                |i| {
                    if i == OFF + STEP + 276 {
                        count.set(count.get() + 1);
                        return 80 + count.get();
                    }
                    u32::from_le_bytes(b[i..i + 4].try_into().unwrap())
                },
                "rdr2.exe",
                &[75],
                10100
            ),
            None
        );
    }
}
