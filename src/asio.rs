//! Talks to audio interfaces through ASIO, the low-delay driver that makers such as Focusrite, PreSonus and MOTU install with their hardware.
//! ASIO is a trademark of Steinberg Media Technologies GmbH. This is an independent implementation and contains none of their code.
use std::{ffi::c_void, ptr::null_mut, sync::atomic::{AtomicBool, AtomicPtr, AtomicU32, Ordering::*}};
use windows_sys::{core::GUID, Win32::{Foundation::*, System::{Com::*, Registry::*}, UI::WindowsAndMessaging::GetDesktopWindow}};

fn w(s: &str) -> Vec<u16> { s.encode_utf16().chain([0]).collect() }
unsafe fn read_str(k: HKEY, name: &str) -> Option<String> { let n = w(name); let mut b = [0u16; 512]; let mut len = 1022u32; let mut t = 0; if RegQueryValueExW(k, n.as_ptr(), null_mut(), &mut t, b.as_mut_ptr() as _, &mut len) != 0 || t != REG_SZ { return None } let e = b.iter().position(|c| *c == 0).unwrap_or(511); Some(String::from_utf16_lossy(&b[..e])) }
/// The installed drivers: name and class id.
pub fn drivers() -> Vec<(String, String)> { unsafe {
    let mut o = vec![]; let mut root: HKEY = null_mut(); if RegOpenKeyExW(HKEY_LOCAL_MACHINE, w("SOFTWARE\\ASIO").as_ptr(), 0, KEY_READ, &mut root) != 0 { return o }
    for i in 0..64 { let mut b = [0u16; 256]; let mut n = 255u32; if RegEnumKeyExW(root, i, b.as_mut_ptr(), &mut n, null_mut(), null_mut(), null_mut(), null_mut()) != 0 { break } let name = String::from_utf16_lossy(&b[..n as usize]); let mut k: HKEY = null_mut(); if RegOpenKeyExW(root, b.as_ptr(), 0, KEY_READ, &mut k) != 0 { continue } if let Some(id) = read_str(k, "CLSID") { o.push((read_str(k, "Description").filter(|d| !d.trim().is_empty()).unwrap_or(name), id)) } RegCloseKey(k); }
    RegCloseKey(root); o
} }

#[repr(C)] #[derive(Clone, Copy)] struct BufInfo { input: i32, ch: i32, buf: [*mut c_void; 2] }
#[repr(C)] struct ChInfo { ch: i32, input: i32, active: i32, group: i32, kind: i32, name: [u8; 32] }
#[repr(C)] struct Callbacks { switch: extern "system" fn(i32, i32), rate: extern "system" fn(f64), msg: extern "system" fn(i32, i32, *mut c_void, *mut f64) -> i32, switch_time: extern "system" fn(*mut c_void, i32, i32) -> *mut c_void }
type This = *mut c_void;
#[repr(C)] struct Vtbl {
    qi: *const c_void, add: unsafe extern "system" fn(This) -> u32, release: unsafe extern "system" fn(This) -> u32, init: unsafe extern "system" fn(This, *mut c_void) -> i32, name: unsafe extern "system" fn(This, *mut u8), version: unsafe extern "system" fn(This) -> i32, error: unsafe extern "system" fn(This, *mut u8),
    start: unsafe extern "system" fn(This) -> i32, stop: unsafe extern "system" fn(This) -> i32, channels: unsafe extern "system" fn(This, *mut i32, *mut i32) -> i32, latencies: unsafe extern "system" fn(This, *mut i32, *mut i32) -> i32, sizes: unsafe extern "system" fn(This, *mut i32, *mut i32, *mut i32, *mut i32) -> i32,
    can_rate: unsafe extern "system" fn(This, f64) -> i32, get_rate: unsafe extern "system" fn(This, *mut f64) -> i32, set_rate: unsafe extern "system" fn(This, f64) -> i32, clocks: *const c_void, set_clock: *const c_void, position: *const c_void, ch_info: unsafe extern "system" fn(This, *mut ChInfo) -> i32,
    create: unsafe extern "system" fn(This, *mut BufInfo, i32, i32, *const Callbacks) -> i32, dispose: unsafe extern "system" fn(This) -> i32, panel: unsafe extern "system" fn(This) -> i32, future: *const c_void, ready: unsafe extern "system" fn(This) -> i32,
}
/// Called for every block with the inputs, one list per channel, and room for interleaved stereo output.
pub type Run = Box<dyn FnMut(&[Vec<f32>], &mut [f32]) + Send>;
struct State { me: This, info: Vec<BufInfo>, kind: Vec<i32>, ins: usize, n: usize, inp: Vec<Vec<f32>>, out: Vec<f32>, run: Run, ready: bool }
static STATE: AtomicPtr<State> = AtomicPtr::new(null_mut()); static RESET: AtomicBool = AtomicBool::new(false); static RATE: AtomicU32 = AtomicU32::new(0);
pub struct Asio { me: This, pub name: String, pub sr: f32, pub n: usize, pub ins: usize, outs: usize, pub in_names: Vec<String>, pub lat: (i32, i32), cb: Box<Callbacks>, live: bool }

