//! A pretend audio interface for tests. What it plays comes back on input 1 after its stated delay, as if a cable joined them. Input 2 carries a steady tone, 3 and 4 are silent.
use std::{ffi::c_void, sync::{atomic::{AtomicBool, AtomicI32, Ordering::*}, Arc}, time::{Duration, Instant}};
type This = *mut Obj; const N: usize = 256; const LI: i32 = 300; const LO: i32 = 340;
#[repr(C)] struct Info { input: i32, ch: i32, buf: [*mut c_void; 2] }
#[repr(C)] struct ChInfo { ch: i32, input: i32, active: i32, group: i32, kind: i32, name: [u8; 32] }
#[repr(C)] #[derive(Clone, Copy)] struct Cb { switch: extern "system" fn(i32, i32), rate: extern "system" fn(f64), msg: extern "system" fn(i32, i32, *mut c_void, *mut f64) -> i32, time: extern "system" fn(*mut c_void, i32, i32) -> *mut c_void }
#[repr(C)] struct Obj { v: *const [*const c_void; 24], refs: AtomicI32, run: Arc<AtomicBool>, th: Option<std::thread::JoinHandle<()>>, bufs: Vec<(bool, usize, [Box<[u8]>; 2])>, cb: Option<Cb>, sr: f64 }
/// Inputs are 24-bit and 32-bit, outputs 32-bit, to try more than one format.
fn kind(input: bool, ch: usize) -> i32 { if input && ch % 2 == 0 { 17 } else { 18 } }
extern "system" fn qi(t: This, _: *const c_void, o: *mut *mut c_void) -> i32 { unsafe { (*t).refs.fetch_add(1, Relaxed); *o = t as _ } 0 }
extern "system" fn add(t: This) -> u32 { unsafe { (*t).refs.fetch_add(1, Relaxed) as u32 + 1 } }
extern "system" fn rel(t: This) -> u32 { unsafe { let n = (*t).refs.fetch_sub(1, Relaxed) - 1; if n == 0 { drop(Box::from_raw(t)) } n as u32 } }
extern "system" fn init(_: This, _: *mut c_void) -> i32 { std::env::var("ASIO_BUSY").is_err() as i32 }
unsafe fn put(o: *mut u8, s: &str) { std::ptr::copy_nonoverlapping(s.as_ptr(), o, s.len()); *o.add(s.len()) = 0 }
extern "system" fn name(_: This, o: *mut u8) { unsafe { put(o, "Pretend Interface") } }
extern "system" fn ver(_: This) -> i32 { 1 }
extern "system" fn err(_: This, o: *mut u8) { unsafe { put(o, "The device is in use") } }
extern "system" fn start(t: This) -> i32 { unsafe {
    let o = &mut *t; let cb = o.cb.unwrap(); let run = o.run.clone(); run.store(true, SeqCst); let sr = o.sr; let p: Vec<(bool, usize, [usize; 2])> = o.bufs.iter_mut().map(|b| (b.0, b.1, [b.2[0].as_mut_ptr() as usize, b.2[1].as_mut_ptr() as usize])).collect();
    o.th = Some(std::thread::spawn(move || { let mut line = vec![0i32; (LI + LO) as usize]; let mut half = 0usize; let mut n = 0u64; let t0 = Instant::now();
        while run.load(SeqCst) {
            // The cable: what was played (LI + LO) frames ago arrives now.
            for (_, ch, b) in p.iter().filter(|x| x.0) { for i in 0..N { let v = match ch { 0 => line[i], 1 => (((n + i as u64) as f64 * 1000. / sr * std::f64::consts::TAU).sin() * 0.25 * 2147483647.) as i32, _ => 0 }; if kind(true, *ch) == 17 { let k = v.to_le_bytes(); std::ptr::copy_nonoverlapping(k[1..].as_ptr(), (b[half] as *mut u8).add(i * 3), 3) } else { *(b[half] as *mut i32).add(i) = v } } }
            if (cb.msg)(7, 0, std::ptr::null_mut(), std::ptr::null_mut()) == 1 { (cb.time)(std::ptr::null_mut(), half as i32, 0); } else { (cb.switch)(half as i32, 0) }
            line.drain(..N); let out = p.iter().find(|x| !x.0 && x.1 == 0).unwrap(); for i in 0..N { line.push(*(out.2[half] as *const i32).add(i)) } half ^= 1; n += N as u64;
            let due = Duration::from_secs_f64(n as f64 / sr); if let Some(d) = due.checked_sub(t0.elapsed()) { std::thread::sleep(d) } } })); 0
} }
extern "system" fn stop(t: This) -> i32 { unsafe { (*t).run.store(false, SeqCst); if let Some(h) = (*t).th.take() { let _ = h.join(); } } 0 }
extern "system" fn chans(_: This, i: *mut i32, o: *mut i32) -> i32 { unsafe { *i = 4; *o = 2 } 0 }
extern "system" fn lats(_: This, i: *mut i32, o: *mut i32) -> i32 { unsafe { *i = LI; *o = LO } 0 }
extern "system" fn sizes(_: This, a: *mut i32, b: *mut i32, c: *mut i32, d: *mut i32) -> i32 { unsafe { *a = 64; *b = 1024; *c = N as i32; *d = -1 } 0 }
extern "system" fn can(_: This, r: f64) -> i32 { if r == 48000. || r == 44100. { 0 } else { -995 } }
extern "system" fn getr(t: This, r: *mut f64) -> i32 { unsafe { *r = (*t).sr } 0 }
extern "system" fn setr(t: This, r: f64) -> i32 { unsafe { (*t).sr = r } 0 }
extern "system" fn none() -> i32 { -1000 }
extern "system" fn info(_: This, q: *mut ChInfo) -> i32 { unsafe { let q = &mut *q; q.active = 1; q.group = 0; q.kind = kind(q.input != 0, q.ch as usize); put(q.name.as_mut_ptr(), if q.input == 0 { "Out" } else if q.ch < 2 { "Mic/Line" } else { "Line" }) } 0 }
extern "system" fn create(t: This, b: *mut Info, n: i32, size: i32, cb: *const Cb) -> i32 { unsafe { if size as usize != N { return -997 } let o = &mut *t; for i in 0..n as usize { let q = &mut *b.add(i); let mut h = [vec![0u8; N * 4].into_boxed_slice(), vec![0u8; N * 4].into_boxed_slice()]; q.buf = [h[0].as_mut_ptr() as _, h[1].as_mut_ptr() as _]; o.bufs.push((q.input != 0, q.ch as usize, h)) } o.cb = Some(*cb) } 0 }
extern "system" fn dispose(t: This) -> i32 { unsafe { stop(t); (*t).bufs.clear() } 0 }
extern "system" fn panel(t: This) -> i32 { unsafe { if let Some(c) = (*t).cb { (c.msg)(3, 0, std::ptr::null_mut(), std::ptr::null_mut()); } } 0 }
struct V([*const c_void; 24]); unsafe impl Sync for V {}
static VT: V = V([qi as _, add as _, rel as _, init as _, name as _, ver as _, err as _, start as _, stop as _, chans as _, lats as _, sizes as _, can as _, getr as _, setr as _, none as _, none as _, none as _, info as _, create as _, dispose as _, panel as _, none as _, none as _]);
#[repr(C)] struct Fac { v: *const FV } struct FV([*const c_void; 5]); unsafe impl Sync for FV {} struct F2(Fac); unsafe impl Sync for F2 {}
extern "system" fn fqi(t: *mut c_void, _: *const c_void, o: *mut *mut c_void) -> i32 { unsafe { *o = t } 0 } extern "system" fn one(_: *mut c_void) -> u32 { 1 } extern "system" fn lock(_: *mut c_void, _: i32) -> i32 { 0 }
extern "system" fn make(_: *mut c_void, _: *mut c_void, _: *const c_void, o: *mut *mut c_void) -> i32 { unsafe { *o = Box::into_raw(Box::new(Obj { v: &VT.0, refs: AtomicI32::new(1), run: Default::default(), th: None, bufs: vec![], cb: None, sr: 44100. })) as _ } 0 }
static FVT: FV = FV([fqi as _, one as _, one as _, make as _, lock as _]); static FAC: F2 = F2(Fac { v: &FVT });
#[no_mangle] extern "system" fn DllGetClassObject(_: *const c_void, _: *const c_void, o: *mut *mut c_void) -> i32 { unsafe { *o = &FAC as *const F2 as _ } 0 }
#[no_mangle] extern "system" fn DllCanUnloadNow() -> i32 { 1 }
