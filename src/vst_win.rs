//! VST3 host: loads plugins, feeds them notes, audio and knob moves, keeps their settings and shows their windows.
#![allow(non_snake_case, non_upper_case_globals)]
use crate::{dsp::*, vst::{PEvent, PlugInfo}};
use base64::{engine::general_purpose::STANDARD as B64, Engine as _};
use std::{cell::{Cell, RefCell, UnsafeCell}, collections::HashMap, ffi::{c_void, CStr}, path::Path, ptr::{null, null_mut}, sync::{atomic::{AtomicBool, AtomicU64, Ordering::Relaxed}, Arc, Mutex, OnceLock}};
use vst3::{Class, ComPtr, ComWrapper, Interface, Steinberg::{Vst::{Event_::EventTypes_::*, *}, *}};
use windows_sys::Win32::{Foundation::*, System::LibraryLoader::*, UI::WindowsAndMessaging::*};

/* ---- objects the plugin calls back into ---- */
struct Stream { d: RefCell<Vec<u8>>, p: Cell<usize> }
impl Class for Stream { type Interfaces = (IBStream,); }
impl IBStreamTrait for Stream {
    unsafe fn read(&self, b: *mut c_void, n: i32, got: *mut i32) -> tresult { let d = self.d.borrow(); let k = (n.max(0) as usize).min(d.len().saturating_sub(self.p.get())); std::ptr::copy_nonoverlapping(d.as_ptr().add(self.p.get().min(d.len())), b as *mut u8, k); self.p.set(self.p.get() + k); if !got.is_null() { *got = k as i32 } kResultOk }
    unsafe fn write(&self, b: *mut c_void, n: i32, got: *mut i32) -> tresult { let n = n.max(0) as usize; let mut d = self.d.borrow_mut(); let p = self.p.get(); if p + n > 256 << 20 { return kResultFalse } if d.len() < p + n { d.resize(p + n, 0) } std::ptr::copy_nonoverlapping(b as *const u8, d.as_mut_ptr().add(p), n); self.p.set(p + n); if !got.is_null() { *got = n as i32 } kResultOk }
    unsafe fn seek(&self, pos: i64, mode: i32, r: *mut i64) -> tresult { let b = match mode { 1 => self.p.get() as i64, 2 => self.d.borrow().len() as i64, _ => 0 }; let p = (b + pos).max(0); self.p.set(p as usize); if !r.is_null() { *r = p } kResultOk }
    unsafe fn tell(&self, r: *mut i64) -> tresult { if !r.is_null() { *r = self.p.get() as i64 } kResultOk }
}
fn stream(d: Vec<u8>) -> ComWrapper<Stream> { ComWrapper::new(Stream { d: RefCell::new(d), p: Cell::new(0) }) }

