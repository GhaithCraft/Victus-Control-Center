use victus::policy::{frame_stream::*, sample::SensorSample};
fn empty(pos: u32) -> Snapshot {
    Snapshot {
        pid: 75,
        pos,
        us: [0; SLOTS],
    }
}
fn push(s: &mut Snapshot, v: impl IntoIterator<Item = u32>) {
    for us in v {
        s.us[s.pos as usize % 1024] = us;
        s.pos = s.pos.wrapping_add(1);
    }
}
fn mapping() -> Vec<u32> {
    let mut b = vec![0; 128 + 1536];
    b[..5].copy_from_slice(&[0x52545353, 0x20005, 6144, 512, 1]);
    let a = &mut b[128..];
    a[0] = 75;
    a[1] = u32::from_le_bytes(*b"RDR2");
    a[2] = u32::from_le_bytes(*b".exe");
    a[68] = 22_000;
    a[231] = 11_111;
    a[1255] = 1;
    b
}
#[test]
fn rtss_sdk_layout_and_name() {
    let b = mapping();
    let read = |g, p: &[u32], t| snapshot(b.len() * 4, |o| b[o / 4], g, p, t);
    let r = read("rdr2.exe", &[75], 22003).unwrap();
    assert_eq!((r.pid, r.pos, r.us[0]), (75, 1, 11111));
    assert!(read("rdr2.exe", &[75, 76], 22003).is_none());
    assert!(read("rdr2.exe", &[73], 22003).is_none());
    assert!(read("rdr2.exe", &[75], 26000).is_none());
    assert!(read("other.exe", &[75], 22000).is_none());
}
#[test]
fn corrupt_or_torn_layout_dropped() {
    let b = mapping();
    for (i, v) in [(0, 0), (1, 0x20004), (2, 5020), (2, 6143), (3, 0), (4, 0), (4, u32::MAX)] {
        let mut bad = b.clone();
        bad[i] = v;
        assert!(snapshot(bad.len() * 4, |o| bad[o / 4], "rdr2.exe", &[75], 22001).is_none())
    }
    for n in 0..b.len() * 4 {
        assert!(snapshot(
            n,
            |o| {
                assert!(o + 4 <= n);
                b[o / 4]
            },
            "rdr2.exe",
            &[75],
            22001
        )
        .is_none())
    }
    let reads = std::cell::Cell::new(0);
    assert!(snapshot(
        b.len() * 4,
        |o| {
            if o / 4 == 128 + 1255 {
                reads.set(reads.get() + 1);
                reads.get()
            } else {
                b[o / 4]
            }
        },
        "rdr2.exe",
        &[75],
        22001
    )
    .is_none());
}
#[test]
fn raw_lows_are_from_the_slowest_frames() {
    let mut f = Stream::default();
    let mut s = empty(0);
    f.poll(0, Some(s.clone()), 90);
    for k in 1..=10 {
        let mut frames = [10000; 100];
        if k == 5 {
            frames[0] = 50000;
            frames[1] = 100000;
        }
        push(&mut s, frames);
        f.poll(k * 1000, Some(s.clone()), 90);
        if k == 1 {
            assert_eq!(f.finish().low01, None)
        }
    }
    let a = f.finish();
    assert_eq!(a.n, 1000);
    assert_eq!(a.stalls, 1);
    assert_eq!(a.stall_us, 150000);
    assert_eq!(a.longest_us, 100000);
    assert!((a.low1.unwrap() - 1e7 / 230000.).abs() < 1e-9);
    assert_eq!(a.low01, Some(10.0));
    assert!((a.mean_ms - 10.13).abs() < 1e-8);
}
#[test]
fn modulo_cursor_and_wraparound() {
    for start in [1000, u32::MAX - 50] {
        let mut s = empty(start);
        let mut f = Stream::default();
        f.poll(0, Some(s.clone()), 90);
        push(&mut s, [10_000; 100]);
        if start == 1000 {
            s.pos %= 1024
        }
        f.poll(1000, Some(s.clone()), 90);
        f.poll(2000, Some(s.clone()), 90);
        assert_eq!(f.finish().n, 100);
    }
}
#[test]
fn late_missing_or_reset_intervals_not_replayed() {
    let mut f = Stream::default();
    let mut s = empty(30);
    f.poll(0, Some(s.clone()), 90);
    push(&mut s, [10_000; 100]);
    f.poll(10000, Some(s.clone()), 90);
    f.poll(11000, None, 90);
    f.poll(12000, Some(s.clone()), 90);
    push(&mut s, [1111; 1250]);
    f.poll(13000, Some(s.clone()), 90);
    s.pid = 90;
    push(&mut s, [10_000; 100]);
    f.poll(14000, Some(s.clone()), 90);
    assert_eq!(f.finish().n, 0);
    assert!(f.finish().gaps >= 4);
    push(&mut s, [10_000; 100]);
    f.poll(15000, Some(s), 90);
    assert_eq!(f.finish().n, 100);
}
#[test]
fn two_distinct_hitches_and_sensor_overlap() {
    let mut f = Stream::default();
    let mut s = empty(0);
    f.poll(0, Some(s.clone()), 90);
    let mut x = SensorSample {
        gpu_clock_mhz: Some(2600.),
        ..Default::default()
    };
    f.associate(&x, 3100, false);
    let mut a = [10000; 100];
    a[2] = 40_000;
    a[38] = 80_000;
    push(&mut s, a);
    f.poll(1000, Some(s), 90);
    x.vram_pct = Some(96.);
    x.gpu_limit_power = Some(true);
    x.gpu_clock_mhz = Some(2000.);
    x.throttle = true;
    x.temp = 90.;
    assert_eq!(f.associate(&x, 3200, true), 2);
    assert_eq!(f.associate(&x, 3200, true), 0);
    let a = f.finish();
    assert_eq!(
        [
            a.near_power,
            a.near_heat,
            a.near_throttle,
            a.near_clock,
            a.near_cap_change,
            a.near_vram
        ],
        [2; 6]
    );
}
#[test]
fn a_slow_target_is_not_a_stutter() {
    let mut f = Stream::default();
    let mut s = empty(0);
    f.poll(0, Some(s.clone()), 30);
    push(&mut s, [33334; 30]);
    f.poll(1000, Some(s), 30);
    let a = f.finish();
    assert_eq!(a.n, 30);
    assert_eq!(a.stalls, 0);
    assert!(a.low1.is_none());
}
#[test]
fn raw_windows_are_consumed_once_and_reset_on_gap() {
    let mut f = Stream::default();
    let mut s = empty(0);
    f.poll(0, Some(s.clone()), 90);
    let mut a = [10_000; 100];
    a[49] = 50_000;
    push(&mut s, a);
    f.poll(1000, Some(s.clone()), 90);
    assert_eq!(f.take_low(), Some(20.));
    assert_eq!(f.take_low(), None);
    push(&mut s, a);
    f.poll(2000, Some(s), 90);
    f.gap();
    assert_eq!(f.take_low(), None);
    assert_eq!(f.finish().n, 200);
}
