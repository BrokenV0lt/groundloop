//! Sound card and MIDI connections.
use crate::{engine::*, files::Settings, model::Id};
use cpal::{traits::*, Device, FromSample, Sample as _, SampleFormat, SizedSample, StreamConfig};
use rtrb::{Consumer, Producer, RingBuffer};
use std::sync::{atomic::Ordering::Relaxed, Arc, Mutex};

pub struct Audio { _out: Option<cpal::Stream>, input: Option<cpal::Stream>, pub midi: Vec<midir::MidiInputConnection<()>>, pub tx: Producer<Cmd>, pub trash: Consumer<Trash>, pub shared: Arc<Shared>, pub sr: f32, pub frames: u32, pub error: Option<String>, pub out_name: String, pub rec: Option<Consumer<f32>>, pub in_sr: f32, live: Arc<Mutex<Producer<Live>>>, pub notes: std::sync::mpsc::Receiver<Live>, notes_tx: std::sync::mpsc::Sender<Live>, mon: Option<Producer<Consumer<f32>>>, failed: Arc<Mutex<Option<String>>>, pub waiting: Vec<Cmd> }
#[derive(Clone, Copy, Debug)] pub struct Live { pub on: bool, pub pitch: u8, pub vel: f32, pub pos: f64 }

pub fn outputs() -> Vec<String> { names(cpal::default_host().output_devices().ok()) }
pub fn inputs() -> Vec<String> { names(cpal::default_host().input_devices().ok()) }
fn names(d: Option<impl Iterator<Item = Device>>) -> Vec<String> { d.map(|d| d.filter_map(|d| d.description().ok().map(|x| x.name().to_string())).collect()).unwrap_or_default() }
pub fn midi_inputs() -> Vec<String> { midir::MidiInput::new("Groundloop").map(|m| m.ports().iter().filter_map(|p| m.port_name(p).ok()).collect()).unwrap_or_default() }
fn pick(name: &str, list: Option<impl Iterator<Item = Device>>, def: Option<Device>) -> Option<Device> { if name.is_empty() { return def } list.and_then(|mut l| l.find(|d| d.description().is_ok_and(|x| x.name() == name))).or(def) }

/// Flush tiny numbers to zero; they are inaudible and very slow on x86.
pub fn fast_floats() { #[cfg(target_arch = "x86_64")] unsafe { let mut m: u32 = 0; std::arch::asm!("stmxcsr [{}]", in(reg) &mut m); m |= 0x8040; std::arch::asm!("ldmxcsr [{}]", in(reg) &m); } }

fn build<T: SizedSample + FromSample<f32> + Send + 'static>(d: &Device, c: StreamConfig, mut e: Engine, mut rx: Consumer<Cmd>, mut live: Consumer<Live>, mut mon: Consumer<Consumer<f32>>, sh: Arc<Shared>, failed: Arc<Mutex<Option<String>>>) -> Result<cpal::Stream, cpal::Error> {
    let ch = c.channels as usize; let mut buf = vec![0f32; 16384]; let sr = e.sr; let mut m: Option<Consumer<f32>> = None; let mut load = 0f32;
    d.build_output_stream(c, move |out: &mut [T], _: &cpal::OutputCallbackInfo| {
        let t0 = std::time::Instant::now(); fast_floats(); while let Ok(c) = rx.pop() { e.apply(c) }
        while let Ok(n) = live.pop() { let id: Id = sh.live.load(Relaxed); e.apply(if n.on { Cmd::On(id, n.pitch, n.vel) } else { Cmd::Off(id, n.pitch) }) }
        while let Ok(x) = mon.pop() { if let Some(o) = m.replace(x) { std::mem::forget(o) } }
        for part in out.chunks_mut(8192 / ch.max(1) * ch) { let n = part.len() / ch; e.process(&mut buf[..n * 2]); if let Some(m) = &mut m { for i in 0..n { let x = m.pop().unwrap_or(0.); buf[i * 2] += x; buf[i * 2 + 1] += x } }
            for (i, f) in part.chunks_exact_mut(ch).enumerate() { let (l, r) = (buf[i * 2], buf[i * 2 + 1]); for (k, s) in f.iter_mut().enumerate() { *s = T::from_sample(match (ch, k) { (1, _) => (l + r) * 0.5, (_, 0) => l, (_, 1) => r, _ => 0. }) } } }
        let use_ = t0.elapsed().as_secs_f32() * sr / (out.len() / ch).max(1) as f32; if use_ > 1. { sh.late.fetch_add(1, Relaxed); } load += (use_ - load) * 0.1; sh.cpu.store(load.to_bits(), Relaxed);
    }, move |er: cpal::Error| { if !matches!(er.kind(), cpal::ErrorKind::Xrun | cpal::ErrorKind::RealtimeDenied | cpal::ErrorKind::DeviceChanged) && !(cfg!(target_os = "linux") && er.kind() == cpal::ErrorKind::BackendError) { if let Ok(mut f) = failed.lock() { *f = Some(format!("{er} ({:?})", er.kind())) } } }, None)
}