enum Attr { I(i64), F(f64), S(Vec<u16>), B(Vec<u8>) }
#[derive(Default)] struct Attrs(RefCell<HashMap<Vec<u8>, Attr>>);
impl Class for Attrs { type Interfaces = (IAttributeList,); }
unsafe fn key(id: *const i8) -> Vec<u8> { if id.is_null() { vec![] } else { CStr::from_ptr(id).to_bytes().to_vec() } }
impl IAttributeListTrait for Attrs {
    unsafe fn setInt(&self, id: *const i8, v: i64) -> tresult { self.0.borrow_mut().insert(key(id), Attr::I(v)); kResultOk }
    unsafe fn getInt(&self, id: *const i8, v: *mut i64) -> tresult { if let Some(Attr::I(x)) = self.0.borrow().get(&key(id)) { *v = *x; kResultOk } else { kResultFalse } }
    unsafe fn setFloat(&self, id: *const i8, v: f64) -> tresult { self.0.borrow_mut().insert(key(id), Attr::F(v)); kResultOk }
    unsafe fn getFloat(&self, id: *const i8, v: *mut f64) -> tresult { if let Some(Attr::F(x)) = self.0.borrow().get(&key(id)) { *v = *x; kResultOk } else { kResultFalse } }
    unsafe fn setString(&self, id: *const i8, s: *const TChar) -> tresult { let mut v = vec![]; let mut i = 0; while *s.add(i) != 0 { v.push(*s.add(i) as u16); i += 1 } self.0.borrow_mut().insert(key(id), Attr::S(v)); kResultOk }
    unsafe fn getString(&self, id: *const i8, s: *mut TChar, n: u32) -> tresult { if let Some(Attr::S(x)) = self.0.borrow().get(&key(id)) { let m = (n as usize / 2).saturating_sub(1).min(x.len()); for i in 0..m { *s.add(i) = x[i] as TChar } if n >= 2 { *s.add(m) = 0 } kResultOk } else { kResultFalse } }
    unsafe fn setBinary(&self, id: *const i8, d: *const c_void, n: u32) -> tresult { self.0.borrow_mut().insert(key(id), Attr::B(std::slice::from_raw_parts(d as *const u8, n as usize).to_vec())); kResultOk }
    unsafe fn getBinary(&self, id: *const i8, d: *mut *const c_void, n: *mut u32) -> tresult { if let Some(Attr::B(x)) = self.0.borrow().get(&key(id)) { *d = x.as_ptr() as _; *n = x.len() as u32; kResultOk } else { kResultFalse } }
}
struct Msg { id: RefCell<Vec<u8>>, a: ComPtr<IAttributeList> }
impl Class for Msg { type Interfaces = (IMessage,); }
impl IMessageTrait for Msg {
    unsafe fn getMessageID(&self) -> FIDString { self.id.borrow().as_ptr() as _ }
    unsafe fn setMessageID(&self, id: FIDString) { let mut k = key(id); k.push(0); *self.id.borrow_mut() = k }
    unsafe fn getAttributes(&self) -> *mut IAttributeList { self.a.as_ptr() }
}
struct HostApp; impl Class for HostApp { type Interfaces = (IHostApplication,); }
impl IHostApplicationTrait for HostApp {
    unsafe fn getName(&self, n: *mut String128) -> tresult { for (i, c) in "Groundloop\0".encode_utf16().enumerate() { (*n)[i] = c as TChar } kResultOk }
    unsafe fn createInstance(&self, cid: *mut TUID, _iid: *mut TUID, obj: *mut *mut c_void) -> tresult {
        let c = *cid; if c == IMessage_iid { let a = ComWrapper::new(Attrs::default()).to_com_ptr::<IAttributeList>().unwrap(); *obj = ComWrapper::new(Msg { id: RefCell::new(vec![0]), a }).to_com_ptr::<IMessage>().unwrap().into_raw() as _; kResultOk }
        else if c == IAttributeList_iid { *obj = ComWrapper::new(Attrs::default()).to_com_ptr::<IAttributeList>().unwrap().into_raw() as _; kResultOk } else { *obj = null_mut(); kNoInterface }
    }
}
struct Handler { tx: Mutex<rtrb::Producer<(u32, f64)>>, dirty: Arc<AtomicBool>, last: Arc<AtomicU64> }
impl Class for Handler { type Interfaces = (IComponentHandler,); }
impl IComponentHandlerTrait for Handler {
    unsafe fn beginEdit(&self, _: u32) -> tresult { kResultOk }
    unsafe fn performEdit(&self, id: u32, v: f64) -> tresult { if let Ok(mut t) = self.tx.lock() { let _ = t.push((id, v)); } self.last.store(id as u64 + 1, Relaxed); self.dirty.store(true, Relaxed); kResultOk }
    unsafe fn endEdit(&self, _: u32) -> tresult { kResultOk }
    unsafe fn restartComponent(&self, _: i32) -> tresult { kResultOk }
}
struct Frame { hwnd: Cell<HWND>, busy: Cell<bool> }
impl Class for Frame { type Interfaces = (IPlugFrame,); }
impl IPlugFrameTrait for Frame {
    unsafe fn resizeView(&self, v: *mut IPlugView, r: *mut ViewRect) -> tresult { if self.busy.get() || self.hwnd.get().is_null() { return kResultFalse } self.busy.set(true); fit(self.hwnd.get(), (*r).right - (*r).left, (*r).bottom - (*r).top); if let Some(v) = vst3::ComRef::from_raw(v) { v.onSize(r); } self.busy.set(false); kResultOk }
}
/* Audio-side lists: fixed size, touched only by the audio thread. */
struct EvList { ev: UnsafeCell<Vec<Event>> }
impl Class for EvList { type Interfaces = (IEventList,); }
impl IEventListTrait for EvList {
    unsafe fn getEventCount(&self) -> i32 { (*self.ev.get()).len() as i32 }
    unsafe fn getEvent(&self, i: i32, e: *mut Event) -> tresult { match (&*self.ev.get()).get(i as usize) { Some(x) => { std::ptr::copy_nonoverlapping(x, e, 1); kResultOk } None => kInvalidArgument } }
    unsafe fn addEvent(&self, _: *mut Event) -> tresult { kResultOk }
}
struct Queue { id: Cell<u32>, v: Cell<f64> }
impl Class for Queue { type Interfaces = (IParamValueQueue,); }
impl IParamValueQueueTrait for Queue {
    unsafe fn getParameterId(&self) -> u32 { self.id.get() } unsafe fn getPointCount(&self) -> i32 { 1 }
    unsafe fn getPoint(&self, i: i32, o: *mut i32, v: *mut f64) -> tresult { if i != 0 { return kInvalidArgument } *o = 0; *v = self.v.get(); kResultOk }
    unsafe fn addPoint(&self, _: i32, v: f64, i: *mut i32) -> tresult { self.v.set(v); if !i.is_null() { *i = 0 } kResultOk }
}
struct Changes { q: Vec<ComWrapper<Queue>>, p: Vec<ComPtr<IParamValueQueue>>, n: Cell<usize> }
impl Class for Changes { type Interfaces = (IParameterChanges,); }
impl IParameterChangesTrait for Changes {
    unsafe fn getParameterCount(&self) -> i32 { self.n.get() as i32 }
    unsafe fn getParameterData(&self, i: i32) -> *mut IParamValueQueue { if i >= 0 && (i as usize) < self.n.get() { self.p[i as usize].as_ptr() } else { null_mut() } }
    unsafe fn addParameterData(&self, id: *const u32, i: *mut i32) -> *mut IParamValueQueue { let k = self.n.get(); if k >= self.p.len() { return null_mut() } self.q[k].id.set(*id); self.n.set(k + 1); if !i.is_null() { *i = k as i32 } self.p[k].as_ptr() }
}
fn changes() -> ComWrapper<Changes> { let q: Vec<_> = (0..128).map(|_| ComWrapper::new(Queue { id: Cell::new(0), v: Cell::new(0.) })).collect(); let p = q.iter().map(|q| q.to_com_ptr().unwrap()).collect(); ComWrapper::new(Changes { q, p, n: Cell::new(0) }) }

