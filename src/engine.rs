//! The real-time engine: sequencer, voices, mixer. Runs on the audio thread and never allocates, locks or frees there.
use crate::{dsp::*, model::*, synth::*, vst::{PEvent, PluginRt}};
use std::sync::{atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering::Relaxed}, Arc};

pub const SCOPE: usize = 1024;
/// Numbers the interface reads while audio runs.
pub struct Shared { pub pos: AtomicU64, pub playing: AtomicBool, pub peaks: [[AtomicU32; 2]; INSERTS], pub cpu: AtomicU32, pub scope: [AtomicU32; SCOPE], pub sc: AtomicU32, pub voices: AtomicU32, pub in_peak: AtomicU32, pub count: AtomicU32, pub live: AtomicU64, pub late: AtomicU32, pub rec_at: AtomicU64, pub seen: AtomicBool, /// Jam: which row each column plays, which one is next (both plus 1), and when the current one began.
    pub jam: [AtomicU32; JAM_COLS], pub jam_at: [AtomicU64; JAM_COLS], pub in_peak2: AtomicU32, pub arm: AtomicBool, pub in_sel: AtomicU32 }
impl Shared {
    pub fn new() -> Arc<Self> { Arc::new(Shared { pos: AtomicU64::new(0), playing: AtomicBool::new(false), peaks: std::array::from_fn(|_| [AtomicU32::new(0), AtomicU32::new(0)]), cpu: AtomicU32::new(0), scope: std::array::from_fn(|_| AtomicU32::new(0)), sc: AtomicU32::new(0), voices: AtomicU32::new(0), in_peak: AtomicU32::new(0), count: AtomicU32::new(0), live: AtomicU64::new(0), late: AtomicU32::new(0), rec_at: AtomicU64::new(f64::NAN.to_bits()), seen: AtomicBool::new(false), jam: std::array::from_fn(|_| AtomicU32::new(0)), jam_at: std::array::from_fn(|_| AtomicU64::new(0)), in_peak2: AtomicU32::new(0), arm: AtomicBool::new(false), in_sel: AtomicU32::new(0) }) }
    /// What a Jam column is doing: the row playing, the row coming up (or None in it to stop), and the start of the current one.
    pub fn jam(&self, c: usize) -> (Option<usize>, Option<Option<usize>>, f64) { let v = self.jam[c].load(Relaxed); let (a, b) = ((v & 255) as usize, (v >> 8 & 255) as usize); (a.checked_sub(1), match b { 0 => None, 255 => Some(None), b => Some(Some(b - 1)) }, f64::from_bits(self.jam_at[c].load(Relaxed))) }
    pub fn pos(&self) -> f64 { f64::from_bits(self.pos.load(Relaxed)) }
    pub fn peak(&self, i: usize, s: usize) -> f32 { f32::from_bits(self.peaks[i][s].load(Relaxed)) }
}

/// A delay line for one place where signals meet.
#[derive(Default)] pub struct Wait { l: Vec<f32>, r: Vec<f32>, w: usize }
impl Wait {
    fn new(n: usize) -> Self { Wait { l: vec![0.; n], r: vec![0.; n], w: 0 } }
    fn run(&mut self, l: &mut [f32], r: &mut [f32]) { let n = self.l.len(); if n == 0 { return } for (x, y) in l.iter_mut().zip(r.iter_mut()) { std::mem::swap(x, &mut self.l[self.w]); std::mem::swap(y, &mut self.r[self.w]); self.w += 1; if self.w == n { self.w = 0 } } }
}
/// How long each path has to wait so that everything reaches the master together.
#[derive(Clone, Default, PartialEq, Debug)] pub struct Plan { pub at: Vec<usize>, pub direct: Vec<usize>, pub out: Vec<usize>, pub sends: Vec<Vec<usize>>, pub ch: Vec<(Id, usize)>, pub total: usize }
/// `lat` gives the delay of an effect or plugin instrument, in samples.
pub fn plan(p: &Project, sr: f32, lat: impl Fn(Id) -> usize) -> Plan {
    let own = |f: &Fx| if !f.on { 0 } else if f.kind == FxKind::Limiter { lim_lat(sr) } else if f.kind == FxKind::Plugin { lat(f.id).min(MAX_LAT) } else { 0 }; let clat = |c: &Channel| if c.inst == Inst::Plugin { lat(c.id).min(MAX_LAT) } else { 0 };
    let mut q = Plan { at: vec![0; INSERTS], direct: vec![0; INSERTS], out: vec![0; INSERTS], sends: p.mixer.iter().map(|m| vec![0; m.sends.len()]).collect(), ch: vec![], total: 0 }; let mut end = [0; INSERTS]; let mut used = [false; INSERTS];
    for c in &p.channels { let t = c.insert as usize; q.at[t] = q.at[t].max(clat(c)); used[t] = true } for c in &p.clips { if let ClipKind::Audio { insert, .. } = c.kind { used[insert as usize] = true } } used[0] = true;
    for t in (1..INSERTS).chain([0]) { if !used[t] { continue } let m = &p.mixer[t]; end[t] = (q.at[t] + m.fx.iter().map(own).sum::<usize>()).min(MAX_LAT * 4); if t > 0 { for o in m.sends.iter().map(|s| s.0 as usize).chain([m.out as usize]) { q.at[o] = q.at[o].max(end[t]); used[o] = true } } }
    for t in 0..INSERTS { if used[t] { q.direct[t] = q.at[t]; if t > 0 { let m = &p.mixer[t]; q.out[t] = q.at[m.out as usize] - end[t]; for (k, s) in m.sends.iter().enumerate() { q.sends[t][k] = q.at[s.0 as usize] - end[t] } } } }
    q.ch = p.channels.iter().filter(|c| c.inst == Inst::Plugin).map(|c| (c.id, q.at[c.insert as usize] - clat(c))).collect(); q.total = end[0]; q
}
/// The plan with its memory ready, built away from the audio thread.
pub struct Pdc { at: Vec<usize>, direct: Vec<Wait>, out: Vec<Wait>, sends: Vec<Vec<Wait>>, ch: Vec<(Id, Wait)>, total: usize }
impl Pdc { pub fn new(p: &Plan) -> Box<Self> { let v = |x: &Vec<usize>| x.iter().map(|n| Wait::new(*n)).collect::<Vec<_>>(); Box::new(Pdc { at: p.at.clone(), direct: v(&p.direct), out: v(&p.out), sends: p.sends.iter().map(v).collect(), ch: p.ch.iter().map(|c| (c.0, Wait::new(c.1))).collect(), total: p.total }) } }

