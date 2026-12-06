//! Which devices are external USB mice (selection.go). Only a HID mouse behind a physical,
//! removable USB device qualifies; touchpads, keyboards, I2C and virtual devices never do.

/// cfgmgr32.h constants, NOT SPDRP_* (SetupAPI uses different values).
pub const CM_DRP_DEVICEDESC: u32 = 0x01;
pub const CM_DRP_HARDWAREID: u32 = 0x02;
pub const CM_DRP_COMPATIBLEIDS: u32 = 0x03;
pub const CM_DRP_FRIENDLYNAME: u32 = 0x0D;
pub const CM_DRP_CAPABILITIES: u32 = 0x10;
pub const CM_DRP_REMOVAL_POLICY: u32 = 0x20;
pub const DN_STARTED: u32 = 0x8;
pub const CAP_REMOVABLE: u32 = 4;
const REMOVAL_SURPRISE: u32 = 3;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Device {
    pub id: String,
    pub flags: u32,
    pub problem: u32,
}

/// Hardware IDs then compatible IDs, through the given property reader.
pub fn mouse_ids(read: impl Fn(u32) -> Vec<String>) -> Vec<String> {
    let mut v = read(CM_DRP_HARDWAREID);
    v.extend(read(CM_DRP_COMPATIBLEIDS));
    v
}

pub fn external_evidence(caps: u32, policy: u32) -> bool {
    caps & CAP_REMOVABLE != 0 || policy == REMOVAL_SURPRISE
}

pub fn touch_marker(s: &str) -> bool {
    let v = s.to_uppercase();
    ["TOUCHPAD", "TOUCH PAD", "TOUCH_PAD", "TRACKPAD", "UP:000D"].iter().any(|m| v.contains(m))
}

pub fn mouse_usage(ids: &[String]) -> bool {
    let mut mouse = false;
    for raw in ids {
        let v = raw.to_uppercase();
        if touch_marker(&v) {
            return false;
        }
        if v == "HID_DEVICE_SYSTEM_MOUSE" || v == "HID_DEVICE_UP:0001_U:0002" || v == "HID_DEVICE_UP:0001_U:0001" {
            mouse = true;
        }
    }
    mouse
}

pub fn physical_usb(id: &str) -> bool {
    let up = id.to_uppercase();
    let p: Vec<&str> = up.split('\\').collect();
    p.len() == 3 && p[0] == "USB" && p[1].starts_with("VID_") && p[1].contains("&PID_") && !p[1].contains("&MI_")
}

pub fn external_mouse(id: &str, ids: &[String], usb_id: &str, caps: u32) -> bool {
    id.to_uppercase().starts_with("HID\\VID_") && mouse_usage(ids) && physical_usb(usb_id) && caps & CAP_REMOVABLE != 0
}