/* ---- loading ---- */
struct Inner { comp: ComPtr<IComponent>, proc_: ComPtr<IAudioProcessor>, ctl: Option<ComPtr<IEditController>>, separate: bool, links: Option<(ComPtr<IConnectionPoint>, ComPtr<IConnectionPoint>)>, _app: ComPtr<IHostApplication>, _handler: Option<ComPtr<IComponentHandler>> }
unsafe impl Send for Inner {} unsafe impl Sync for Inner {}
impl Drop for Inner { fn drop(&mut self) { unsafe { self.proc_.setProcessing(0); self.comp.setActive(0); if let Some((a, b)) = &self.links { a.disconnect(b.as_ptr()); b.disconnect(a.as_ptr()); } if let Some(c) = &self.ctl { c.setComponentHandler(null_mut()); if self.separate { c.terminate(); } } self.comp.terminate(); } } }

pub struct PluginRt { ptrs: Vec<Vec<*mut f32>>, ins: Vec<AudioBusBuffers>, outs: Vec<AudioBusBuffers>, _bufs: Vec<Vec<f32>>, ev: ComWrapper<EvList>, evp: ComPtr<IEventList>, ev2: ComPtr<IEventList>, ch: ComWrapper<Changes>, chp: ComPtr<IParameterChanges>, out: ComWrapper<Changes>, outp: ComPtr<IParameterChanges>, rx: rtrb::Consumer<(u32, f64)>, cx: ProcessContext, t: i64, inner: Arc<Inner>, auto: Vec<(u32, f64, bool)> }
unsafe impl Send for PluginRt {}
pub struct Host { inner: Arc<Inner>, view: Option<(ComPtr<IPlugView>, HWND, ComWrapper<Frame>)>, dirty: Arc<AtomicBool>, stuck: bool, last: Arc<AtomicU64>, list: OnceLock<Vec<(u32, String)>>, shown: RefCell<HashMap<u32, f64>> }

