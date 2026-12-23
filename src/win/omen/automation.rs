//! Minimal COM client for the Windows UI Automation interfaces. Vtable slots
//! follow uiautomationclient.h and include IUnknown at slots 0..=2. All COM
//! objects live on the MTA thread in the short-lived OMEN worker.
use super::Hub;
use crate::policy::omen::{self, Mode, Node, Role, Route};
use crate::policy::omen_fans::{Action, Fan, Group, Reading};
use std::{ffi::c_void, ptr::null_mut};
use windows_sys::{
    core::{BSTR, GUID},
    Win32::{
        Foundation::{SysFreeString, SysStringLen, HWND, POINT, RECT},
        System::Com::*,
        UI::Accessibility::*,
    },
};
type Ptr = *mut c_void;
struct Obj(Ptr);
impl Drop for Obj {
    fn drop(&mut self) {
        unsafe {
            let release: unsafe extern "system" fn(Ptr) -> u32 = std::mem::transmute(self.slot(2));
            release(self.0);
        }
    }
}
impl Obj {
    unsafe fn slot(&self, n: usize) -> Ptr {
        *(*(self.0 as *const *const Ptr)).add(n)
    }
    fn get(f: impl FnOnce(*mut Ptr) -> i32) -> Option<Self> {
        let mut p = null_mut();
        if f(&mut p) >= 0 && !p.is_null() {
            Some(Obj(p))
        } else {
            None
        }
    }
    unsafe fn out<T>(&self, idx: usize, p: *mut T) -> i32 {
        let f: unsafe extern "system" fn(Ptr, *mut T) -> i32 = std::mem::transmute(self.slot(idx));
        f(self.0, p)
    }
    unsafe fn object(&self, idx: usize) -> Option<Self> {
        Self::get(|p| self.out(idx, p))
    }
    unsafe fn int(&self, idx: usize) -> Option<i32> {
        let mut n = 0;
        (self.out(idx, &mut n) >= 0).then_some(n)
    }
    unsafe fn name(&self, idx: usize) -> String {
        let mut p: BSTR = std::ptr::null();
        if self.out(idx, &mut p) < 0 || p.is_null() {
            return String::new();
        }
        let n = SysStringLen(p).min(160);
        let v = String::from_utf16_lossy(std::slice::from_raw_parts(p, n as usize));
        SysFreeString(p);
        v
    }
    unsafe fn area(&self, slot: usize, hub: &Hub) -> Option<Node> {
        let mut r: RECT = std::mem::zeroed();
        if self.out(slot, &mut r) < 0 {
            return None;
        }
        hub.rect_node(r)
    }
    #[allow(non_upper_case_globals)]
    unsafe fn pattern(&self, id: i32) -> Option<Obj> {
        // IUIAutomationElement::GetCurrentPatternAs returns precisely the
        // requested interface. Do not cast a provider's IUnknown to a pattern.
        let iid = GUID::from_u128(match id {
            UIA_SelectionItemPatternId => 0xa8efa66a_0fda_421a_9194_38021f3578ea,
            UIA_InvokePatternId => 0xfb377fbe_8ea6_46d5_9c73_6499642d3059,
            UIA_TogglePatternId => 0x94cf8058_9b8d_4ab9_8bfd_4cd0a33c8c70,
            UIA_ExpandCollapsePatternId => 0x619be086_1f4e_4ee4_bafa_210128738730,
            UIA_LegacyIAccessiblePatternId => 0x828055ad_355b_4435_86d5_3b51c14a9b1b,
            _ => return None,
        });
        let f: unsafe extern "system" fn(Ptr, i32, *const GUID, *mut Ptr) -> i32 = std::mem::transmute(self.slot(14));
        Self::get(|p| f(self.0, id, &iid, p))
    }
    unsafe fn action(&self) -> bool {
        let f: unsafe extern "system" fn(Ptr) -> i32 = std::mem::transmute(self.slot(3));
        f(self.0) >= 0
    }
}
pub(super) struct Automation {
    uia: Obj,
    walker: Obj,
    condition: Obj,
    cache: Obj,
}
pub(super) struct Tree {
    pub nodes: Vec<Node>,
    elements: Vec<Obj>,
}
impl Automation {
    pub fn open() -> Option<Self> {
        unsafe {
            let uia = Obj::get(|p| {
                CoCreateInstance(
                    &CUIAutomation,
                    null_mut(),
                    CLSCTX_INPROC_SERVER,
                    &GUID::from_u128(0x30cbe57d_d9d0_452a_ab13_7ac5ac4825ee),
                    p,
                )
            })?;
            let walker = uia.object(16)?; // RawViewWalker
            let condition = uia.object(21)?; // TrueCondition
            let cache = uia.object(20)?;
            let add: unsafe extern "system" fn(Ptr, i32) -> i32 = std::mem::transmute(cache.slot(3));
            for id in [
                UIA_ProcessIdPropertyId,
                UIA_BoundingRectanglePropertyId,
                UIA_NamePropertyId,
                UIA_AutomationIdPropertyId,
            ] {
                if add(cache.0, id) < 0 {
                    return None;
                }
            }
            Some(Self {
                uia,
                walker,
                condition,
                cache,
            })
        }
    }
    pub fn tree(&self, hub: &Hub) -> Option<Tree> {
        unsafe {
            if !hub.valid() {
                return None;
            }
            let get: unsafe extern "system" fn(Ptr, HWND, *mut Ptr) -> i32 = std::mem::transmute(self.uia.slot(6));
            let root = Obj::get(|p| get(self.uia.0, hub.top, p))?;
            let all: unsafe extern "system" fn(Ptr, i32, Ptr, Ptr, *mut Ptr) -> i32 = std::mem::transmute(root.slot(8));
            let list = Obj::get(|p| all(root.0, TreeScope_Descendants, self.condition.0, self.cache.0, p))?;
            let count = list.int(3)?;
            if !(1..=8192).contains(&count) {
                return None;
            }
            let elem: unsafe extern "system" fn(Ptr, i32, *mut Ptr) -> i32 = std::mem::transmute(list.slot(4));
            let mut t = Tree {
                nodes: Vec::new(),
                elements: Vec::new(),
            };
            for i in 0..count {
                let Some(e) = Obj::get(|p| elem(list.0, i, p)) else { continue };
                if e.int(52) != Some(hub.pid as i32) {
                    continue;
                }
                let Some(role) = omen::role(&e.name(55), &e.name(61)) else {
                    continue;
                };
                let Some(mut n) = e.area(75, hub) else { continue };
                n.role = role;
                t.nodes.push(n);
                t.elements.push(e);
            }
            Some(t)
        }
    }
    /// A text label may be inside a selectable radio button. Stop at the
    /// tile boundary and never invoke an enclosing panel or unrelated link.
    fn visit<T>(&self, hub: &Hub, tree: &Tree, index: usize, mut f: impl FnMut(&Obj) -> Option<T>) -> Option<T> {
        unsafe {
            let origin = tree.nodes.get(index)?;
            let mut item = tree.elements.get(index)?;
            let get_parent: unsafe extern "system" fn(Ptr, Ptr, *mut Ptr) -> i32 = std::mem::transmute(self.walker.slot(3));
            let mut parent;
            for _ in 0..5 {
                if item.int(20) != Some(hub.pid as i32) || item.int(28) != Some(1) {
                    break;
                }
                let n = item.area(43, hub)?;
                let (maxw, maxh) = if matches!(origin.role, Role::Tile(_)) {
                    (hub.w / 3, hub.h / 3)
                } else {
                    (hub.w / 2, hub.h / 5)
                };
                if n.w > maxw
                    || n.h > maxh
                    || (n.cx() - origin.cx()).abs() > n.w / 2 + 3
                    || (n.cy() - origin.cy()).abs() > n.h / 2 + 3
                {
                    break;
                }
                if matches!(origin.role, Role::Fan(_) | Role::Curve) {
                    // A parent such as the entire 3-way selector, a graph or
                    // an unrelated switch must never stand in for this button.
                    if item.int(38) != Some(0)
                        || matches!(origin.role, Role::Fan(_)) && n.w > origin.w * 2 + 12
                        || item.0 != tree.elements[index].0
                            && omen::role(&item.name(23), &item.name(29)).is_some_and(|r| r != origin.role)
                    {
                        break;
                    }
                }
                if let Some(value) = f(item) {
                    return Some(value);
                }
                parent = Obj::get(|p| get_parent(self.walker.0, item.0, p))?;
                item = &parent;
            }
            None
        }
    }
    /// Resolve the actual element under the screen point, including a
    /// caption or icon contained by the HP button. A popup can share the HP
    /// process and window, so a same-process hit by itself is insufficient.
    pub fn matches_point(&self, hub: &Hub, pt: POINT, expected: Node) -> bool {
        unsafe {
            let element_at: unsafe extern "system" fn(Ptr, POINT, *mut Ptr) -> i32 = std::mem::transmute(self.uia.slot(7)); // IUIAutomation::ElementFromPoint
            let parent: unsafe extern "system" fn(Ptr, Ptr, *mut Ptr) -> i32 = std::mem::transmute(self.walker.slot(3));
            let Some(mut item) = Obj::get(|p| element_at(self.uia.0, pt, p)) else {
                return false;
            };
            for _ in 0..7 {
                if item.int(20) != Some(hub.pid as i32) || item.int(28) != Some(1) || item.int(38) != Some(0) {
                    return false;
                }
                if let Some(role) = omen::role(&item.name(23), &item.name(29)) {
                    if role != expected.role {
                        return false;
                    }
                    let Some(n) = item.area(43, hub) else { return false };
                    return n.w <= hub.w / 2
                        && n.h <= hub.h / 3
                        && (n.cx() - expected.cx()).abs() <= n.w / 2
                        && (n.cy() - expected.cy()).abs() <= n.h / 2;
                }
                let Some(next) = Obj::get(|p| parent(self.walker.0, item.0, p)) else {
                    return false;
                };
                item = next;
            }
            false
        }
    }