fn bytes(kind: i32) -> usize { match kind { 16 => 2, 17 => 3, 20 => 8, _ => 4 } }
unsafe fn get(kind: i32, p: *const u8, o: &mut [f32]) {
    match kind { 16 => for (i, x) in o.iter_mut().enumerate() { *x = (p as *const i16).add(i).read_unaligned() as f32 / 32768. }, 17 => for (i, x) in o.iter_mut().enumerate() { let b = p.add(i * 3); *x = (((*b as i32) << 8 | (*b.add(1) as i32) << 16 | (*b.add(2) as i32) << 24) >> 8) as f32 / 8_388_608. }, 19 => for (i, x) in o.iter_mut().enumerate() { *x = (p as *const f32).add(i).read_unaligned() }, 20 => for (i, x) in o.iter_mut().enumerate() { *x = (p as *const f64).add(i).read_unaligned() as f32 },
        k => { let s = match k { 24 => 32768., 25 => 131_072., 26 => 524_288., 27 => 8_388_608., _ => 2_147_483_648. }; for (i, x) in o.iter_mut().enumerate() { *x = ((p as *const i32).add(i).read_unaligned() as f64 / s) as f32 } } }
}
unsafe fn put(kind: i32, p: *mut u8, lr: &[f32], side: usize) {
    let v = lr.iter().skip(side).step_by(2).map(|x| x.clamp(-1., 1.)).enumerate(); match kind { 16 => for (i, x) in v { (p as *mut i16).add(i).write_unaligned((x * 32767.) as i16) }, 17 => for (i, x) in v { let k = ((x * 8_388_607.) as i32).to_le_bytes(); std::ptr::copy_nonoverlapping(k.as_ptr(), p.add(i * 3), 3) }, 19 => for (i, x) in v { (p as *mut f32).add(i).write_unaligned(x) }, 20 => for (i, x) in v { (p as *mut f64).add(i).write_unaligned(x as f64) },
        k => { let s = match k { 24 => 32767., 25 => 131_071., 26 => 524_287., 27 => 8_388_607., _ => 2_147_483_647f64 }; for (i, x) in v { (p as *mut i32).add(i).write_unaligned((x as f64 * s) as i32) } } }
}
extern "system" fn switch(half: i32, _: i32) { unsafe {
    let s = STATE.load(Acquire); if s.is_null() { return } let s = &mut *s; let h = (half & 1) as usize; for c in 0..s.ins { get(s.kind[c], s.info[c].buf[h] as _, &mut s.inp[c]) }
    s.out.fill(0.); (s.run)(&s.inp, &mut s.out); for c in s.ins..s.info.len() { put(s.kind[c], s.info[c].buf[h] as _, &s.out, (c - s.ins) & 1) } if s.ready { let v = &**(s.me as *const *const Vtbl); (v.ready)(s.me); }
} }
extern "system" fn switch_time(t: *mut c_void, half: i32, d: i32) -> *mut c_void { switch(half, d); t }
extern "system" fn rate(r: f64) { if (r as f32 - f32::from_bits(RATE.load(Relaxed))).abs() > 1. { RESET.store(true, Relaxed) } }
extern "system" fn msg(k: i32, v: i32, _: *mut c_void, _: *mut f64) -> i32 { match k { 1 => matches!(v, 1..=7) as i32, 2 => 2, 3 | 4 => { RESET.store(true, Relaxed); 1 } 5 | 6 => 1, 7 => 1, _ => 0 } }