unsafe fn factory(path: &str) -> Result<ComPtr<IPluginFactory>, String> {
    let w: Vec<u16> = path.encode_utf16().chain([0]).collect(); let h = LoadLibraryExW(w.as_ptr(), null_mut(), LOAD_WITH_ALTERED_SEARCH_PATH); if h.is_null() { return Err(format!("Windows couldn't load the plugin (error {}).", GetLastError())) }
    if let Some(f) = GetProcAddress(h, c"InitDll".as_ptr() as _) { let f: extern "system" fn() -> bool = std::mem::transmute(f); f(); }
    let f = GetProcAddress(h, c"GetPluginFactory".as_ptr() as _).ok_or("That file isn't a VST3 plugin.")?; let f: extern "system" fn() -> *mut IPluginFactory = std::mem::transmute(f); ComPtr::from_raw(f()).ok_or_else(|| "The plugin didn't start.".into())
}
fn text(c: &[i8]) -> String { let b: Vec<u8> = c.iter().take_while(|c| **c != 0).map(|c| *c as u8).collect(); String::from_utf8_lossy(&b).trim().to_string() }
fn wide(s: &String128) -> String { let v: Vec<u16> = s.iter().take_while(|c| **c != 0).map(|c| *c as u16).collect(); String::from_utf16_lossy(&v).trim().chars().take(60).collect() }
fn hex(c: &TUID) -> String { c.iter().map(|b| format!("{:02x}", *b as u8)).collect() }
fn unhex(s: &str) -> Option<TUID> { if s.len() != 32 || !s.is_ascii() { return None } let mut t: TUID = [0; 16]; for i in 0..16 { t[i] = u8::from_str_radix(&s[i * 2..i * 2 + 2], 16).ok()? as _ } Some(t) }

/// Lists the plugins inside one file. Run in a helper process, so a broken plugin can't take the app down.
pub fn scan_file(path: &str) -> Result<Vec<PlugInfo>, String> { unsafe {
    let f = factory(path)?; let f2 = f.cast::<IPluginFactory2>(); let mut o = vec![];
    for i in 0..f.countClasses() { let mut a: PClassInfo = std::mem::zeroed(); if f.getClassInfo(i, &mut a) != kResultOk || text(&a.category) != "Audio Module Class" { continue }
        let (mut sub, mut ven) = (String::new(), String::new()); if let Some(f2) = &f2 { let mut b: PClassInfo2 = std::mem::zeroed(); if f2.getClassInfo2(i, &mut b) == kResultOk { sub = text(&b.subCategories); ven = text(&b.vendor) } }
        o.push(PlugInfo { path: path.into(), cid: hex(&a.cid), name: text(&a.name), vendor: ven, synth: sub.contains("Instrument") }) } Ok(o)
} }