impl Audio {
    /// Opens the chosen output. If that fails the app still works, silently, and says why.
    pub fn start(s: &Settings, make: impl FnOnce(f32, Arc<Shared>) -> Engine) -> Self {
        let shared = Shared::new(); let (tx, rx) = RingBuffer::new(4096); let (ttx, trash) = RingBuffer::new(8192); let (ltx, lrx) = RingBuffer::new(512); let (mtx, mrx) = RingBuffer::new(8); let (ntx, nrx) = std::sync::mpsc::channel(); let failed = Arc::new(Mutex::new(None));
        let mut a = Audio { _out: None, input: None, midi: vec![], tx, trash, shared: shared.clone(), sr: s.rate as f32, frames: s.buffer, error: None, out_name: String::new(), rec: None, in_sr: s.rate as f32, live: Arc::new(Mutex::new(ltx)), notes: nrx, notes_tx: ntx, mon: Some(mtx), failed: failed.clone(), waiting: vec![] };
        if s.out_dev == "\0" { return a } let h = cpal::default_host(); let Some(d) = pick(&s.out_dev, h.output_devices().ok(), h.default_output_device()) else { a.error = Some("No sound output was found.".into()); return a };
        a.out_name = d.description().map(|x| x.name().to_string()).unwrap_or_default(); let c = match d.default_output_config() { Ok(c) => c, Err(e) => { a.error = Some(format!("Couldn't open {}: {e}", a.out_name)); return a } };
        let fmt = c.sample_format(); let mut cfg: StreamConfig = c.into(); let native = cfg.sample_rate;
        let ok = d.supported_output_configs().map(|mut l| l.any(|r| r.channels() == cfg.channels && r.sample_format() == fmt && r.min_sample_rate() <= s.rate && r.max_sample_rate() >= s.rate)).unwrap_or(false); if ok { cfg.sample_rate = s.rate } cfg.buffer_size = cpal::BufferSize::Fixed(s.buffer);
        a.sr = cfg.sample_rate as f32; let mut e = make(a.sr, shared.clone()); e.trash = Some(ttx);
        macro_rules! go { ($c:expr, $e:expr, $rx:expr, $l:expr, $m:expr) => { match fmt { SampleFormat::F32 => build::<f32>(&d, $c, $e, $rx, $l, $m, shared.clone(), failed.clone()), SampleFormat::I16 => build::<i16>(&d, $c, $e, $rx, $l, $m, shared.clone(), failed.clone()), SampleFormat::I32 => build::<i32>(&d, $c, $e, $rx, $l, $m, shared.clone(), failed.clone()), _ => build::<cpal::I24>(&d, $c, $e, $rx, $l, $m, shared.clone(), failed.clone()) } } }
        match go!(cfg, e, rx, lrx, mrx).and_then(|st| st.play().map(|_| st)) { Ok(st) => a._out = Some(st), Err(er) => a.error = Some(if s.buffer != 0 && native > 0 { format!("{} refused these audio settings: {er}", a.out_name) } else { er.to_string() }) }
        a
    }
    pub fn silence(&mut self) { self._out = None }
    pub fn ok(&self) -> bool { self._out.is_some() }
    pub fn lost(&self) -> Option<String> { self.failed.lock().ok().and_then(|mut f| f.take()) }
    pub fn send(&mut self, c: Cmd) { if self._out.is_none() { return } self.waiting.push(c); self.flush() }
    pub fn flush(&mut self) { while !self.waiting.is_empty() && self.tx.slots() > 0 { let c = self.waiting.remove(0); let _ = self.tx.push(c); } while self.trash.pop().is_ok() {} }

