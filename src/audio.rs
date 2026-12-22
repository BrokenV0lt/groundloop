//! Sound card and MIDI connections.
use crate::{engine::*, files::Settings, model::Id};
use cpal::{traits::*, Device, FromSample, Sample as _, SampleFormat, SizedSample, StreamConfig};
use rtrb::{Consumer, Producer, RingBuffer};
use std::sync::{atomic::Ordering::Relaxed, Arc, Mutex};

pub struct Audio { _out: Option<cpal::Stream>, #[cfg(windows)] asio: Option<crate::asio::Asio>, sinks: Option<Producer<Option<Sink>>>, old: Consumer<Old>, /// Something worth telling the user that doesn't stop the sound.
    pub note: Option<String>, pub in_names: Vec<String>, pub in_total: usize, pub in_name: String, pub in_lat: Option<f32>, input: Option<cpal::Stream>, pub midi: Vec<midir::MidiInputConnection<()>>, pub tx: Producer<Cmd>, pub trash: Consumer<Trash>, pub shared: Arc<Shared>, pub sr: f32, pub frames: u32, pub error: Option<String>, pub out_name: String, pub rec: Option<Consumer<f32>>, pub in_sr: f32, live: Arc<Mutex<Producer<Live>>>, pub notes: std::sync::mpsc::Receiver<Live>, notes_tx: std::sync::mpsc::Sender<Live>, mon: Option<Producer<Mon>>, failed: Arc<Mutex<Option<String>>>, pub waiting: Vec<Cmd> }
#[derive(Clone, Copy, Debug)] pub struct Live { pub on: bool, pub pitch: u8, pub vel: f32, pub pos: f64 }

pub fn outputs() -> Vec<String> { names(cpal::default_host().output_devices().ok()) }
pub fn inputs() -> Vec<String> { names(cpal::default_host().input_devices().ok()) }
fn names(d: Option<impl Iterator<Item = Device>>) -> Vec<String> { d.map(|d| d.filter_map(|d| d.description().ok().map(|x| x.name().to_string())).collect()).unwrap_or_default() }
pub fn midi_inputs() -> Vec<String> { midir::MidiInput::new("Groundloop").map(|m| m.ports().iter().filter_map(|p| m.port_name(p).ok()).collect()).unwrap_or_default() }
fn pick(name: &str, list: Option<impl Iterator<Item = Device>>, def: Option<Device>) -> Option<Device> { if name.is_empty() { return def } list.and_then(|mut l| l.find(|d| d.description().is_ok_and(|x| x.name() == name))).or(def) }