impl Host {
    pub fn load(path: &str, cid: &str, state: &str, sr: f32) -> Result<(Host, Box<PluginRt>), String> { unsafe {
        if !Path::new(path).is_file() { return Err("The plugin file is missing.".into()) } let cid = unhex(cid).ok_or("The plugin id is damaged.")?; let f = factory(path)?;
        let app = ComWrapper::new(HostApp).to_com_ptr::<IHostApplication>().unwrap(); let fu = app.as_ptr() as *mut FUnknown;
        let mut o: *mut c_void = null_mut(); f.createInstance(cid.as_ptr() as _, IComponent::IID.as_ptr() as _, &mut o); let comp = ComPtr::from_raw(o as *mut IComponent).ok_or("The plugin couldn't be created.")?; if comp.initialize(fu) != kResultOk { return Err("The plugin couldn't start.".into()) }
        let proc_ = comp.cast::<IAudioProcessor>().ok_or("The plugin has no audio.")?;
        let mut separate = false; let mut ctl = comp.cast::<IEditController>(); if ctl.is_none() { let mut c: TUID = [0; 16]; if comp.getControllerClassId(&mut c) == kResultOk { let mut o: *mut c_void = null_mut(); f.createInstance(c.as_ptr() as _, IEditController::IID.as_ptr() as _, &mut o); if let Some(c) = ComPtr::from_raw(o as *mut IEditController) { if c.initialize(fu) == kResultOk { ctl = Some(c); separate = true } } } }
        let (tx, rx) = rtrb::RingBuffer::new(2048); let dirty = Arc::new(AtomicBool::new(false)); let last = Arc::new(AtomicU64::new(0)); let mut handler = None; let mut links = None;
        if let Some(c) = &ctl { let h = ComWrapper::new(Handler { tx: Mutex::new(tx), dirty: dirty.clone(), last: last.clone() }).to_com_ptr::<IComponentHandler>().unwrap(); c.setComponentHandler(h.as_ptr()); handler = Some(h); if separate { if let (Some(a), Some(b)) = (comp.cast::<IConnectionPoint>(), c.cast::<IConnectionPoint>()) { a.connect(b.as_ptr()); b.connect(a.as_ptr()); links = Some((a, b)) } } }
        if let Some((a, b)) = state.split_once('|') { if let (Ok(a), Ok(b)) = (B64.decode(a), B64.decode(b)) { if !a.is_empty() { let s = stream(a.clone()).to_com_ptr::<IBStream>().unwrap(); comp.setState(s.as_ptr()); if let Some(c) = &ctl { let s = stream(a).to_com_ptr::<IBStream>().unwrap(); c.setComponentState(s.as_ptr()); if !b.is_empty() { let s = stream(b).to_com_ptr::<IBStream>().unwrap(); c.setState(s.as_ptr()); } } } } }
        else if let Some(c) = &ctl { let s = stream(vec![]); let p = s.to_com_ptr::<IBStream>().unwrap(); if comp.getState(p.as_ptr()) == kResultOk { s.p.set(0); c.setComponentState(p.as_ptr()); } }
        let (au, ev, di, dout) = (MediaTypes_::kAudio as i32, MediaTypes_::kEvent as i32, BusDirections_::kInput as i32, BusDirections_::kOutput as i32);
        let (ni, no) = (comp.getBusCount(au, di).clamp(0, 32), comp.getBusCount(au, dout).clamp(0, 32)); let mut a = vec![SpeakerArr::kStereo; ni as usize]; let mut b = vec![SpeakerArr::kStereo; no as usize]; proc_.setBusArrangements(a.as_mut_ptr(), ni, b.as_mut_ptr(), no);
        let mut su = ProcessSetup { processMode: ProcessModes_::kRealtime as i32, symbolicSampleSize: SymbolicSampleSizes_::kSample32 as i32, maxSamplesPerBlock: CHUNK as i32, sampleRate: sr as f64 }; if proc_.setupProcessing(&mut su) != kResultOk { return Err("The plugin refused this sample rate.".into()) }
        let mut bufs: Vec<Vec<f32>> = vec![]; let mut ptrs: Vec<Vec<*mut f32>> = vec![]; let mut mk = |dir: i32, n: i32| -> Vec<AudioBusBuffers> { (0..n).map(|i| { let mut bi: BusInfo = std::mem::zeroed(); let ch = if comp.getBusInfo(au as _, dir as _, i, &mut bi) == kResultOk { bi.channelCount.clamp(0, 64) } else { 0 }; comp.activateBus(au as _, dir as _, i, (i == 0) as u8); let mut pp = vec![]; for _ in 0..ch { let mut v = vec![0f32; CHUNK]; pp.push(v.as_mut_ptr()); bufs.push(v) } ptrs.push(pp); let p = ptrs.last_mut().unwrap().as_mut_ptr(); AudioBusBuffers { numChannels: ch, silenceFlags: 0, __field0: AudioBusBuffers__type0 { channelBuffers32: p } } }).collect() };
        let ins = mk(di, ni); let outs = mk(dout, no); if comp.getBusCount(ev as _, di as _) > 0 { comp.activateBus(ev as _, di as _, 0, 1); }
        comp.setActive(1); proc_.setProcessing(1); let inner = Arc::new(Inner { comp, proc_, ctl, separate, links, _app: app, _handler: handler });
        let evl = ComWrapper::new(EvList { ev: UnsafeCell::new(Vec::with_capacity(256)) }); let ev2 = ComWrapper::new(EvList { ev: UnsafeCell::new(vec![]) }); let (c1, c2) = (changes(), changes());
        let rt = PluginRt { ptrs, ins, outs, _bufs: bufs, evp: evl.to_com_ptr().unwrap(), ev: evl, ev2: ev2.to_com_ptr().unwrap(), chp: c1.to_com_ptr().unwrap(), ch: c1, outp: c2.to_com_ptr().unwrap(), out: c2, rx, cx: std::mem::zeroed(), t: 0, inner: inner.clone(), auto: Vec::with_capacity(128) };
        Ok((Host { inner, view: None, dirty, stuck: path.to_lowercase().contains("airwindows"), last, list: OnceLock::new(), shown: Default::default() }, Box::new(rt)))
    } }
    /// How many samples late this plugin's output is.
    pub fn latency(&self) -> usize { unsafe { self.inner.proc_.getLatencySamples() as usize } }
    pub fn state(&self) -> String { unsafe {
        let get = |f: &dyn Fn(*mut IBStream) -> tresult| { let s = stream(vec![]); let p = s.to_com_ptr::<IBStream>().unwrap(); if f(p.as_ptr()) == kResultOk { B64.encode(&*s.d.borrow()) } else { String::new() } };
        format!("{}|{}", get(&|s| self.inner.comp.getState(s)), self.inner.ctl.as_ref().map(|c| get(&|s| c.getState(s))).unwrap_or_default())
    } }
    /// The knobs this plugin lets others move: its number for each, and the name.
    pub fn params(&self) -> &[(u32, String)] { self.list.get_or_init(|| unsafe {
        let Some(c) = &self.inner.ctl else { return vec![] }; let mut o = vec![]; for i in 0..c.getParameterCount().clamp(0, 20000) { let mut p: ParameterInfo = std::mem::zeroed(); if c.getParameterInfo(i, &mut p) != kResultOk || p.flags & 1 == 0 || p.flags & (2 | 16) != 0 { continue } let n = wide(&p.title); if !n.is_empty() { o.push((p.id, n)) } } o
    }) }
    pub fn value(&self, id: u32) -> f64 { self.inner.ctl.as_ref().map_or(0.5, |c| unsafe { c.getParamNormalized(id) }).clamp(0., 1.) }
    /// A knob's position the way the plugin writes it, such as "440 Hz".
    pub fn show(&self, id: u32, v: f64) -> Option<String> { let c = self.inner.ctl.as_ref()?; let mut s: String128 = [0; 128]; if unsafe { c.getParamStringByValue(id, v, &mut s) } != kResultOk { return None } Some(wide(&s)).filter(|s| !s.is_empty()) }
    /// Moves the knob in the plugin's window to match the song. The sound itself is moved by the engine.
    pub fn follow(&self, id: u32, v: f64) { if self.shown.borrow().get(&id).is_some_and(|o| (o - v).abs() < 1e-3) { return } self.shown.borrow_mut().insert(id, v); if let Some(c) = &self.inner.ctl { unsafe { c.setParamNormalized(id, v); } } }
    pub fn last_moved(&self) -> Option<u32> { match self.last.load(Relaxed) { 0 => None, n => Some((n - 1) as u32) } }
    pub fn take_dirty(&self) -> bool { self.dirty.swap(false, Relaxed) }
    pub fn is_open(&self) -> bool { self.view.is_some() }
    /// Opens the plugin's own window, or brings it to the front.
    pub fn open(&mut self, title: &str) -> Result<(), String> { unsafe {
        if let Some((_, h, _)) = &self.view { ShowWindow(*h, SW_SHOW); SetForegroundWindow(*h); return Ok(()) }
        let c = self.inner.ctl.as_ref().ok_or("This plugin has no window.")?; let v = ComPtr::from_raw(c.createView(ViewType::kEditor)).ok_or("This plugin has no window.")?; if v.isPlatformTypeSupported(kPlatformTypeHWND) != kResultOk { return Err("This plugin's window doesn't work on Windows.".into()) }
        let hi = GetModuleHandleW(null()); let cn: Vec<u16> = "GroundloopPlugin\0".encode_utf16().collect(); let wc = WNDCLASSW { style: 0, lpfnWndProc: Some(wndproc), cbClsExtra: 0, cbWndExtra: 0, hInstance: hi, hIcon: null_mut(), hCursor: LoadCursorW(null_mut(), IDC_ARROW), hbrBackground: null_mut(), lpszMenuName: null(), lpszClassName: cn.as_ptr() }; RegisterClassW(&wc);
        let mut r: ViewRect = std::mem::zeroed(); v.getSize(&mut r); let (w, h) = ((r.right - r.left).clamp(120, 8000), (r.bottom - r.top).clamp(60, 8000)); let t: Vec<u16> = title.encode_utf16().chain([0]).collect(); let mut st = WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX | WS_CLIPCHILDREN; if v.canResize() == kResultOk { st |= WS_THICKFRAME }
        let hw = CreateWindowExW(0, cn.as_ptr(), t.as_ptr(), st, CW_USEDEFAULT, CW_USEDEFAULT, w, h, null_mut(), null_mut(), hi, null()); if hw.is_null() { return Err("Couldn't open the plugin's window.".into()) }
        let fr = ComWrapper::new(Frame { hwnd: Cell::new(hw), busy: Cell::new(false) }); v.setFrame(fr.to_com_ptr::<IPlugFrame>().unwrap().as_ptr()); if let Some(s) = v.cast::<IPlugViewContentScaleSupport>() { s.setContentScaleFactor(windows_sys::Win32::UI::HiDpi::GetDpiForWindow(hw) as f32 / 96.); }
        if v.attached(hw as *mut c_void, kPlatformTypeHWND) != kResultOk { v.setFrame(null_mut()); DestroyWindow(hw); return Err("The plugin's window couldn't start.".into()) }
        v.getSize(&mut r); fit(hw, r.right - r.left, r.bottom - r.top); SetWindowLongPtrW(hw, GWLP_USERDATA, v.as_ptr() as isize); ShowWindow(hw, SW_SHOW); self.view = Some((v, hw, fr)); Ok(())
    } }
    fn close(&mut self) { if let Some((v, h, f)) = self.view.take() { unsafe { SetWindowLongPtrW(h, GWLP_USERDATA, 0); f.hwnd.set(null_mut()); v.setFrame(null_mut()); v.removed(); drop(v); DestroyWindow(h); } } }
    /// Closing a plugin's window only hides it: it opens faster next time, and some plugins hang when theirs is destroyed.
    pub fn idle(&mut self) {}
}
impl Drop for Host { fn drop(&mut self) {
    // Airwindows Consolidated can hang while its window is destroyed, so it is hidden and kept until the app closes.
    if self.stuck { if let Some(v) = self.view.take() { unsafe { ShowWindow(v.1, SW_HIDE); } std::mem::forget(v); std::mem::forget(self.inner.clone()); } } self.close()
} }
unsafe fn fit(h: HWND, w: i32, ht: i32) { let mut r = RECT { left: 0, top: 0, right: w, bottom: ht }; AdjustWindowRectEx(&mut r, GetWindowLongPtrW(h, GWL_STYLE) as u32, 0, 0); SetWindowPos(h, null_mut(), 0, 0, r.right - r.left, r.bottom - r.top, SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE); }
unsafe extern "system" fn wndproc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    match m { WM_CLOSE => { ShowWindow(h, SW_HIDE); 0 } WM_ERASEBKGND => 1,
        WM_SIZE => { let p = GetWindowLongPtrW(h, GWLP_USERDATA) as *mut IPlugView; if w != SIZE_MINIMIZED as usize { if let Some(v) = vst3::ComRef::from_raw(p) { if v.canResize() == kResultOk { let mut r = ViewRect { left: 0, top: 0, right: (l & 0xffff) as i32, bottom: ((l >> 16) & 0xffff) as i32 }; v.onSize(&mut r); } } } 0 }
        _ => DefWindowProcW(h, m, w, l) }
}

