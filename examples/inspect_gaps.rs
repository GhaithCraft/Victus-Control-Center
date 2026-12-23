//! Reproduce the two simulated cases in the 15.1 review. No OS power or device calls.
//! cargo run --locked --example inspect_gaps
use victus::policy::{
    auto_profile::{new_auto_session, AutoProfileConfig, ProfileStore},
    center::{apply_if_owned, restore_owned},
    sample::SensorSample,
    session_report::{Extras, Recorder},
    tuning::review,
};

struct FakePower {
    values: [u32; 5],
    writes: usize,
}
impl ProfileStore for FakePower {
    fn read_profile(&mut self, _: usize) -> Result<[u32; 5], String> {
        Ok(self.values)
    }
    fn write_profile(&mut self, i: usize, value: u32) -> Result<(), String> {
        self.writes += 1;
        if self.writes == 2 || self.writes == 3 {
            return Err("second write and first rollback fail".to_owned());
        }
        self.values[i] = value;
        Ok(())
    }
    fn activate(&mut self) -> Result<(), String> { Ok(()) }
}

fn main() {
    let config = AutoProfileConfig {
        cap: 3100, restore_previous: true, adaptive: true, target_temp: 78, floor: 2800,
        ..Default::default()
    };
    let mut session = new_auto_session(&config, [0, 0, 2, 0, 0]);
    session.game = "test.exe".into();
    let old = session.target;
    let mut fake = FakePower { values: old, writes: 0 };
    let result = apply_if_owned(&mut fake, 3, old, session.plan(3000));
    // Same comparison as finish_auto_session with an already-verified previous target.
    let (restore, external) = restore_owned(&session, fake.values, None);
    println!("write={result:?} original={:?} verified={old:?} left={:?} planned={restore:?} external={external}",
        session.restore, fake.values);
    let mut rec = Recorder::new("test.exe", 0);
    for i in 1..=12 {
        let x = SensorSample {
            poll: i * 5, fps: 90., fps_group: "rtss [test.exe]".into(),
            temp: f64::NAN, watts: f64::NAN, gpu: f64::NAN, gpu_watts: f64::NAN, gpu_usage: f64::NAN,
            ..Default::default()
        };
        rec.add(&x, 3100, &Extras::default());
    }
    let r = rec.finish(61).expect("12 samples over one minute");
    let summary = review(&[r], "test.exe", 0);
    println!("RTSS-only: {} / {}", summary.workload, summary.temps);
}
