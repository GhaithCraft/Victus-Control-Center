//! Fixed frequency presets (thermal_policy.go): AC values in order class 0 cap, class 1 cap,
//! boost mode. Writes are read back, and every failure rolls the previous values back.

pub type ThermalValues = [u32; 3];

/// Go's `%v` for the values: "[3800 3800 2]".
pub fn show(v: &ThermalValues) -> String {
    format!("[{} {} {}]", v[0], v[1], v[2])
}

pub fn thermal_preset(mhz: u32) -> Result<ThermalValues, String> {
    match mhz {
        0 | 4200 | 4000 | 3800 | 3500 => Ok([mhz, mhz, 2]),
        _ => Err(format!("unsupported frequency preset: {mhz}")),
    }
}

/// Where the values live (the power plan on Windows, a mock in tests).
pub trait ThermalStore {
    fn read(&mut self) -> Result<ThermalValues, String>;
    fn write(&mut self, index: usize, value: u32) -> Result<(), String>;
    fn activate(&mut self) -> Result<(), String>;
}

/// Read before writing; verify read-back; attempt rollback on every failure.
pub fn apply_thermal(s: &mut dyn ThermalStore, target: ThermalValues) -> Result<(), String> {
    let old = s.read()?;
    if old == target {
        return Ok(());
    }
    let rollback = |s: &mut dyn ThermalStore, cause: String| -> String {
        let mut failures = Vec::new();
        for (i, v) in old.iter().enumerate() {
            if let Err(e) = s.write(i, *v) {
                failures.push(e);
            }
        }
        if let Err(e) = s.activate() {
            failures.push(e);
        }
        match s.read() {
            Err(e) => failures.push(e),
            Ok(actual) if actual != old => failures.push(format!("rollback read-back mismatch: {}", show(&actual))),
            Ok(_) => {}
        }
        if failures.is_empty() {
            format!("{cause}; previous values restored")
        } else {
            format!("{cause}; rollback incomplete: {}", failures.join("\n"))
        }
    };
    for (i, v) in target.iter().enumerate() {
        if old[i] != *v {
            if let Err(e) = s.write(i, *v) {
                return Err(rollback(s, e));
            }
        }
    }
    if let Err(e) = s.activate() {
        return Err(rollback(s, e));
    }
    match s.read() {
        Err(e) => Err(rollback(s, e)),
        Ok(actual) if actual != target => Err(rollback(s, format!("read-back mismatch: {}", show(&actual)))),
        Ok(_) => Ok(()),
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    #[derive(Default)]
    pub struct MockThermal {
        pub values: ThermalValues,
        pub fail_index: Option<usize>,
        pub failed: bool,
        pub fail_activate: bool,
        pub mismatch: bool,
        pub reads: u32,
        pub writes: u32,
        pub activations: u32,
    }

    impl ThermalStore for MockThermal {
        fn read(&mut self) -> Result<ThermalValues, String> {
            self.reads += 1;
            if self.mismatch && self.reads == 2 {
                return Ok([42, 42, 2]);
            }
            Ok(self.values)
        }
        fn write(&mut self, i: usize, v: u32) -> Result<(), String> {
            self.writes += 1;
            if Some(i) == self.fail_index && !self.failed {
                self.failed = true;
                return Err("write failed".into());
            }
            self.values[i] = v;
            Ok(())
        }
        fn activate(&mut self) -> Result<(), String> {
            self.activations += 1;
            if self.fail_activate && self.activations == 1 {
                return Err("activate failed".into());
            }
            Ok(())
        }
    }

    #[test]
    fn thermal_presets() {
        for n in [0, 4200, 4000, 3800, 3500] {
            assert_eq!(thermal_preset(n), Ok([n, n, 2]));
        }
        assert!(thermal_preset(9999).is_err());
    }

    #[test]
    fn thermal_apply_and_restore() {
        let mut m = MockThermal { values: [0, 0, 2], ..Default::default() };
        for n in [4000, 3800, 0] {
            let v = thermal_preset(n).unwrap();
            assert_eq!(apply_thermal(&mut m, v), Ok(()));
            assert_eq!(m.values, v);
        }
    }

    #[test]
    fn thermal_rollback() {
        let cases = [
            MockThermal { fail_index: Some(1), ..Default::default() },
            MockThermal { fail_activate: true, ..Default::default() },
            MockThermal { mismatch: true, ..Default::default() },
        ];
        for mut m in cases {
            let old = [4000, 4000, 3];
            m.values = old;
            let r = apply_thermal(&mut m, [3800, 3800, 2]);
            assert!(r.is_err() && m.values == old, "{r:?} {:?}", m.values);
            assert!(r.unwrap_err().ends_with("previous values restored"));
        }
    }

    #[test]
    fn thermal_noop() {
        let mut m = MockThermal { values: [4000, 4000, 2], ..Default::default() };
        assert_eq!(apply_thermal(&mut m, [4000, 4000, 2]), Ok(()));
        assert_eq!((m.writes, m.activations), (0, 0));
    }
}