/// Flush tiny numbers to zero; they are inaudible and very slow on x86.
pub fn fast_floats() { #[cfg(target_arch = "x86_64")] unsafe { let mut m: u32 = 0; std::arch::asm!("stmxcsr [{}]", in(reg) &mut m); m |= 0x8040; std::arch::asm!("ldmxcsr [{}]", in(reg) &m); } }

/// Which inputs to listen to: a pair of channels, and whether to work out by itself which of the two is in use.
pub fn pair(sel: u8, total: usize) -> (usize, usize, bool) { let t = total.max(1); match sel { 0 => (0, 1.min(t - 1), true), 1..=64 => { let k = (sel as usize - 1).min(t - 1); (k, k, false) } k => { let k = (k as usize).saturating_sub(101).min(t - 1); (k, (k + 1).min(t - 1), false) } } }
/// The choices for an input with this many channels, with the names an interface gives them.
pub fn in_choices(total: usize, names: &[String]) -> Vec<(String, u8)> { let mut o = vec![("Automatic".to_string(), 0)]; let n = |k: usize| names.get(k).filter(|n| !n.is_empty()).map_or(format!("Input {}", k + 1), |n| format!("Input {}, {n}", k + 1)); if total > 1 { for k in 0..total.min(32) { o.push((n(k), k as u8 + 1)) } for k in (0..total.min(32) - 1).step_by(2) { o.push((format!("Inputs {} and {} in stereo", k + 1, k + 2), 101 + k as u8)) } } o }
/// Cleans up a finished recording. With automatic input, an unplugged side is dropped and the used one goes to both ears.
pub fn settle_input(sel: u8, lr: &[f32]) -> (Vec<f32>, Vec<f32>) { let (l, r): (Vec<f32>, Vec<f32>) = lr.chunks_exact(2).map(|c| (c[0], c[1])).unzip(); if sel != 0 { return (l, r) } let e = |v: &[f32]| (v.iter().map(|x| (x * x) as f64).sum::<f64>() / v.len().max(1) as f64).sqrt(); let (a, b) = (e(&l), e(&r)); if b < a * 0.05 { (l.clone(), l) } else if a < b * 0.05 { (r.clone(), r) } else { (l, r) } }

/// Takes live input: measures it, keeps it while recording, and passes it on for listening.
pub struct Sink { rec: Producer<f32>, mon: Option<Producer<f32>>, env: [f32; 2], auto: bool, sh: Arc<Shared> }
impl Sink {
    /// One frame. Returns what to listen to.
    #[inline] fn frame(&mut self, l: f32, r: f32, go: bool) -> (f32, f32) { if go { if self.rec.slots() >= 2 { let _ = self.rec.push(l); let _ = self.rec.push(r); } } for (e, x) in self.env.iter_mut().zip([l, r]) { *e = x.abs().max(*e * 0.99995) } let o = if !self.auto { (l, r) } else if self.env[1] < self.env[0] * 0.08 { (l, l) } else if self.env[0] < self.env[1] * 0.08 { (r, r) } else { (l, r) }; if let Some(m) = &mut self.mon { if m.slots() >= 2 { let _ = m.push(o.0); let _ = m.push(o.1); } } o }
    fn begin(&self) -> bool { let sh = &self.sh; let go = sh.arm.load(Relaxed) && sh.playing.load(Relaxed) && sh.count.load(Relaxed) == 0 && sh.seen.load(Relaxed); if go && f64::from_bits(sh.rec_at.load(Relaxed)).is_nan() { sh.rec_at.store(sh.pos.load(Relaxed), Relaxed) } go }
    fn peaks(&self, a: f32, b: f32) { self.sh.in_peak.store(a.to_bits(), Relaxed); self.sh.in_peak2.store(b.to_bits(), Relaxed) }
}
/// Live input on its way to the engine, read at the output's speed.
struct Mon { q: Consumer<f32>, step: f64, at: f64, a: (f32, f32), b: (f32, f32), keep: usize }
impl Mon { fn read(&mut self) -> (f32, f32) { if self.q.slots() > self.keep * 4 { while self.q.slots() > self.keep { let _ = self.q.pop(); } } self.at += self.step; while self.at >= 1. { self.at -= 1.; self.a = self.b; self.b = match (self.q.pop(), self.q.pop()) { (Ok(l), Ok(r)) => (l, r), _ => (0., 0.) } } let f = self.at as f32; (self.a.0 + (self.b.0 - self.a.0) * f, self.a.1 + (self.b.1 - self.a.1) * f) } }

type Old = (Option<Mon>, Option<Sink>);
/// The engine with everything that reaches it, driven by whichever driver is in use.
struct Runner { e: Engine, rx: Consumer<Cmd>, live: Consumer<Live>, mon: Consumer<Mon>, m: Option<Mon>, sinks: Consumer<Option<Sink>>, sink: Option<Sink>, sh: Arc<Shared>, /// Finished inputs go back to be freed outside the audio thread.
    old: Producer<Old>, buf: Vec<f32>, inp: Vec<f32>, load: f32 }
impl Runner {
    fn begin(&mut self) { fast_floats(); while let Ok(c) = self.rx.pop() { self.e.apply(c) } while let Ok(n) = self.live.pop() { let id: Id = self.sh.live.load(Relaxed); self.e.apply(if n.on { Cmd::On(id, n.pitch, n.vel) } else { Cmd::Off(id, n.pitch) }) } while let Ok(x) = self.mon.pop() { if let Some(o) = self.m.replace(x) { if let Err(rtrb::PushError::Full(o)) = self.old.push((Some(o), None)) { std::mem::forget(o) } } } while let Ok(x) = self.sinks.pop() { if let Some(o) = std::mem::replace(&mut self.sink, x) { if let Err(rtrb::PushError::Full(o)) = self.old.push((None, Some(o))) { std::mem::forget(o) } } } }
    fn block(&mut self, n: usize) -> &[f32] { if let Some(m) = &mut self.m { for f in self.inp[..n * 2].chunks_exact_mut(2) { let (l, r) = m.read(); f[0] = l; f[1] = r } self.e.feed(&self.inp[..n * 2]) } self.e.process(&mut self.buf[..n * 2]); &self.buf[..n * 2] }
    fn end(&mut self, t0: std::time::Instant, n: usize) { let u = t0.elapsed().as_secs_f32() * self.e.sr / n.max(1) as f32; if u > 1. { self.sh.late.fetch_add(1, Relaxed); } self.load += (u - self.load) * 0.1; self.sh.cpu.store(self.load.to_bits(), Relaxed) }
}
fn build<T: SizedSample + FromSample<f32> + Send + 'static>(d: &Device, c: StreamConfig, mut r: Runner, failed: Arc<Mutex<Option<String>>>) -> Result<cpal::Stream, cpal::Error> {
    let ch = c.channels as usize; d.build_output_stream(c, move |out: &mut [T], _: &cpal::OutputCallbackInfo| {
        let t0 = std::time::Instant::now(); r.begin(); let all = out.len() / ch;
        for part in out.chunks_mut(8192 / ch.max(1) * ch) { let n = part.len() / ch; let buf = r.block(n); for (i, f) in part.chunks_exact_mut(ch).enumerate() { let (l, r) = (buf[i * 2], buf[i * 2 + 1]); for (k, s) in f.iter_mut().enumerate() { *s = T::from_sample(match (ch, k) { (1, _) => (l + r) * 0.5, (_, 0) => l, (_, 1) => r, _ => 0. }) } } } r.end(t0, all)
    }, move |er: cpal::Error| { if !matches!(er.kind(), cpal::ErrorKind::Xrun | cpal::ErrorKind::RealtimeDenied | cpal::ErrorKind::DeviceChanged) && !(cfg!(target_os = "linux") && er.kind() == cpal::ErrorKind::BackendError) { if let Ok(mut f) = failed.lock() { *f = Some(format!("{er} ({:?})", er.kind())) } } }, None)
}