    /// A caption can remain visible while its button is still loading.
    pub fn actionable(&self, hub: &Hub, tree: &Tree, i: usize) -> bool {
        let Some(e) = tree.elements.get(i) else { return false };
        unsafe {
            e.int(20) == Some(hub.pid as i32)
                && e.int(28) == Some(1)
                && e.int(38) == Some(0)
                && e.area(43, hub).is_some_and(|n| {
                    let old = tree.nodes[i];
                    n.w <= hub.w / 2 && n.h <= hub.h / 3 && n.cx().abs_diff(old.cx()) <= 3 && n.cy().abs_diff(old.cy()) <= 3
                })
        }
    }

    pub fn selected(&self, hub: &Hub, t: &Tree, ids: [usize; 3]) -> Option<Mode> {
        let states = ids.map(|i| {
            self.visit(hub, t, i, |e| unsafe {
                if let Some(p) = e.pattern(UIA_SelectionItemPatternId) {
                    return p.int(6).map(|v| v != 0);
                }
                if let Some(p) = e.pattern(UIA_TogglePatternId) {
                    return p.int(4).map(|v| v == ToggleState_On);
                }
                None
            })
        });
        omen::selection(states)
    }
    /// Quiet mode cannot fall back to coordinates. Require all three radio
    /// states, rejecting hidden, ambiguous or indeterminate elements.
    pub fn quiet_selected(&self, hub: &Hub, tree: &Tree, ids: [usize; 3]) -> Option<Mode> {
        let mut states = [None; 3];
        for (slot, i) in states.iter_mut().zip(ids) {
            if !self.actionable(hub, tree, i) {
                return None;
            }
            let value = self.visit(hub, tree, i, |item| unsafe {
                if let Some(p) = item.pattern(UIA_SelectionItemPatternId) {
                    return Some(p.int(6));
                }
                item.pattern(UIA_TogglePatternId).map(|p| p.int(4))
            })??;
            *slot = Some(match value {
                0 => false,
                1 => true,
                _ => return None,
            });
        }
        omen::selection(states)
    }
    /// Only a named mode's own selectable control is eligible. Do not issue
    /// Invoke, default actions, navigation requests or simulated input.
    pub fn quiet_select(&self, hub: &Hub, tree: &Tree, i: usize, mode: Mode) -> Result<Route, i32> {
        use super::{quiet::CONTROLS, worker};
        if tree.nodes[i].role != Role::Tile(mode) || !self.actionable(hub, tree, i) {
            return Err(CONTROLS);
        }
        self.visit(hub, tree, i, |item| unsafe {
            let (p, slot, route) = if let Some(p) = item.pattern(UIA_SelectionItemPatternId) {
                (p, 6, Route::Select)
            } else {
                (item.pattern(UIA_TogglePatternId)?, 4, Route::Toggle)
            };
            if p.int(slot) != Some(0) || !hub.quiet_ready() {
                return Some(Err(CONTROLS));
            }
            if mode == Mode::Performance {
                if !crate::win::power::on_ac() {
                    return Some(Err(worker::AC));
                }
                if let Err(e) = worker::mark() {
                    return Some(Err(e));
                }
            }
            Some(if hub.quiet_ready() && p.action() {
                Ok(route)
            } else {
                Err(CONTROLS)
            })
        })
        .unwrap_or(Err(CONTROLS))
    }
    /// Try each available HP control pattern at most once. Some providers
    /// expose both Invoke and Select. Neither HRESULT proves a transition.
    pub fn press_mode(&self, hub: &Hub, tree: &Tree, i: usize, tried: &[Route]) -> Result<Option<Route>, ()> {
        if !hub.stable() || !matches!(tree.nodes[i].role, Role::Tile(_)) {
            return Err(());
        }
        unsafe {
            let e = &tree.elements[i];
            if e.int(20) != Some(hub.pid as i32) || e.int(28) != Some(1) || e.int(38) != Some(0) {
                return Err(());
            }
            if tried.iter().filter(|v| !matches!(v, Route::Window | Route::Mouse)).count() >= 2 {
                return Ok(None);
            }
            for (id, method) in [
                (UIA_InvokePatternId, Route::Invoke),
                (UIA_SelectionItemPatternId, Route::Select),
                (UIA_TogglePatternId, Route::Toggle),
                (UIA_LegacyIAccessiblePatternId, Route::Legacy),
            ] {
                if tried.contains(&method) {
                    continue;
                }
                let result = self.visit(hub, tree, i, |item| {
                    let pattern = item.pattern(id)?;
                    if method == Route::Toggle && pattern.int(4) != Some(ToggleState_Off)
                        || method == Route::Select && pattern.int(6) != Some(0)
                        || !hub.stable()
                    {
                        return Some(Err(()));
                    }
                    let slot = if method == Route::Legacy { 4 } else { 3 };
                    let f: unsafe extern "system" fn(Ptr) -> i32 = std::mem::transmute(pattern.slot(slot));
                    let hr = f(pattern.0);
                    crate::logf!("OMEN: UI Automation {:?} HRESULT=0x{:08X}.", method, hr as u32);
                    (hr >= 0).then_some(Ok(method))
                });
                if let Some(result) = result {
                    return result.map(Some);
                }
            }
        }
        Ok(None)
    }
    pub fn press(&self, hub: &Hub, t: &Tree, i: usize) -> bool {
        if !hub.valid() {
            return false;
        }
        self.visit(hub, t, i, |e| unsafe {
            if t.nodes[i].role == Role::Device {
                if let Some(p) = e.pattern(UIA_ExpandCollapsePatternId) {
                    return Some(p.int(5) == Some(ExpandCollapseState_Collapsed) && p.action());
                }
            }
            for kind in [UIA_SelectionItemPatternId, UIA_InvokePatternId, UIA_TogglePatternId] {
                if let Some(p) = e.pattern(kind) {
                    if kind == UIA_TogglePatternId && p.int(4) != Some(0) {
                        return Some(false);
                    }
                    return Some(p.action());
                }
            }
            None
        })
        .or_else(|| {
            self.visit(hub, t, i, |e| unsafe {
                let p = e.pattern(UIA_LegacyIAccessiblePatternId)?;
                // IUIAutomationLegacyIAccessiblePattern::DoDefaultAction
                let invoke: unsafe extern "system" fn(Ptr) -> i32 = std::mem::transmute(p.slot(4));
                Some(invoke(p.0) >= 0)
            })
        })
        .unwrap_or(false)
    }
}