impl PluginRt {
    /// Moves a knob from the audio thread. Only real changes are passed on.
    pub fn set_param(&mut self, id: u32, v: f64) { let v = v.clamp(0., 1.); match self.auto.iter_mut().find(|a| a.0 == id) { Some(a) => if (a.1 - v).abs() > 1e-6 { a.1 = v; a.2 = true }, None => if self.auto.len() < self.auto.capacity() { self.auto.push((id, v, true)) } } }
    pub fn latency(&self) -> usize { unsafe { self.inner.proc_.getLatencySamples() as usize } }
    /// Runs on the audio thread. Effects read and replace (l, r); instruments ignore what comes in.
    pub fn process(&mut self, l: &mut [f32], r: &mut [f32], events: &[PEvent], c: &FxCtx) { unsafe {
        let n = l.len(); let evs = &mut *self.ev.ev.get(); evs.clear();
        for e in events { let f = if e.on { Event__type0 { noteOn: NoteOnEvent { channel: 0, pitch: e.pitch as i16, tuning: 0., velocity: e.vel, length: 0, noteId: -1 } } } else { Event__type0 { noteOff: NoteOffEvent { channel: 0, pitch: e.pitch as i16, velocity: 0., noteId: -1, tuning: 0. } } }; if evs.len() < evs.capacity() { evs.push(Event { busIndex: 0, sampleOffset: (e.at as i32).min(n as i32 - 1), ppqPosition: 0., flags: 0, r#type: if e.on { kNoteOnEvent } else { kNoteOffEvent } as u16, __field0: f }) } }
        self.ch.n.set(0); while self.ch.n.get() < 128 { let Ok((id, v)) = self.rx.pop() else { break }; let k = (0..self.ch.n.get()).find(|k| self.ch.q[*k].id.get() == id).unwrap_or_else(|| { let k = self.ch.n.get(); self.ch.n.set(k + 1); k }); self.ch.q[k].id.set(id); self.ch.q[k].v.set(v) }
        for a in self.auto.iter_mut().filter(|a| a.2) { let n = self.ch.n.get(); let k = (0..n).find(|k| self.ch.q[*k].id.get() == a.0).unwrap_or(n); if k >= 128 { break } if k == n { self.ch.n.set(n + 1) } self.ch.q[k].id.set(a.0); self.ch.q[k].v.set(a.1); a.2 = false }
        self.out.n.set(0); let ni = self.ins.len();
        for (b, bus) in self.ptrs[..ni].iter().enumerate() { for (k, p) in bus.iter().enumerate() { let d = std::slice::from_raw_parts_mut(*p, n); if b == 0 && k < 2 { d.copy_from_slice(if k == 0 { l } else { r }) } else { d.fill(0.) } } }
        let q = c.pos / 4.; self.cx.state = 1024 | 512 | 2048 | 8192 | if c.playing { 2 } else { 0 }; self.cx.sampleRate = c.sr as f64; self.cx.projectTimeSamples = self.t; self.cx.projectTimeMusic = q; self.cx.barPositionMusic = (q / 4.).floor() * 4.; self.cx.tempo = 15. * c.sr as f64 / c.sps as f64; self.cx.timeSigNumerator = 4; self.cx.timeSigDenominator = 4; self.t += n as i64;
        let mut d = ProcessData { processMode: ProcessModes_::kRealtime as i32, symbolicSampleSize: SymbolicSampleSizes_::kSample32 as i32, numSamples: n as i32, numInputs: ni as i32, numOutputs: self.outs.len() as i32, inputs: self.ins.as_mut_ptr(), outputs: self.outs.as_mut_ptr(), inputParameterChanges: self.chp.as_ptr(), outputParameterChanges: self.outp.as_ptr(), inputEvents: self.evp.as_ptr(), outputEvents: self.ev2.as_ptr(), processContext: &mut self.cx };
        self.inner.proc_.process(&mut d);
        if let Some(o) = self.ptrs.get(ni) { if !o.is_empty() { let a = std::slice::from_raw_parts(o[0], n); let b = std::slice::from_raw_parts(o[1.min(o.len() - 1)], n); l.copy_from_slice(a); r.copy_from_slice(b); for x in l.iter_mut().chain(r.iter_mut()) { if !x.is_finite() { *x = 0. } } } }
        crate::audio::fast_floats();
    } }
}