/// The device instance ID behind a device interface path, the way raw input names devices:
/// `\\?\HID#VID_046D&PID_C077#7&2a3b4c5d&0&0000#{378de44c-…}` is
/// `HID\VID_046D&PID_C077\7&2a3b4c5d&0&0000`.
pub fn instance_id_from_interface(path: &str) -> Option<String> {
    let rest = path.strip_prefix(r"\\?\").or_else(|| path.strip_prefix(r"\??\"))?;
    let id = &rest[..rest.rfind("#{")?];
    if id.split('#').count() != 3 || id.split('#').any(str::is_empty) {
        return None;
    }
    Some(id.replace('#', "\\"))
}

/// Working (started, no problem) devices, once each; refuses none and more than eight.
pub fn targets(ds: &[Device]) -> Result<Vec<Device>, String> {
    let mut out: Vec<Device> = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for d in ds {
        if d.problem != 0 || d.flags & DN_STARTED == 0 {
            continue;
        }
        if seen.insert(d.id.to_uppercase()) {
            out.push(d.clone());
        }
    }
    if out.is_empty() {
        return Err("No confirmed external USB mouse found. Connect a USB mouse and retry.".into());
    }
    if out.len() > 8 {
        return Err("Too many mouse interfaces; guard not armed for safety".into());
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn instance_ids_from_raw_input_names() {
        let g = "#{378de44c-56ef-11d1-bc8c-00a0c91405dd}";
        assert_eq!(instance_id_from_interface(&format!(r"\\?\HID#VID_046D&PID_C077#7&2a3b4c5d&0&0000{g}")).as_deref(), Some(r"HID\VID_046D&PID_C077\7&2a3b4c5d&0&0000"));
        assert_eq!(
            instance_id_from_interface(&format!(r"\\?\HID#VID_046D&PID_C539&MI_01&Col01#8&2c8f3b1a&0&0000{g}")).as_deref(),
            Some(r"HID\VID_046D&PID_C539&MI_01&Col01\8&2c8f3b1a&0&0000")
        );
        assert_eq!(instance_id_from_interface(&format!(r"\\?\Root#RDP_MOU#0000{g}")).as_deref(), Some(r"Root\RDP_MOU\0000"));
        for bad in ["", r"HID#VID_1#2&3", r"\\?\HID#VID_1", &format!(r"\\?\HID##1{g}"), &format!(r"\\?\A#B#C#D{g}")] {
            assert_eq!(instance_id_from_interface(bad), None, "{bad}");
        }
    }

    fn s(v: &[&str]) -> Vec<String> {
        v.iter().map(|x| x.to_string()).collect()
    }

    #[test]
    fn external() {
        let hid = r"HID\VID_1234&PID_5678\A";
        let usb = r"USB\VID_1234&PID_5678\B";
        #[allow(clippy::type_complexity)]
        let cases: [(&str, &str, &str, Vec<String>, u32, bool); 9] = [
            ("mouse", hid, usb, s(&["HID_DEVICE_SYSTEM_MOUSE"]), 4, true),
            ("usage", hid, usb, s(&["HID_DEVICE_UP:0001_U:0002"]), 4, true),
            ("internal", hid, usb, s(&["HID_DEVICE_SYSTEM_MOUSE"]), 0, false),
            ("touchpad", hid, usb, s(&["HID_DEVICE_SYSTEM_MOUSE", "HID_DEVICE_UP:000D_U:0005"]), 4, false),
            ("keyboard", hid, usb, s(&["HID_DEVICE_SYSTEM_KEYBOARD"]), 4, false),
            ("i2c", hid, r"ACPI\PNP0C50\1", s(&["HID_DEVICE_SYSTEM_MOUSE"]), 4, false),
            ("interface not physical", hid, r"USB\VID_1234&PID_5678&MI_00\B", s(&["HID_DEVICE_SYSTEM_MOUSE"]), 4, false),
            ("unknown usage", hid, usb, vec![], 4, false),
            ("virtual", r"ROOT\MOUSE\1", usb, s(&["HID_DEVICE_SYSTEM_MOUSE"]), 4, false),
        ];
        for (name, id, usb, ids, cap, want) in cases {
            assert_eq!(external_mouse(id, &ids, usb, cap), want, "{name}");
        }
    }

    #[test]
    fn targets_cases() {
        let a = Device { id: r"HID\VID_1234\A".into(), flags: DN_STARTED, problem: 0 };
        let b = Device { id: r"HID\VID_9876\B".into(), flags: DN_STARTED, problem: 0 };
        let b_disabled = Device { problem: 22, ..b.clone() };
        let a_stopped = Device { flags: 0, ..a.clone() };
        let cases: Vec<(&str, Vec<Device>, usize)> = vec![
            ("single", vec![a.clone()], 1),
            ("different replacement", vec![b.clone()], 1),
            ("two mice", vec![a.clone(), b.clone()], 2),
            ("deduplicate", vec![a.clone(), a.clone()], 1),
            ("disabled ignored", vec![a.clone(), b_disabled], 1),
            ("absent", vec![], 0),
            ("not started", vec![a_stopped], 0),
        ];
        for (name, ds, count) in cases {
            let r = targets(&ds);
            assert_eq!(r.as_ref().map(|v| v.len()).unwrap_or(0), count, "{name}");
            assert_eq!(r.is_err(), count == 0, "{name}");
        }
    }

    #[test]
    fn cfgmgr_property_contract() {
        let requested = std::cell::RefCell::new(Vec::new());
        let ids = mouse_ids(|p| {
            requested.borrow_mut().push(p);
            if p == 0x03 { s(&["HID_DEVICE_SYSTEM_MOUSE"]) } else { vec![] }
        });
        assert_eq!(*requested.borrow(), [0x02, 0x03]);
        assert!(mouse_usage(&ids));
    }

    #[test]
    fn alternate_evidence() {
        for (caps, policy, want) in [(4, 0, true), (0, 3, true), (0, 1, false), (0, 0, false), (0, 2, false)] {
            assert_eq!(external_evidence(caps, policy), want, "{caps} {policy}");
        }
    }

    #[test]
    fn touch_markers() {
        for m in ["ELAN Touch Pad", "HID_DEVICE_UP:000D_U:0005", "Precision Touchpad", "Trackpad"] {
            assert!(touch_marker(m), "{m}");
        }
    }
}