impl Automation {
    /// A raw label is not proof of selection. Treat tri-state controls as
    /// ambiguous. Never ask the checkbox to toggle based on a missing state.
    pub fn read_fans(&self, hub: &Hub, t: &Tree, group: Option<Group>, curve_index: Option<usize>) -> Result<Reading, ()> {
        let mut fan = None;
        if let Some(g) = group {
            for (i, kind) in g.buttons.into_iter().zip([Fan::Max, Fan::Auto, Fan::Manual]) {
                if !self.actionable(hub, t, i) {
                    continue;
                }
                let value = self.visit(hub, t, i, |element| unsafe {
                    if let Some(p) = element.pattern(UIA_SelectionItemPatternId) {
                        return p.int(6);
                    }
                    element.pattern(UIA_TogglePatternId)?.int(4)
                });
                match value {
                    Some(1) if fan.is_none() => fan = Some(kind),
                    None | Some(0) => (),
                    _ => return Err(()),
                }
            }
        }
        let mut curve = None;
        if let Some(i) = curve_index.filter(|&i| self.actionable(hub, t, i)) {
            let value = self.visit(hub, t, i, |element| unsafe {
                element.pattern(UIA_TogglePatternId).map(|p| p.int(4))
            });
            curve = match value {
                Some(Some(v)) if v == ToggleState_On => Some(true),
                Some(Some(v)) if v == ToggleState_Off => Some(false),
                None => None,
                _ => return Err(()),
            }
        }
        Ok(Reading { fan, curve })
    }
    /// Only the named checkbox's own Off -> On toggle, or the two specific
    /// fan radios. No Invoke on the thermal panel, graph, slider or reset.
    pub fn set_fan(&self, hub: &Hub, t: &Tree, i: usize, a: Action) -> Option<bool> {
        if t.nodes[i].role != a.role() || !self.actionable(hub, t, i) {
            return None;
        }
        self.visit(hub, t, i, |item| unsafe {
            let p = if a == Action::EnableCurve {
                let p = item.pattern(UIA_TogglePatternId)?;
                if p.int(4) != Some(ToggleState_Off) {
                    return Some(false);
                }
                p
            } else if let Some(p) = item.pattern(UIA_SelectionItemPatternId) {
                if p.int(6) != Some(0) {
                    return Some(false);
                }
                p
            } else {
                let p = item.pattern(UIA_TogglePatternId)?;
                if p.int(4) != Some(ToggleState_Off) {
                    return Some(false);
                }
                p
            };
            if !hub.stable() || (a != Action::Auto && !crate::win::power::on_ac()) {
                return Some(false);
            }
            Some(p.action())
        })
    }
}