pub enum Cmd {
    Project(Arc<Project>), Sample(Id, Arc<Sample>), Fx(Box<FxRt>), Plug(Id, Rt), Play(f64), Stop, Song(bool), On(Id, u8, f32), Off(Id, u8), Hit(Id, u8, f32),
    Preview(Box<Channel>, Option<Arc<Sample>>), StopPreview, Metro(bool), CountIn(u32), Limits { voices: usize, rest: bool }, Panic, DropFx(Id), DropPlug(Id), DropSample(Id), Pdc(Box<Pdc>), /// Turns the Jam grid on or off.
    Jam(bool), /// Starts a row in a column, or stops the column, on the next multiple of this many steps.
    Launch(u8, Option<u8>, f32), /// Sends the live input through a mixer track, or nowhere.
    Monitor(Option<u8>),
}
/// Things the audio thread is done with; freed on the interface thread.
pub enum Trash { P(#[allow(dead_code)] Arc<Project>), F(#[allow(dead_code)] Box<FxRt>), G(#[allow(dead_code)] Rt), C(#[allow(dead_code)] Box<Channel>), S(#[allow(dead_code)] Option<Arc<Sample>>), D(#[allow(dead_code)] Box<Pdc>) }

#[derive(Clone, Copy, Default)] struct Col { row: Option<u8>, at: f64, next: Option<(Option<u8>, f64)> }
#[derive(Clone, Copy)]
struct Ch { id: Id, p: [f32; PN], vol: f32, pan: f32, insert: u8, inst: Inst, on: bool, g: [f32; 2], last: f32, smp: usize }
const BLANK: Ch = Ch { id: 0, p: [0.; PN], vol: 0., pan: 0., insert: 0, inst: Inst::Kick, on: false, g: [-1.; 2], last: -1., smp: usize::MAX };
const PV: usize = MAX_CH; pub const PVID: Id = u64::MAX;
/// An instrument that makes its own sound: a VST3 plugin or a sampled real instrument.
pub enum Rt { Vst(Box<PluginRt>), Real(Box<crate::real::RealRt>) }
struct Plug { id: Id, rt: Rt, ev: [PEvent; 128], n: usize, off: [(u8, i64); 128], no: usize }

pub struct Engine {
    pub sr: f32, pub proj: Arc<Project>, pub sh: Arc<Shared>, bank: Vec<(Id, Arc<Sample>)>, fx: Vec<Box<FxRt>>, plugs: Vec<Plug>, voices: Vec<Voice>, ch: Vec<Ch>, nch: usize, age: u64, bpm: f32,
    pub playing: bool, pub song: bool, pub pos: f64, metro: bool, count: i64, count_len: i64, click: (f32, f32, f32), tick: (i64, f32), pdc: Option<Box<Pdc>>, jam: bool, cols: [Col; JAM_COLS], mon: Option<u8>, inp: Vec<f32>, inp_n: usize, max: usize, rest: bool, bl: Box<[Buf; INSERTS]>, br: Box<[Buf; INSERTS]>, g: [[f32; 2]; INSERTS], lv: [f32; INSERTS], pk: [[f32; 2]; INSERTS],
    pv: Option<Box<Channel>>, pv_s: Option<Arc<Sample>>, pub trash: Option<rtrb::Producer<Trash>>, pub offline: bool,
}
fn fbits(a: &AtomicU32, v: f32) { a.store(v.to_bits(), Relaxed) }

impl Engine {
    pub fn new(sr: f32, proj: Arc<Project>, sh: Arc<Shared>) -> Self {
        let mut e = Engine { sr, proj: proj.clone(), sh, bank: Vec::with_capacity(4096), fx: Vec::with_capacity(512), plugs: Vec::with_capacity(256), voices: (0..512).map(|_| Voice::ready()).collect(), ch: vec![BLANK; MAX_CH + 1], nch: 0, age: 1, bpm: proj.bpm, playing: false, song: false, pos: 0., metro: false, count: 0, count_len: 0, click: (0., 0., 1.), tick: (-1, 1.), pdc: None, jam: false, cols: [Col::default(); JAM_COLS], mon: None, inp: vec![0.; 16384], inp_n: 0, max: 256, rest: true, bl: Box::new([[0.; CHUNK]; INSERTS]), br: Box::new([[0.; CHUNK]; INSERTS]), g: [[-1.; 2]; INSERTS], lv: [0.; INSERTS], pk: [[0.; 2]; INSERTS], pv: None, pv_s: None, trash: None, offline: false };
        e.sync(); e
    }
    fn bin(&mut self, t: Trash) { if let Some(b) = &mut self.trash { if let Err(rtrb::PushError::Full(t)) = b.push(t) { std::mem::forget(t) } } }
    pub fn apply(&mut self, c: Cmd) {
        match c {
            Cmd::Project(p) => { let old = std::mem::replace(&mut self.proj, p); self.bin(Trash::P(old)); self.sync() }
            Cmd::Sample(id, s) => { if let Some(b) = self.bank.iter_mut().find(|b| b.0 == id) { let o = std::mem::replace(&mut b.1, s); self.bin(Trash::S(Some(o))) } else if self.bank.len() < self.bank.capacity() { self.bank.push((id, s)) } self.sync() }
            Cmd::Fx(f) => { if let Some(i) = self.fx.iter().position(|x| x.id == f.id) { let o = std::mem::replace(&mut self.fx[i], f); self.bin(Trash::F(o)) } else if self.fx.len() < self.fx.capacity() { self.fx.push(f) } else { self.bin(Trash::F(f)) } }
            Cmd::Plug(id, rt) => { if let Some(i) = self.plugs.iter().position(|x| x.id == id) { let o = std::mem::replace(&mut self.plugs[i].rt, rt); self.bin(Trash::G(o)) } else if self.plugs.len() < self.plugs.capacity() { self.plugs.push(Plug { id, rt, ev: [PEvent::default(); 128], n: 0, off: [(0, 0); 128], no: 0 }) } else { self.bin(Trash::G(rt)) } }
            Cmd::DropFx(id) => if let Some(i) = self.fx.iter().position(|x| x.id == id) { let o = self.fx.swap_remove(i); self.bin(Trash::F(o)) },
            Cmd::DropPlug(id) => if let Some(i) = self.plugs.iter().position(|x| x.id == id) { let o = self.plugs.swap_remove(i); self.bin(Trash::G(o.rt)) },
            Cmd::DropSample(id) => if let Some(i) = self.bank.iter().position(|x| x.0 == id) { let o = self.bank.swap_remove(i); self.bin(Trash::S(Some(o.1))); self.sync() },
            Cmd::Pdc(d) => if let Some(o) = self.pdc.replace(d) { self.bin(Trash::D(o)) },
            Cmd::Jam(on) => { self.jam = on; self.cols = Default::default(); self.tell_jam() }
            Cmd::Launch(c, r, q) => if let Some(c) = self.cols.get_mut(c as usize) { let q = q.max(0.) as f64; let at = if !self.playing || q <= 0. { self.pos } else { ((self.pos - 1e-6) / q).ceil().max(0.) * q }; if self.playing { c.next = Some((r, at)) } else { *c = Col { row: r, at: 0., next: None } } self.tell_jam() },
            Cmd::Monitor(m) => self.mon = m,
            Cmd::Play(p) => { self.hush(); let p = if self.jam { for c in &mut self.cols { if let Some((r, _)) = c.next.take() { c.row = r } c.at = 0. } self.tell_jam(); 0. } else { p }; self.pos = p; self.playing = true; self.count = self.count_len }
            Cmd::Stop => { self.playing = false; self.count = 0; self.hush() }
            Cmd::Song(s) => self.song = s,
            Cmd::On(id, p, v) => if let Some(ci) = self.ci(id) { self.note(ci, p, v, 0, None, 0.) },
            Cmd::Hit(id, p, v) => if let Some(ci) = self.ci(id) { let g = (stepf(self.bpm, self.sr) * 2.) as i64; self.note(ci, p, v, 0, Some(g), 0.) },
            Cmd::Off(id, p) => { for v in &mut self.voices { if v.on && v.ch == id && v.pitch == p && v.held { v.release() } } if let Some(q) = self.plugs.iter_mut().find(|q| q.id == id) { push_ev(q, PEvent { on: false, pitch: p, vel: 0., at: 0 }) } }
            Cmd::Preview(c, s) => {
                for v in &mut self.voices { if v.on && v.ch == PVID { v.choke() } }
                self.ch[PV] = Ch { id: PVID, p: c.p, vol: 0.8, pan: 0., insert: 0, inst: c.inst, on: true, g: [-1.; 2], last: -1., smp: usize::MAX }; let gate = (self.sr * if c.inst == Inst::Riser { 1.8 } else { 0.55 }) as i64;
                let o = std::mem::replace(&mut self.pv_s, s); self.bin(Trash::S(o)); if let Some(o) = self.pv.replace(c) { self.bin(Trash::C(o)) } self.note(PV, 60, 0.85, 0, Some(gate), 0.);
            }
            Cmd::StopPreview => { for v in &mut self.voices { if v.on && v.ch == PVID { v.choke() } } }
            Cmd::Metro(m) => self.metro = m, Cmd::CountIn(b) => self.count_len = (b as f32 * 16. * stepf(self.bpm, self.sr)) as i64,
            Cmd::Limits { voices, rest } => { self.max = voices.clamp(16, 512); self.rest = rest }
            Cmd::Panic => { self.playing = false; for v in &mut self.voices { v.on = false } self.hush() }
        }
    }
    fn tell_jam(&self) { for (i, c) in self.cols.iter().enumerate() { let n = match c.next { None => 0, Some((None, _)) => 255, Some((Some(r), _)) => r as u32 + 1 }; self.sh.jam_at[i].store(c.at.to_bits(), Relaxed); self.sh.jam[i].store(c.row.map_or(0, |r| r as u32 + 1) | n << 8, Relaxed) } }
    /// Live input for the next `process` call, interleaved stereo.
    pub fn feed(&mut self, lr: &[f32]) { let n = lr.len().min(self.inp.len()); self.inp[..n].copy_from_slice(&lr[..n]); self.inp_n = n }
    fn hush(&mut self) { for v in &mut self.voices { if v.on { v.choke() } } for q in &mut self.plugs { for i in 0..q.no { let p = q.off[i].0; if q.n < 128 { q.ev[q.n] = PEvent { on: false, pitch: p, vel: 0., at: 0 }; q.n += 1 } } q.no = 0 } }
    fn ci(&self, id: Id) -> Option<usize> { self.ch[..self.nch].iter().position(|c| c.id == id) }

    /// Matches running state to a new project snapshot.
    fn sync(&mut self) {
        let p = self.proj.clone(); let solo = p.channels.iter().any(|c| c.solo); let n = p.channels.len().min(MAX_CH);
        for i in 0..n {
            let c = &p.channels[i]; if self.ch[i].id != c.id { if let Some(j) = (i + 1..self.nch).find(|j| self.ch[*j].id == c.id) { self.ch.swap(i, j) } else { if self.nch < MAX_CH && i < self.nch { self.ch[self.nch] = self.ch[i]; self.nch += 1 } self.ch[i] = BLANK } }
            let h = &mut self.ch[i]; h.id = c.id; h.p = c.p; h.vol = c.vol; h.pan = c.pan; h.insert = c.insert; h.inst = c.inst; h.on = !c.mute && (!solo || c.solo); h.smp = c.sample.and_then(|s| self.bank.iter().position(|b| b.0 == s)).unwrap_or(usize::MAX);
        }
        self.nch = n; let ch = &self.ch; for v in &mut self.voices { if v.on && v.ch != PVID { match ch[..n].iter().position(|c| c.id == v.ch) { Some(i) => v.ci = i, None => { v.on = false } } } }
        drop(p); // never the last handle: self.proj still holds it
    }

    fn note(&mut self, ci: usize, pitch: u8, vel: f32, at: u32, gate: Option<i64>, pan: f32) {
        let c = self.ch[ci]; self.age += 1;
        if matches!(c.inst, Inst::Plugin | Inst::Real) { if let Some(q) = self.plugs.iter_mut().find(|q| q.id == c.id) { push_ev(q, PEvent { on: true, pitch, vel, at }); if let Some(g) = gate { if q.no < 128 { q.off[q.no] = (pitch, g + at as i64); q.no += 1 } } } return }
        let smp = if ci == PV { self.pv_s.clone() } else { self.bank.get(c.smp).map(|b| b.1.clone()) };
        let grp = match c.inst { Inst::Sub => 1, Inst::Hat | Inst::OpenHat => 2, _ => 0 };
        if grp > 0 { for v in &mut self.voices { if v.on && v.group == grp && (grp == 2 || v.ch == c.id) { v.choke() } } }
        let (mut slot, mut best, mut live) = (None, (u64::MAX, 0), 0);
        for (i, v) in self.voices.iter().enumerate() { if !v.on { if slot.is_none() { slot = Some(i) } } else { live += 1; if v.age < best.0 { best = (v.age, i) } } }
        let i = if live >= self.max { best.1 } else { slot.unwrap_or(best.1) };
        let from = if c.inst == Inst::Synth && c.p[23] > 0.001 && c.last >= 0. { Some(c.last) } else { None }; self.ch[ci].last = pitch as f32;
        self.voices[i].start(c.id, ci, c.inst, pitch, vel, at, gate, self.age, from, smp, &c.p); self.voices[i].pan = pan;
    }

    /// Starts every note of a pattern that falls in steps [a, b). `start` is where the pattern begins; it repeats every pattern length from `from` until `end`.
    #[allow(clippy::too_many_arguments)]
    fn pattern(&mut self, pat: &Pattern, start: f64, from: f64, end: f64, a: f64, b: f64, sps: f32) {
        let len = pat.len as f64; let k0 = ((a - start) / len).floor(); let sw = self.proj.swing as f64 * 0.6;
        for (ch, notes) in &pat.notes {
            let Some(ci) = self.ci(*ch) else { continue };
            for n in notes { let s = n.s as f64 + if (n.s as i64) & 1 == 1 { sw } else { 0. }; for k in [k0 - 1., k0, k0 + 1.] { let t = start + k * len + s; if k >= 0. && t >= a && t < b && t < end && t >= from { let cut = (end - t).min(n.l as f64); let len = (cut * sps as f64) as i64; if n.slide && !matches!(self.ch[ci].inst, Inst::Plugin | Inst::Real) { let id = *ch; for v in &mut self.voices { if v.ch == id && v.sounding() { v.slide(n.p, len as f32) } } } else { self.note(ci, n.p, n.v, ((t - a) * sps as f64 + 0.01) as u32, Some(len), n.pan) } } } }
        }
    }

    pub fn length(&self) -> f64 { if self.jam { return 1e12 } if self.song { self.proj.song_len() as f64 } else { self.proj.cur_pat().len as f64 } }

    /// Fills interleaved stereo output.
    pub fn process(&mut self, out: &mut [f32]) {
        let total = out.len() / 2; let mut done = 0;
        while done < total {
            let mut n = (total - done).min(CHUNK); let sps = stepf(self.bpm, self.sr); let mut run = self.playing;
            if self.playing && self.count > 0 {
                run = false; n = n.min(self.count as usize); let beat = (sps * 4.) as i64; let into = self.count_len - self.count; if beat > 0 && into % beat < n as i64 && (into % beat == 0 || into % beat + n as i64 > beat) { self.tick = (self.latency() as i64, if into < beat { 1.5 } else { 1. }) } self.count -= n as i64;
            }
            let mut wrap_to = None;
            if run {
                let (lo, hi) = if self.jam { (0., 1e12) } else if self.song && self.proj.loop_on && self.pos < self.proj.loop_b as f64 { (self.proj.loop_a as f64, self.proj.loop_b as f64) } else { (0., self.length()) };
                if self.pos >= hi { self.pos = if self.offline { self.pos } else { lo } } let left = ((hi - self.pos) * sps as f64).ceil().max(1.) as usize; if left <= n && !self.offline { n = left; wrap_to = Some(lo) }
            }
            let span = n as f64 / sps as f64; let (a, b) = (self.pos, self.pos + span);
            self.automate(run && self.song && !self.jam, a);
            if run { self.sequence(a, b, sps) }
            for i in 0..INSERTS { self.bl[i][..n].fill(0.); self.br[i][..n].fill(0.) }
            let ramps = self.ramps(n); self.voices_to_mix(n, &ramps); if run { if self.jam { self.jam_audio(a, b, sps, n) } else if self.song { self.audio_clips(a, sps, n) } }
            if let Some(d) = &mut self.pdc { for (i, w) in d.direct.iter_mut().enumerate() { w.run(&mut self.bl[i][..n], &mut self.br[i][..n]) } } self.plugs_to_mix(n, &ramps);
            if let Some(t) = self.mon { let t = (t as usize).min(INSERTS - 1); for i in 0..n { let k = (done + i) * 2; if k + 1 >= self.inp_n { break } self.bl[t][i] += self.inp[k]; self.br[t][i] += self.inp[k + 1] } }
            if run && self.jam { let mut ch = false; for c in &mut self.cols { if let Some((r, at)) = c.next { if at < b { *c = Col { row: r, at, next: None }; ch = true } } } if ch { self.tell_jam() } }
            self.mix(n, sps);
            let o = &mut out[done * 2..(done + n) * 2]; if self.tick.0 >= 0 { self.tick.0 -= n as i64; if self.tick.0 < 0 { self.click = (1., 0., self.tick.1); } } let mut click = self.click;
            for i in 0..n { let mut c = 0.; if click.0 > 1e-3 { click.1 = wrap(click.1 + 1000. * click.2 / self.sr); c = fsin(click.1) * click.0 * 0.35; click.0 *= 0.9975 } o[i * 2] = (self.bl[0][i] + c).clamp(-1., 1.); o[i * 2 + 1] = (self.br[0][i] + c).clamp(-1., 1.) }
            self.click = click; if !self.offline { let mut s = self.sh.sc.load(Relaxed) as usize; for i in (0..n).step_by(4) { fbits(&self.sh.scope[s % SCOPE], (o[i * 2] + o[i * 2 + 1]) * 0.5); s += 1 } self.sh.sc.store(s as u32, Relaxed) }
            if run { self.pos = wrap_to.unwrap_or(b) } done += n;
        }
        self.inp_n = 0;
        if !self.offline {
            for i in 0..INSERTS { for s in 0..2 { fbits(&self.sh.peaks[i][s], self.pk[i][s]); self.pk[i][s] *= (-(total as f32) / (0.18 * self.sr)).exp() } }
            self.sh.pos.store(self.pos.to_bits(), Relaxed); self.sh.playing.store(self.playing, Relaxed); self.sh.seen.store(self.playing, Relaxed); self.sh.voices.store(self.voices.iter().filter(|v| v.on).count() as u32, Relaxed); self.sh.count.store((self.count.max(0) as f32 / (stepf(self.bpm, self.sr) * 4.)).ceil() as u32, Relaxed);
        }
    }

    fn automate(&mut self, on: bool, pos: f64) {
        let p = self.proj.clone(); self.bpm = p.bpm; if !on { drop(p); return }
        for i in 0..self.nch { let c = &p.channels[i]; self.ch[i].p = c.p; self.ch[i].vol = c.vol; self.ch[i].pan = c.pan }
        for c in &p.clips { if c.mute { continue } if let ClipKind::Auto(id) = c.kind { if pos >= c.start as f64 && pos < (c.start + c.len) as f64 && !p.track_mute[c.track] { if let Some(a) = p.autos.iter().find(|a| a.id == id) {
            let x = a.at((pos - c.start as f64) as f32 + c.off); match a.target { Target::Tempo => self.bpm = 40. + 200. * x, Target::ChanVol(i) => if let Some(i) = self.ci(i) { self.ch[i].vol = x * 1.25 }, Target::ChanPan(i) => if let Some(i) = self.ci(i) { self.ch[i].pan = x * 2. - 1. },
                Target::ChanParam(i, k) => if let Some(i) = self.ci(i) { if let Some(s) = self.ch[i].inst.specs().get(k as usize) { self.ch[i].p[k as usize] = s.from01(x) } },
                Target::PlugParam(id, k) => { if let Some(q) = self.plugs.iter_mut().find(|q| q.id == id) { if let Rt::Vst(v) = &mut q.rt { v.set_param(k, x as f64) } } else if let Some(f) = self.fx.iter_mut().find(|f| f.id == id) { f.set_param(k, x as f64) } } _ => {} }
        } } } }
    }
    /// Value of an automated mixer control right now, if a clip is driving it.
    fn auto_mix(&self, t: Target, spec: Option<&Spec>, base: f32) -> f32 {
        if !(self.playing && self.song) || self.jam { return base } let mut v = base;
        for c in &self.proj.clips { if c.mute { continue } if let ClipKind::Auto(id) = c.kind { if self.pos >= c.start as f64 && self.pos < (c.start + c.len) as f64 && !self.proj.track_mute[c.track] { if let Some(a) = self.proj.autos.iter().find(|a| a.id == id && a.target == t) { let x = a.at((self.pos - c.start as f64) as f32 + c.off); v = match (t, spec) { (_, Some(s)) => s.from01(x), (Target::InsertVol(_), _) => x * 1.25, (Target::InsertPan(_), _) => x * 2. - 1., _ => x } } } } }
        v
    }

    fn sequence(&mut self, a: f64, b: f64, sps: f32) {
        let p = self.proj.clone();
        if self.jam { for (i, c) in self.cols.into_iter().enumerate() { if p.track_mute[i] { continue } let play = |r: Option<u8>| r.and_then(|r| p.cell(i, r as usize)).and_then(|k| if let ClipKind::Pattern(id) = k { p.pat(id) } else { None }); let until = c.next.map_or(f64::MAX, |n| n.1); if let (Some(pt), true) = (play(c.row), a < until) { self.pattern(pt, c.at, c.at, until, a, b, sps) } if let Some((r, at)) = c.next { if at < b { if let Some(pt) = play(r) { self.pattern(pt, at, at, f64::MAX, a, b, sps) } } } } }
        else if self.song { for c in &p.clips { if c.mute { continue } if let ClipKind::Pattern(id) = c.kind { let (s, e) = (c.start as f64, (c.start + c.len) as f64); if b > s && a < e && !p.track_mute[c.track] { if let Some(pt) = p.pat(id) { self.pattern(pt, s - c.off as f64, s, e, a, b, sps) } } } } }
        else { let pt = p.cur_pat().clone(); self.pattern(&pt, 0., 0., pt.len as f64, a, b, sps) }
        if self.metro { let q = (a / 4.).ceil() * 4.; if q < b { self.tick = (self.latency() as i64, if (q as i64) % 16 == 0 { 1.5 } else { 1. }) } }
    }

    /// How late the sound leaves the master, in samples.
    pub fn latency(&self) -> usize { self.pdc.as_ref().map_or(0, |d| d.total) }
    fn ramps(&mut self, n: usize) -> Ramps {
        let mut ramps = [((0f32, 0f32), (0f32, 0f32)); MAX_CH + 1];
        for i in (0..self.nch).chain([PV]) { let c = &mut self.ch[i]; let v = if c.on { c.vol * c.vol * 1.25 } else { 0. }; let (l, r) = ((0.5 - c.pan * 0.5).sqrt() * 1.414 * v, (0.5 + c.pan * 0.5).sqrt() * 1.414 * v); if c.g[0] < 0. { c.g = [l, r] } ramps[i] = ((c.g[0], (l - c.g[0]) / n as f32), (c.g[1], (r - c.g[1]) / n as f32)); c.g = [l, r] }
        ramps
    }
    fn voices_to_mix(&mut self, n: usize, ramps: &Ramps) {
        for v in &mut self.voices { if !v.on { continue } let c = &self.ch[v.ci]; let t = c.insert as usize; let r = &ramps[v.ci]; v.render(&mut self.bl[t][..n], &mut self.br[t][..n], &c.p, r.0, r.1, self.sr) }
    }
    fn plugs_to_mix(&mut self, n: usize, ramps: &Ramps) {
        for q in &mut self.plugs {
            let mut i = 0; while i < q.no { q.off[i].1 -= n as i64; if q.off[i].1 <= 0 { if q.n < 128 { q.ev[q.n] = PEvent { on: false, pitch: q.off[i].0, vel: 0., at: (q.off[i].1 + n as i64).clamp(0, n as i64 - 1) as u32 }; q.n += 1 } q.no -= 1; q.off[i] = q.off[q.no] } else { i += 1 } }
            let ci = if q.id == PVID { PV } else { let Some(ci) = self.ch[..self.nch].iter().position(|c| c.id == q.id) else { continue }; ci }; let (mut l, mut r) = ([0f32; CHUNK], [0f32; CHUNK]); let ctx = FxCtx { sr: self.sr, sps: stepf(self.bpm, self.sr), playing: self.playing, pos: self.pos, levels: &self.lv };
            q.ev[..q.n].sort_unstable_by_key(|e| (e.at, e.on)); match &mut q.rt { Rt::Vst(x) => x.process(&mut l[..n], &mut r[..n], &q.ev[..q.n], &ctx), Rt::Real(x) => x.process(&mut l[..n], &mut r[..n], &q.ev[..q.n], &self.ch[ci].p) } q.n = 0; if let Some(w) = self.pdc.as_mut().and_then(|d| d.ch.iter_mut().find(|c| c.0 == q.id)) { w.1.run(&mut l[..n], &mut r[..n]) } let t = self.ch[ci].insert as usize; let g = &ramps[ci];
            for i in 0..n { self.bl[t][i] += l[i] * (g.0.0 + g.0.1 * i as f32); self.br[t][i] += r[i] * (g.1.0 + g.1.1 * i as f32) }
        }
    }

    fn audio_clips(&mut self, a: f64, sps: f32, n: usize) { let p = self.proj.clone(); for c in &p.clips { if !c.mute && !p.track_mute[c.track] { self.audio_clip(c, c.start as f64, a, sps, n) } } }
    /// Loops of the Jam grid. Each starts over at the end of its last whole beat.
    fn jam_audio(&mut self, a: f64, b: f64, sps: f32, n: usize) {
        let p = self.proj.clone(); for (i, c) in self.cols.into_iter().enumerate() { if p.track_mute[i] { continue } let until = c.next.map_or(f64::MAX, |x| x.1); for (row, at, from, to) in [(c.row, c.at, a, until), (c.next.and_then(|x| x.0), until, until, f64::MAX)] {
            if from >= b || at >= b || a >= to { continue } let Some(k) = row.and_then(|r| p.cell(i, r as usize)) else { continue }; let ClipKind::Audio { smp, offset, x, .. } = k else { continue }; let Some(s) = self.bank.iter().find(|b| b.0 == smp) else { continue }; let len = loop_len(s.1.secs() - offset, &x, p.bpm) as f64;
            // A repeat can begin inside this block, so the one before it and the one after it both get a chance.
            let r0 = ((a - at) / len).floor().max(0.); for r in [r0, r0 + 1.] { let st = at + r * len; if st < b && st < to { self.audio_clip(&Clip { len: len.min(to - st) as f32, kind: k, ..CLIP }, st, a, sps, n) } } } }
    }
    fn audio_clip(&mut self, c: &Clip, start: f64, a: f64, sps: f32, n: usize) {
        if let ClipKind::Audio { smp, offset, gain, insert, x: fx } = c.kind {
            let f0 = (a - start) * sps as f64; let len = (c.len * sps) as f64; if f0 + n as f64 <= 0. || f0 >= len { return }
            // A stretched copy that isn't ready yet is replaced by the file itself.
            let (hit, ratio) = match fx.key(smp, self.proj.bpm).and_then(|k| self.bank.iter().find(|b| b.0 == k)) { Some(b) => (Some(b), fx.ratio(self.proj.bpm)), None => (self.bank.iter().find(|b| b.0 == smp), 1.) };
            let Some(s) = hit.map(|b| &b.1) else { return }; let k = s.sr as f64 / self.sr as f64; let base = offset as f64 * ratio as f64 * s.sr as f64; let (fi, fo) = ((fx.fin * sps) as f64, (fx.fout * sps) as f64); let t = insert as usize; let fd = 0.004 * self.sr as f64;
            for i in 0..n { let f = f0 + i as f64; if f < 0. || f >= len { continue } let e = ((f / fd.max(fi)).min((len - f) / fd.max(fo))).min(1.) as f32 * gain; let (x, y) = s.read(base + f * k); self.bl[t][i] += x * e; self.br[t][i] += y * e }
        }
    }

    fn mix(&mut self, n: usize, sps: f32) {
        let p = self.proj.clone(); let solo = p.mixer.iter().skip(1).any(|m| m.solo);
        for t in (1..INSERTS).chain([0]) {
            let m = &p.mixer[t]; let late = self.pdc.as_ref().map_or(0, |d| d.at[t]); let ctx = FxCtx { sr: self.sr, sps, playing: self.playing && self.count <= 0, pos: (self.pos - late as f64 / sps as f64).max(0.), levels: &self.lv };
            for f in &m.fx { if !f.on { continue } let Some(k) = self.fx.iter().position(|x| x.id == f.id) else { continue };
                let mut fp = f.p; let mut mx = f.mix; if self.song && self.playing && !p.autos.is_empty() { for (i, s) in f.kind.specs().iter().enumerate() { fp[i] = self.auto_mix(Target::FxParam(t as u8, f.id, i as u8), Some(s), fp[i]) } mx = self.auto_mix(Target::FxMix(t as u8, f.id), None, mx) }
                let rest = self.rest; self.fx[k].run(&mut self.bl[t][..n], &mut self.br[t][..n], f, &fp, mx, &ctx, rest) }
            let on = !m.mute && (t == 0 || !solo || m.solo || p.mixer.iter().enumerate().any(|(i, x)| i > 0 && x.solo && (x.out as usize == t || x.sends.iter().any(|s| s.0 as usize == t))));
            let v = if on { let v = self.auto_mix(Target::InsertVol(t as u8), None, m.vol); v * v * 1.5625 } else { 0. }; let pn = self.auto_mix(Target::InsertPan(t as u8), None, m.pan); let (l, r) = ((1. - pn).min(1.) * v, (1. + pn).min(1.) * v);
            let g = &mut self.g[t]; if g[0] < 0. { *g = [l, r] } let (dl, dr) = ((l - g[0]) / n as f32, (r - g[1]) / n as f32); let mut pk = [0f32; 2];
            for i in 0..n { let x = self.bl[t][i] * (g[0] + dl * i as f32); let y = self.br[t][i] * (g[1] + dr * i as f32); pk[0] = pk[0].max(x.abs()); pk[1] = pk[1].max(y.abs()); self.bl[t][i] = x; self.br[t][i] = y }
            *g = [l, r]; self.lv[t] = pk[0].max(pk[1]); for s in 0..2 { self.pk[t][s] = self.pk[t][s].max(pk[s]) }
            if t == 0 { continue } let (sl, sr) = (self.bl[t], self.br[t]);
            for (k, (o, amt)) in m.sends.iter().enumerate() { let (mut l, mut r) = (sl, sr); if let Some(w) = self.pdc.as_mut().and_then(|d| d.sends.get_mut(t)).and_then(|s| s.get_mut(k)) { w.run(&mut l[..n], &mut r[..n]) } let (o, g) = (*o as usize, amt * amt); for i in 0..n { self.bl[o][i] += l[i] * g; self.br[o][i] += r[i] * g } }
            let (mut l, mut r) = (sl, sr); if let Some(d) = &mut self.pdc { d.out[t].run(&mut l[..n], &mut r[..n]) } let o = m.out as usize; for i in 0..n { self.bl[o][i] += l[i]; self.br[o][i] += r[i] }
        }
    }
}
/// How long a loop is in the Jam grid: its length in steps, to the nearest beat.
pub fn loop_len(secs: f32, x: &ClipFx, bpm: f32) -> f32 { let l = secs.max(0.05) * x.ratio(bpm) * bpm / 15.; (l / 4.).round().max(1.) * 4. }
type Ramps = [((f32, f32), (f32, f32)); MAX_CH + 1];
fn push_ev(q: &mut Plug, e: PEvent) { if q.n < 128 { q.ev[q.n] = e; q.n += 1 } }
#[inline] pub fn stepf(bpm: f32, sr: f32) -> f32 { sr * 15. / bpm }