    pub fn open_midi(&mut self, only: &str, velocity: bool) {
        self.midi.clear(); let Ok(m) = midir::MidiInput::new("Groundloop") else { return };
        for p in m.ports() { let Ok(mut m) = midir::MidiInput::new("Groundloop") else { continue }; m.ignore(midir::Ignore::All); let Ok(n) = m.port_name(&p) else { continue }; if !only.is_empty() && n != only { continue }
            let (l, t, sh) = (self.live.clone(), self.notes_tx.clone(), self.shared.clone());
            if let Ok(c) = m.connect(&p, "vs-in", move |_, b, _| { if b.len() < 3 { return } let k = b[0] & 0xf0; if k != 0x90 && k != 0x80 { return } let on = k == 0x90 && b[2] > 0; let x = Live { on, pitch: b[1] & 127, vel: if velocity { (b[2] as f32 / 127.).max(0.05) } else { 0.85 }, pos: sh.pos() }; if let Ok(mut l) = l.lock() { let _ = l.push(x); } let _ = t.send(x); }, ()) { self.midi.push(c) } }
    }

    pub fn start_input(&mut self, s: &Settings) -> Result<(), String> {
        let h = cpal::default_host(); let d = pick(&s.in_dev, h.input_devices().ok(), h.default_input_device()).ok_or("No microphone or input was found.")?; let c = d.default_input_config().map_err(|e| format!("Couldn't open the input: {e}"))?;
        let fmt = c.sample_format(); let cfg: StreamConfig = c.into(); self.in_sr = cfg.sample_rate as f32; let (p, q) = RingBuffer::new(cfg.sample_rate as usize * 4); let (mp, mq) = RingBuffer::new(4096); let same = (self.in_sr - self.sr).abs() < 1.; let mon = s.monitor && same; if mon { if let Some(m) = &mut self.mon { let _ = m.push(mq); } } let sh = self.shared.clone();
        fn b<T: SizedSample + Send + 'static>(d: &Device, c: StreamConfig, mut p: Producer<f32>, mut mp: Producer<f32>, mon: bool, sh: Arc<Shared>) -> Result<cpal::Stream, cpal::Error> where f32: FromSample<T> {
            let ch = c.channels as usize; d.build_input_stream(c, move |x: &[T], _: &cpal::InputCallbackInfo| { let mut pk = 0f32; let go = sh.playing.load(Relaxed) && sh.count.load(Relaxed) == 0 && sh.seen.load(Relaxed); if go && f64::from_bits(sh.rec_at.load(Relaxed)).is_nan() { sh.rec_at.store(sh.pos.load(Relaxed), Relaxed) } for f in x.chunks_exact(ch) { let v = if ch > 1 { (f32::from_sample(f[0]) + f32::from_sample(f[1])) * 0.5 } else { f32::from_sample(f[0]) }; pk = pk.max(v.abs()); if go { let _ = p.push(v); } if mon { let _ = mp.push(v); } } sh.in_peak.store(pk.to_bits(), Relaxed) }, |_| {}, None) }
        let st = match fmt { SampleFormat::F32 => b::<f32>(&d, cfg, p, mp, mon, sh), SampleFormat::I16 => b::<i16>(&d, cfg, p, mp, mon, sh), SampleFormat::I32 => b::<i32>(&d, cfg, p, mp, mon, sh), _ => b::<cpal::I24>(&d, cfg, p, mp, mon, sh) }.map_err(|e| format!("Couldn't open the input: {e}"))?;
        st.play().map_err(|e| e.to_string())?; self.input = Some(st); self.rec = Some(q); Ok(())
    }
    pub fn stop_input(&mut self) { self.input = None; self.rec = None }
}