impl Audio {
    /// Opens the chosen output. If that fails the app still works, silently, and says why.
    pub fn start(s: &Settings, make: impl FnOnce(f32, Arc<Shared>) -> Engine) -> Self {
        let shared = Shared::new(); let (tx, rx) = RingBuffer::new(4096); let (ttx, trash) = RingBuffer::new(8192); let (ltx, lrx) = RingBuffer::new(512); let (mtx, mrx) = RingBuffer::new(8); let (stx, srx) = RingBuffer::new(8); let (otx, orx) = RingBuffer::new(16); let (ntx, nrx) = std::sync::mpsc::channel(); let failed = Arc::new(Mutex::new(None));
        let mut a = Audio { _out: None, #[cfg(windows)] asio: None, sinks: Some(stx), old: orx, note: None, in_names: vec![], in_total: 0, in_name: String::new(), in_lat: None, input: None, midi: vec![], tx, trash, shared: shared.clone(), sr: s.rate as f32, frames: s.buffer, error: None, out_name: String::new(), rec: None, in_sr: s.rate as f32, live: Arc::new(Mutex::new(ltx)), notes: nrx, notes_tx: ntx, mon: Some(mtx), failed: failed.clone(), waiting: vec![] };
        if s.out_dev == "\0" { return a }
        let run = |mut e: Engine, ttx: Producer<Trash>| { e.trash = Some(ttx); Runner { e, rx, live: lrx, mon: mrx, m: None, sinks: srx, sink: None, sh: shared.clone(), old: otx, buf: vec![0.; 16384], inp: vec![0.; 16384], load: 0. } };
        #[cfg(windows)] if !s.driver.is_empty() {
            match crate::asio::Asio::open(&s.driver, s.rate) { Err(e) => a.note = Some(format!("{e} Using Windows audio for now.")), Ok(mut d) => {
                a.sr = d.sr; a.in_sr = d.sr; a.frames = d.n as u32; a.out_name = d.name.clone(); a.in_names = d.in_names.clone(); a.in_total = d.ins; let mut r = run(make(a.sr, shared.clone()), ttx); let sh = shared.clone();
                let go = d.start(Box::new(move |inp, out| { let t0 = std::time::Instant::now(); let n = out.len() / 2; r.begin(); if !inp.is_empty() { let (x, y, auto) = pair(sh.in_sel.load(Relaxed) as u8, inp.len()); let (x, y) = (&inp[x], &inp[y]); let (mut p0, mut p1) = (0f32, 0f32); if let Some(k) = &mut r.sink { k.auto = auto; let on = k.begin(); for i in 0..n { let (l, q) = (x[i], y[i]); p0 = p0.max(l.abs()); p1 = p1.max(q.abs()); let (l, q) = k.frame(l, q, on); r.inp[i * 2] = l; r.inp[i * 2 + 1] = q } k.peaks(p0, p1); r.e.feed(&r.inp[..n * 2]) } }
                    let o = r.block(n); out.copy_from_slice(o); r.end(t0, n) })); match go { Ok(_) => { a.in_lat = Some((d.lat.0 + d.lat.1) as f32 / d.sr); a.asio = Some(d) } Err(e) => a.error = Some(e) } return a } }
        }
        let h = cpal::default_host(); let Some(d) = pick(&s.out_dev, h.output_devices().ok(), h.default_output_device()) else { a.error = Some("No sound output was found.".into()); return a };
        a.out_name = d.description().map(|x| x.name().to_string()).unwrap_or_default(); let c = match d.default_output_config() { Ok(c) => c, Err(e) => { a.error = Some(format!("Couldn't open {}: {e}", a.out_name)); return a } };
        let fmt = c.sample_format(); let mut cfg: StreamConfig = c.into(); let native = cfg.sample_rate;
        let ok = d.supported_output_configs().map(|mut l| l.any(|r| r.channels() == cfg.channels && r.sample_format() == fmt && r.min_sample_rate() <= s.rate && r.max_sample_rate() >= s.rate)).unwrap_or(false); if ok { cfg.sample_rate = s.rate } cfg.buffer_size = cpal::BufferSize::Fixed(s.buffer);
        a.sr = cfg.sample_rate as f32; let r = run(make(a.sr, shared.clone()), ttx);
        let go = match fmt { SampleFormat::F32 => build::<f32>(&d, cfg, r, failed.clone()), SampleFormat::I16 => build::<i16>(&d, cfg, r, failed.clone()), SampleFormat::I32 => build::<i32>(&d, cfg, r, failed.clone()), _ => build::<cpal::I24>(&d, cfg, r, failed.clone()) };
        match go.and_then(|st| st.play().map(|_| st)) { Ok(st) => a._out = Some(st), Err(er) => a.error = Some(if s.buffer != 0 && native > 0 { format!("{} refused these audio settings: {er}", a.out_name) } else { er.to_string() }) }
        a
    }
    pub fn silence(&mut self) { self._out = None; #[cfg(windows)] { self.asio = None } }
    pub fn ok(&self) -> bool { self._out.is_some() || self.interface() }
    /// True when an audio interface is driven directly.
    pub fn interface(&self) -> bool { #[cfg(windows)] { self.asio.is_some() } #[cfg(not(windows))] { false } }
    /// How many inputs there are to choose from.
    pub fn inputs(&self, s: &Settings) -> usize { if self.interface() { return self.in_total } let h = cpal::default_host(); pick(&s.in_dev, h.input_devices().ok(), h.default_input_device()).and_then(|d| d.default_input_config().ok()).map_or(0, |c| c.channels() as usize) }
    pub fn panel(&self) { #[cfg(windows)] if let Some(a) = &self.asio { a.panel() } }
    pub fn lost(&self) -> Option<String> { #[cfg(windows)] if self.asio.as_ref().is_some_and(|a| a.changed()) { return Some("the interface changed its settings".into()) }  self.failed.lock().ok().and_then(|mut f| f.take()) }
    pub fn send(&mut self, c: Cmd) { if !self.ok() { return } self.waiting.push(c); self.flush() }
    pub fn flush(&mut self) { while !self.waiting.is_empty() && self.tx.slots() > 0 { let c = self.waiting.remove(0); let _ = self.tx.push(c); } while self.trash.pop().is_ok() {} }

    pub fn open_midi(&mut self, only: &str, velocity: bool) {
        self.midi.clear(); let Ok(m) = midir::MidiInput::new("Groundloop") else { return };
        for p in m.ports() { let Ok(mut m) = midir::MidiInput::new("Groundloop") else { continue }; m.ignore(midir::Ignore::All); let Ok(n) = m.port_name(&p) else { continue }; if !only.is_empty() && n != only { continue }
            let (l, t, sh) = (self.live.clone(), self.notes_tx.clone(), self.shared.clone());
            if let Ok(c) = m.connect(&p, "vs-in", move |_, b, _| { if b.len() < 3 { return } let k = b[0] & 0xf0; if k != 0x90 && k != 0x80 { return } let on = k == 0x90 && b[2] > 0; let x = Live { on, pitch: b[1] & 127, vel: if velocity { (b[2] as f32 / 127.).max(0.05) } else { 0.85 }, pos: sh.pos() }; if let Ok(mut l) = l.lock() { let _ = l.push(x); } let _ = t.send(x); }, ()) { self.midi.push(c) } }
    }

    /// Opens the input. It records only while `shared.arm` is on, so this is also how the level meter works.
    pub fn start_input(&mut self, s: &Settings) -> Result<(), String> {
        self.stop_input(); let sh = self.shared.clone(); sh.in_sel.store(s.in_ch as u32, Relaxed); let mk = |sr: f32, mon| { let (p, q) = RingBuffer::new(sr as usize * 8); (Sink { rec: p, mon, env: [0.; 2], auto: s.in_ch == 0, sh: sh.clone() }, q) };
        if self.interface() { if self.in_total == 0 { return Err(format!("{} has no inputs.", self.out_name)) } let (k, q) = mk(self.sr, None); if let Some(t) = &mut self.sinks { let _ = t.push(Some(k)); } self.rec = Some(q); return Ok(()) }
        let h = cpal::default_host(); let d = pick(&s.in_dev, h.input_devices().ok(), h.default_input_device()).ok_or("No microphone or input was found. Plug one in, or pick it in Settings, Recording.")?; let c = d.default_input_config().map_err(|e| format!("Couldn't open the input: {e}"))?;
        let fmt = c.sample_format(); let cfg: StreamConfig = c.into(); self.in_sr = cfg.sample_rate as f32; self.in_total = cfg.channels as usize; self.in_name = d.description().map(|x| x.name().to_string()).unwrap_or_default(); let (mp, mq) = RingBuffer::new(16384); let (k, q) = mk(self.in_sr, Some(mp)); if let Some(m) = &mut self.mon { let _ = m.push(Mon { q: mq, step: self.in_sr as f64 / self.sr as f64, at: 0., a: (0., 0.), b: (0., 0.), keep: self.frames as usize * 2 + 512 }); }
        fn b<T: SizedSample + Send + 'static>(d: &Device, c: StreamConfig, mut k: Sink) -> Result<cpal::Stream, cpal::Error> where f32: FromSample<T> {
            let ch = c.channels as usize; d.build_input_stream(c, move |x: &[T], _: &cpal::InputCallbackInfo| { let (a, b, auto) = pair(k.sh.in_sel.load(Relaxed) as u8, ch); k.auto = auto; let go = k.begin(); let (mut p0, mut p1) = (0f32, 0f32); for f in x.chunks_exact(ch) { let (l, r) = (f32::from_sample(f[a]), f32::from_sample(f[b])); p0 = p0.max(l.abs()); p1 = p1.max(r.abs()); k.frame(l, r, go); } k.peaks(p0, p1) }, |_| {}, None) }
        let st = match fmt { SampleFormat::F32 => b::<f32>(&d, cfg, k), SampleFormat::I16 => b::<i16>(&d, cfg, k), SampleFormat::I32 => b::<i32>(&d, cfg, k), _ => b::<cpal::I24>(&d, cfg, k) }.map_err(|e| format!("Couldn't open the microphone: {e}. If Windows is blocking it, allow desktop apps to use the microphone in Windows Settings, Privacy."))?;
        st.play().map_err(|e| e.to_string())?; self.input = Some(st); self.rec = Some(q); Ok(())
    }
    pub fn stop_input(&mut self) { while self.old.pop().is_ok() {} self.shared.arm.store(false, Relaxed); self.input = None; if let Some(t) = &mut self.sinks { if self.rec.is_some() { let _ = t.push(None); } } self.rec = None; for p in [&self.shared.in_peak, &self.shared.in_peak2] { p.store(0, Relaxed) } }
    /// How long after the song plays something the recording of it arrives, in seconds.
    pub fn delay(&self) -> f32 { self.in_lat.unwrap_or_else(|| (self.frames as f32 / self.sr + 0.022).min(0.2)) }
}
/// The interfaces with their own low-delay driver installed.
pub fn drivers() -> Vec<String> { #[cfg(windows)] { crate::asio::drivers().into_iter().map(|d| d.0).collect() } #[cfg(not(windows))] { vec![] } }
