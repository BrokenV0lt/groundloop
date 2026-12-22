// A tiny VST3 instrument used only to test the host: a sine per note, one gain knob, saved state, a window and controller messages.
#![allow(non_snake_case, non_upper_case_globals)]
use std::{cell::{Cell, RefCell}, ffi::c_void, sync::atomic::{AtomicU64, Ordering::Relaxed}};
use vst3::{uid, Class, ComPtr, ComRef, ComWrapper, Steinberg::{Vst::*, *}};
struct P { gain: AtomicU64, f: Cell<f64>, ph: Cell<f64>, on: Cell<bool>, sr: Cell<f64>, app: RefCell<Option<ComPtr<IHostApplication>>>, peer: Cell<*mut IConnectionPoint>, line: std::cell::RefCell<std::collections::VecDeque<f32>> }
const PC: TUID = uid(1, 2, 3, 4); const CC: TUID = uid(5, 6, 7, 8);
impl Class for P { type Interfaces = (IComponent, IAudioProcessor, IConnectionPoint); }
impl IPluginBaseTrait for P { unsafe fn initialize(&self, c: *mut FUnknown) -> tresult { *self.app.borrow_mut() = ComRef::from_raw(c).and_then(|c| c.cast()); kResultOk } unsafe fn terminate(&self) -> tresult { *self.app.borrow_mut() = None; kResultOk } }
impl IConnectionPointTrait for P { unsafe fn connect(&self, o: *mut IConnectionPoint) -> tresult { self.peer.set(o); let mut p: *mut c_void = std::ptr::null_mut(); let (mut a, mut b) = (IMessage_iid, IMessage_iid); if let Some(h) = &*self.app.borrow() { h.createInstance(&mut a, &mut b, &mut p); } if let (Some(m), Some(o)) = (ComPtr::from_raw(p as *mut IMessage), ComRef::from_raw(o)) { m.setMessageID(c"hello".as_ptr()); if let Some(at) = ComRef::from_raw(m.getAttributes()) { at.setInt(c"n".as_ptr(), 42); } o.notify(m.as_ptr()); } kResultOk } unsafe fn disconnect(&self, _: *mut IConnectionPoint) -> tresult { kResultOk } unsafe fn notify(&self, _: *mut IMessage) -> tresult { kResultOk } }
impl IComponentTrait for P {
    unsafe fn getControllerClassId(&self, c: *mut TUID) -> tresult { *c = CC; kResultOk } unsafe fn setIoMode(&self, _: i32) -> tresult { kResultOk }
    unsafe fn getBusCount(&self, m: i32, d: i32) -> i32 { match (m, d) { (0, 1) => 1, (1, 0) => 1, _ => 0 } }
    unsafe fn getBusInfo(&self, m: i32, d: i32, _: i32, b: *mut BusInfo) -> tresult { (*b).mediaType = m; (*b).direction = d; (*b).channelCount = if m == 0 { 2 } else { 16 }; kResultOk }
    unsafe fn getRoutingInfo(&self, _: *mut RoutingInfo, _: *mut RoutingInfo) -> tresult { kNotImplemented } unsafe fn activateBus(&self, _: i32, _: i32, _: i32, _: TBool) -> tresult { kResultOk } unsafe fn setActive(&self, _: TBool) -> tresult { kResultOk }
    unsafe fn setState(&self, s: *mut IBStream) -> tresult { let mut v = 0f64; let mut n = 0; ComRef::from_raw(s).unwrap().read(&mut v as *mut f64 as _, 8, &mut n); if n == 8 { self.gain.store(v.to_bits(), Relaxed) } kResultOk }
    unsafe fn getState(&self, s: *mut IBStream) -> tresult { let mut v = f64::from_bits(self.gain.load(Relaxed)); let mut n = 0; ComRef::from_raw(s).unwrap().write(&mut v as *mut f64 as _, 8, &mut n) }
}
impl IAudioProcessorTrait for P {
    unsafe fn setBusArrangements(&self, _: *mut u64, _: i32, _: *mut u64, _: i32) -> tresult { kResultTrue } unsafe fn getBusArrangement(&self, _: i32, _: i32, a: *mut u64) -> tresult { *a = SpeakerArr::kStereo; kResultOk }
    unsafe fn canProcessSampleSize(&self, _: i32) -> tresult { kResultOk } unsafe fn getLatencySamples(&self) -> u32 { late() as u32 } unsafe fn setupProcessing(&self, s: *mut ProcessSetup) -> tresult { self.sr.set((*s).sampleRate); kResultOk } unsafe fn setProcessing(&self, _: TBool) -> tresult { kResultOk } unsafe fn getTailSamples(&self) -> u32 { 0 }
    unsafe fn process(&self, d: *mut ProcessData) -> tresult {
        let d = &*d; if let Some(c) = ComRef::from_raw(d.inputParameterChanges) { for i in 0..c.getParameterCount() { let q = ComRef::from_raw(c.getParameterData(i)).unwrap(); let (mut o, mut v) = (0, 0.); q.getPoint(q.getPointCount() - 1, &mut o, &mut v); if q.getParameterId() == 7 { self.gain.store(v.to_bits(), Relaxed) } } }
        let n = d.numSamples as usize; let ch = std::slice::from_raw_parts((*d.outputs).__field0.channelBuffers32, 2); let ev = ComRef::from_raw(d.inputEvents).unwrap(); let cnt = ev.getEventCount(); let mut k = 0; let mut e: Event = std::mem::zeroed();
        for i in 0..n { while k < cnt && { ev.getEvent(k, &mut e); e.sampleOffset <= i as i32 } { if e.r#type == 0 { self.on.set(true); self.f.set(440. * ((e.__field0.noteOn.pitch as f64 - 69.) / 12.).exp2()) } else { self.on.set(false) } k += 1 } let v = if self.on.get() { self.ph.set(self.ph.get() + self.f.get() / self.sr.get()); (self.ph.get() * std::f64::consts::TAU).sin() * f64::from_bits(self.gain.load(Relaxed)) } else { 0. }; let v = if late() > 0 { let mut l = self.line.borrow_mut(); l.push_back(v as f32); if l.len() > late() { l.pop_front().unwrap() } else { 0. } } else { v as f32 }; *ch[0].add(i) = v; *ch[1].add(i) = v } kResultOk
    }
}
struct C { h: Cell<*mut IComponentHandler>, got: Cell<i64> }
impl Class for C { type Interfaces = (IEditController, IConnectionPoint); }
impl IPluginBaseTrait for C { unsafe fn initialize(&self, _: *mut FUnknown) -> tresult { kResultOk } unsafe fn terminate(&self) -> tresult { kResultOk } }
impl IConnectionPointTrait for C { unsafe fn connect(&self, _: *mut IConnectionPoint) -> tresult { kResultOk } unsafe fn disconnect(&self, _: *mut IConnectionPoint) -> tresult { kResultOk } unsafe fn notify(&self, m: *mut IMessage) -> tresult { let mut v = 0; ComRef::from_raw(ComRef::from_raw(m).unwrap().getAttributes()).unwrap().getInt(c"n".as_ptr(), &mut v); self.got.set(v); kResultOk } }
impl IEditControllerTrait for C {
    unsafe fn setComponentState(&self, _: *mut IBStream) -> tresult { kResultOk } unsafe fn setState(&self, _: *mut IBStream) -> tresult { kResultOk } unsafe fn getState(&self, _: *mut IBStream) -> tresult { kResultOk } unsafe fn getParameterCount(&self) -> i32 { 1 } unsafe fn getParameterInfo(&self, _: i32, p: *mut ParameterInfo) -> tresult { (*p).id = 7; (*p).flags = 1; for (i, c) in "Gain\0".encode_utf16().enumerate() { (*p).title[i] = c as _ } kResultOk }
    unsafe fn getParamStringByValue(&self, _: u32, _: f64, _: *mut String128) -> tresult { kNotImplemented } unsafe fn getParamValueByString(&self, _: u32, _: *mut TChar, _: *mut f64) -> tresult { kNotImplemented } unsafe fn normalizedParamToPlain(&self, _: u32, v: f64) -> f64 { v } unsafe fn plainParamToNormalized(&self, _: u32, v: f64) -> f64 { v } unsafe fn getParamNormalized(&self, _: u32) -> f64 { 0.5 } unsafe fn setParamNormalized(&self, _: u32, _: f64) -> tresult { kResultOk }
    unsafe fn setComponentHandler(&self, h: *mut IComponentHandler) -> tresult { self.h.set(h); kResultOk } unsafe fn createView(&self, _: FIDString) -> *mut IPlugView { ComWrapper::new(V { h: self.h.get(), got: self.got.get(), w: Cell::new(0) }).to_com_ptr::<IPlugView>().unwrap().into_raw() }
}
extern "system" { fn CreateWindowExA(e: u32, c: *const i8, t: *const i8, s: u32, x: i32, y: i32, w: i32, h: i32, p: *mut c_void, m: *mut c_void, i: *mut c_void, l: *mut c_void) -> isize; fn DestroyWindow(h: isize) -> i32; }
struct V { h: *mut IComponentHandler, got: i64, w: Cell<isize> }
impl Class for V { type Interfaces = (IPlugView,); }
impl IPlugViewTrait for V {
    unsafe fn isPlatformTypeSupported(&self, _: FIDString) -> tresult { kResultOk }
    // Opening the window turns the knob to 0.25, but only if the controller message arrived.
    unsafe fn attached(&self, p: *mut c_void, _: FIDString) -> tresult { self.w.set(CreateWindowExA(0, c"STATIC".as_ptr(), c"Test plugin".as_ptr(), 0x5000_0000, 0, 0, 320, 200, p, std::ptr::null_mut(), std::ptr::null_mut(), std::ptr::null_mut())); if let (Some(h), 42) = (ComRef::from_raw(self.h), self.got) { h.beginEdit(7); h.performEdit(7, 0.25); h.endEdit(7); } kResultOk }
    unsafe fn removed(&self) -> tresult { DestroyWindow(self.w.get()); kResultOk } unsafe fn onWheel(&self, _: f32) -> tresult { kResultFalse } unsafe fn onKeyDown(&self, _: u16, _: i16, _: i16) -> tresult { kResultFalse } unsafe fn onKeyUp(&self, _: u16, _: i16, _: i16) -> tresult { kResultFalse }
    unsafe fn getSize(&self, r: *mut ViewRect) -> tresult { *r = ViewRect { left: 0, top: 0, right: 320, bottom: 200 }; kResultOk } unsafe fn onSize(&self, _: *mut ViewRect) -> tresult { kResultOk } unsafe fn onFocus(&self, _: TBool) -> tresult { kResultOk } unsafe fn setFrame(&self, _: *mut IPlugFrame) -> tresult { kResultOk } unsafe fn canResize(&self) -> tresult { kResultFalse } unsafe fn checkSizeConstraint(&self, _: *mut ViewRect) -> tresult { kResultOk }
}
struct F; impl Class for F { type Interfaces = (IPluginFactory2,); }
fn put(s: &str, d: &mut [i8]) { for (a, b) in s.bytes().zip(d.iter_mut()) { *b = a as i8 } }
impl IPluginFactoryTrait for F {
    unsafe fn getFactoryInfo(&self, _: *mut PFactoryInfo) -> tresult { kResultOk } unsafe fn countClasses(&self) -> i32 { 2 }
    unsafe fn getClassInfo(&self, i: i32, c: *mut PClassInfo) -> tresult { *c = std::mem::zeroed(); (*c).cid = if i == 0 { PC } else { CC }; put(if i == 0 { "Audio Module Class" } else { "Component Controller Class" }, &mut (*c).category); put("Test Sine", &mut (*c).name); kResultOk }
    unsafe fn createInstance(&self, c: FIDString, i: FIDString, o: *mut *mut c_void) -> tresult { let c = *(c as *const TUID); let u = if c == PC { ComWrapper::new(P { gain: AtomicU64::new(1f64.to_bits()), f: Cell::new(0.), ph: Cell::new(0.), on: Cell::new(false), sr: Cell::new(48000.), app: RefCell::new(None), peer: Cell::new(std::ptr::null_mut()), line: Default::default() }).to_com_ptr::<FUnknown>().unwrap() } else { ComWrapper::new(C { h: Cell::new(std::ptr::null_mut()), got: Cell::new(0) }).to_com_ptr::<FUnknown>().unwrap() }; let p = u.as_ptr(); ((*(*p).vtbl).queryInterface)(p, i as *const TUID, o) }
}
impl IPluginFactory2Trait for F { unsafe fn getClassInfo2(&self, i: i32, c: *mut PClassInfo2) -> tresult { let mut a: PClassInfo = std::mem::zeroed(); self.getClassInfo(i, &mut a); *c = std::mem::zeroed(); (*c).cid = a.cid; (*c).category = a.category; (*c).name = a.name; put("Instrument|Synth", &mut (*c).subCategories); put("Voltage tests", &mut (*c).vendor); kResultOk } }
#[no_mangle] extern "system" fn GetPluginFactory() -> *mut IPluginFactory { ComWrapper::new(F).to_com_ptr::<IPluginFactory>().unwrap().into_raw() }

/// Set TESTLAT to make the plugin work this many samples late, and say so.
fn late() -> usize { std::env::var("TESTLAT").ok().and_then(|x| x.parse().ok()).unwrap_or(0) }