impl Asio {
    fn v(&self) -> &Vtbl { unsafe { &**(self.me as *const *const Vtbl) } }
    /// Opens a driver by name and picks its rate and block size. Nothing plays until `start`.
    pub fn open(name: &str, want: u32) -> Result<Asio, String> { unsafe {
        let (_, id) = drivers().into_iter().find(|d| d.0 == name).ok_or_else(|| format!("{name} isn't installed. Get its driver from the maker's website."))?; CoInitializeEx(null_mut(), COINIT_APARTMENTTHREADED as u32); let mut g: GUID = std::mem::zeroed(); if CLSIDFromString(w(&id).as_ptr(), &mut g) != 0 { return Err(format!("{name}'s driver isn't installed properly.")) }
        let mut me: This = null_mut(); if CoCreateInstance(&g, null_mut(), CLSCTX_INPROC_SERVER, &g, &mut me) != 0 || me.is_null() { return Err(format!("{name}'s driver couldn't be loaded. Reinstalling it usually helps.")) }
        let mut a = Asio { me, name: name.into(), sr: 48000., n: 0, ins: 0, outs: 0, in_names: vec![], lat: (0, 0), cb: Box::new(Callbacks { switch, rate, msg, switch_time }), live: false };
        let fail = |a: &Asio, m: &str| { let mut b = [0u8; 512]; (a.v().error)(a.me, b.as_mut_ptr()); b[511] = 0; let e = String::from_utf8_lossy(&b[..b.iter().position(|c| *c == 0).unwrap_or(0)]).trim().chars().take(120).collect::<String>(); if e.is_empty() { format!("{m} Check that {} is plugged in and no other music app is using it.", a.name) } else { format!("{m} {} says: {}.", a.name, e.trim_end_matches('.')) } };
        if (a.v().init)(me, GetDesktopWindow() as _) == 0 { return Err(fail(&a, "The interface didn't start.")) } let (mut i, mut o) = (0, 0); if (a.v().channels)(me, &mut i, &mut o) != 0 || o < 1 { return Err(fail(&a, "The interface has no outputs.")) } a.ins = i.clamp(0, 32) as usize; a.outs = o.clamp(1, 2) as usize;
        if (a.v().can_rate)(me, want as f64) == 0 { (a.v().set_rate)(me, want as f64); } let mut r = 0f64; if (a.v().get_rate)(me, &mut r) == 0 && r > 8000. && r < 400_000. { a.sr = r as f32 } RATE.store(a.sr.to_bits(), Relaxed);
        let (mut lo, mut hi, mut pref, mut gr) = (0, 0, 0, 0); if (a.v().sizes)(me, &mut lo, &mut hi, &mut pref, &mut gr) != 0 { return Err(fail(&a, "The interface didn't give a buffer size.")) } a.n = pref.max(lo).clamp(16, 8192) as usize; RESET.store(false, Relaxed);
        for c in 0..a.ins { let mut q: ChInfo = std::mem::zeroed(); q.ch = c as i32; q.input = 1; let n = if (a.v().ch_info)(me, &mut q) == 0 { String::from_utf8_lossy(&q.name[..q.name.iter().position(|c| *c == 0).unwrap_or(32)]).trim().to_string() } else { String::new() }; a.in_names.push(n) } Ok(a)
    } }
    pub fn start(&mut self, run: Run) -> Result<(), String> { unsafe {
        let mut info: Vec<BufInfo> = (0..self.ins).map(|c| (1, c)).chain((0..self.outs).map(|c| (0, c))).map(|(i, c)| BufInfo { input: i, ch: c as i32, buf: [null_mut(); 2] }).collect(); if (self.v().create)(self.me, info.as_mut_ptr(), info.len() as i32, self.n as i32, &*self.cb) != 0 { return Err(format!("{} refused these settings.", self.name)) } self.live = true;
        let mut kind = vec![]; for b in &info { let mut q: ChInfo = std::mem::zeroed(); q.ch = b.ch; q.input = b.input; if (self.v().ch_info)(self.me, &mut q) != 0 || !matches!(q.kind, 16..=20 | 24..=27) || b.buf[0].is_null() || b.buf[1].is_null() { return Err(format!("{} uses a sound format this app doesn't know.", self.name)) } kind.push(q.kind) }
        for (b, k) in info.iter().zip(&kind).filter(|x| x.0.input == 0) { for h in b.buf { std::ptr::write_bytes(h as *mut u8, 0, self.n * bytes(*k)) } } let (mut i, mut o) = (0, 0); if (self.v().latencies)(self.me, &mut i, &mut o) == 0 { self.lat = (i.clamp(0, 96000), o.clamp(0, 96000)) } let ready = (self.v().ready)(self.me) == 0;
        let st = Box::new(State { me: self.me, info, kind, ins: self.ins, n: self.n, inp: vec![vec![0.; self.n]; self.ins], out: vec![0.; self.n * 2], run, ready }); debug_assert_eq!(st.n, self.n); STATE.store(Box::into_raw(st), Release); if (self.v().start)(self.me) != 0 { return Err(format!("{} couldn't start playing.", self.name)) } Ok(())
    } }
    /// The maker's own settings window, where the buffer size lives.
    pub fn panel(&self) { unsafe { (self.v().panel)(self.me); } }
    /// True once after the driver asks to be reopened, for example when its buffer size was changed.
    pub fn changed(&self) -> bool { RESET.swap(false, Relaxed) }
}
impl Drop for Asio { fn drop(&mut self) { unsafe { if self.live { (self.v().stop)(self.me); } let s = STATE.swap(null_mut(), AcqRel); if self.live { std::thread::sleep(std::time::Duration::from_millis(20)); (self.v().dispose)(self.me); } if !s.is_null() { drop(Box::from_raw(s)) } (self.v().release)(self.me); } let _ = (S_OK, self.v().add as usize, self.v().name as usize, self.v().version as usize); } }
