//! The real-time engine: sequencer, voices, mixer. Runs on the audio thread and never allocates, locks or frees there.
use crate::{dsp::*, model::*, synth::*, vst::{PEvent, PluginRt}};
use std::sync::{atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering::Relaxed}, Arc};

pub const SCOPE: usize = 1024;
/// Numbers the interface reads while audio runs.
pub struct Shared { pub pos: AtomicU64, pub playing: AtomicBool, pub peaks: [[AtomicU32; 2]; INSERTS], pub cpu: AtomicU32, pub scope: [AtomicU32; SCOPE], pub sc: AtomicU32, pub voices: AtomicU32, pub in_peak: AtomicU32, pub count: AtomicU32, pub live: AtomicU64, pub late: AtomicU32, pub rec_at: AtomicU64, pub seen: AtomicBool }
impl Shared {
    pub fn new() -> Arc<Self> { Arc::new(Shared { pos: AtomicU64::new(0), playing: AtomicBool::new(false), peaks: std::array::from_fn(|_| [AtomicU32::new(0), AtomicU32::new(0)]), cpu: AtomicU32::new(0), scope: std::array::from_fn(|_| AtomicU32::new(0)), sc: AtomicU32::new(0), voices: AtomicU32::new(0), in_peak: AtomicU32::new(0), count: AtomicU32::new(0), live: AtomicU64::new(0), late: AtomicU32::new(0), rec_at: AtomicU64::new(f64::NAN.to_bits()), seen: AtomicBool::new(false) }) }
    pub fn pos(&self) -> f64 { f64::from_bits(self.pos.load(Relaxed)) }
    pub fn peak(&self, i: usize, s: usize) -> f32 { f32::from_bits(self.peaks[i][s].load(Relaxed)) }
}

pub enum Cmd {
    Project(Arc<Project>), Sample(Id, Arc<Sample>), Fx(Box<FxRt>), Plug(Id, Rt), Play(f64), Stop, Song(bool), On(Id, u8, f32), Off(Id, u8), Hit(Id, u8, f32),
    Preview(Box<Channel>, Option<Arc<Sample>>), StopPreview, Metro(bool), CountIn(u32), Limits { voices: usize, rest: bool }, Panic, DropFx(Id), DropPlug(Id),
}
/// Things the audio thread is done with; freed on the interface thread.
pub enum Trash { P(#[allow(dead_code)] Arc<Project>), F(#[allow(dead_code)] Box<FxRt>), G(#[allow(dead_code)] Rt), C(#[allow(dead_code)] Box<Channel>), S(#[allow(dead_code)] Option<Arc<Sample>>) }

#[derive(Clone, Copy)]
struct Ch { id: Id, p: [f32; PN], vol: f32, pan: f32, insert: u8, inst: Inst, on: bool, g: [f32; 2], last: f32, smp: usize }
const BLANK: Ch = Ch { id: 0, p: [0.; PN], vol: 0., pan: 0., insert: 0, inst: Inst::Kick, on: false, g: [-1.; 2], last: -1., smp: usize::MAX };
const PV: usize = MAX_CH; pub const PVID: Id = u64::MAX;
/// An instrument that makes its own sound: a VST3 plugin or a sampled real instrument.
pub enum Rt { Vst(Box<PluginRt>), Real(Box<crate::real::RealRt>) }
struct Plug { id: Id, rt: Rt, ev: [PEvent; 128], n: usize, off: [(u8, i64); 128], no: usize }

pub struct Engine {
    pub sr: f32, pub proj: Arc<Project>, sh: Arc<Shared>, bank: Vec<(Id, Arc<Sample>)>, fx: Vec<Box<FxRt>>, plugs: Vec<Plug>, voices: Vec<Voice>, ch: Vec<Ch>, nch: usize, age: u64, bpm: f32,
    pub playing: bool, pub song: bool, pub pos: f64, metro: bool, count: i64, count_len: i64, click: (f32, f32, f32), max: usize, rest: bool, bl: Box<[Buf; INSERTS]>, br: Box<[Buf; INSERTS]>, g: [[f32; 2]; INSERTS], lv: [f32; INSERTS], pk: [[f32; 2]; INSERTS],
    pv: Option<Box<Channel>>, pv_s: Option<Arc<Sample>>, pub trash: Option<rtrb::Producer<Trash>>, pub offline: bool,
}
fn fbits(a: &AtomicU32, v: f32) { a.store(v.to_bits(), Relaxed) }

impl Engine {
    pub fn new(sr: f32, proj: Arc<Project>, sh: Arc<Shared>) -> Self {
        let mut e = Engine { sr, proj: proj.clone(), sh, bank: Vec::with_capacity(4096), fx: Vec::with_capacity(512), plugs: Vec::with_capacity(256), voices: (0..512).map(|_| Voice::ready()).collect(), ch: vec![BLANK; MAX_CH + 1], nch: 0, age: 1, bpm: proj.bpm, playing: false, song: false, pos: 0., metro: false, count: 0, count_len: 0, click: (0., 0., 1.), max: 256, rest: true, bl: Box::new([[0.; CHUNK]; INSERTS]), br: Box::new([[0.; CHUNK]; INSERTS]), g: [[-1.; 2]; INSERTS], lv: [0.; INSERTS], pk: [[0.; 2]; INSERTS], pv: None, pv_s: None, trash: None, offline: false };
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
            Cmd::Play(p) => { self.hush(); self.pos = p; self.playing = true; self.count = self.count_len }
            Cmd::Stop => { self.playing = false; self.count = 0; self.hush() }
            Cmd::Song(s) => self.song = s,
            Cmd::On(id, p, v) => if let Some(ci) = self.ci(id) { self.note(ci, p, v, 0, None) },
            Cmd::Hit(id, p, v) => if let Some(ci) = self.ci(id) { let g = (stepf(self.bpm, self.sr) * 2.) as i64; self.note(ci, p, v, 0, Some(g)) },
            Cmd::Off(id, p) => { for v in &mut self.voices { if v.on && v.ch == id && v.pitch == p && v.held { v.release() } } if let Some(q) = self.plugs.iter_mut().find(|q| q.id == id) { push_ev(q, PEvent { on: false, pitch: p, vel: 0., at: 0 }) } }
            Cmd::Preview(c, s) => {
                for v in &mut self.voices { if v.on && v.ch == PVID { v.choke() } }
                self.ch[PV] = Ch { id: PVID, p: c.p, vol: 0.8, pan: 0., insert: 0, inst: c.inst, on: true, g: [-1.; 2], last: -1., smp: usize::MAX }; let gate = (self.sr * if c.inst == Inst::Riser { 1.8 } else { 0.55 }) as i64;
                let o = std::mem::replace(&mut self.pv_s, s); self.bin(Trash::S(o)); if let Some(o) = self.pv.replace(c) { self.bin(Trash::C(o)) } self.note(PV, 60, 0.85, 0, Some(gate));
            }
            Cmd::StopPreview => { for v in &mut self.voices { if v.on && v.ch == PVID { v.choke() } } }
            Cmd::Metro(m) => self.metro = m, Cmd::CountIn(b) => self.count_len = (b as f32 * 16. * stepf(self.bpm, self.sr)) as i64,
            Cmd::Limits { voices, rest } => { self.max = voices.clamp(16, 512); self.rest = rest }
            Cmd::Panic => { self.playing = false; for v in &mut self.voices { v.on = false } self.hush() }
        }
    }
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

    fn note(&mut self, ci: usize, pitch: u8, vel: f32, at: u32, gate: Option<i64>) {
        let c = self.ch[ci]; self.age += 1;
        if matches!(c.inst, Inst::Plugin | Inst::Real) { if let Some(q) = self.plugs.iter_mut().find(|q| q.id == c.id) { push_ev(q, PEvent { on: true, pitch, vel, at }); if let Some(g) = gate { if q.no < 128 { q.off[q.no] = (pitch, g + at as i64); q.no += 1 } } } return }
        let smp = if ci == PV { self.pv_s.clone() } else { self.bank.get(c.smp).map(|b| b.1.clone()) };
        let grp = match c.inst { Inst::Sub => 1, Inst::Hat | Inst::OpenHat => 2, _ => 0 };
        if grp > 0 { for v in &mut self.voices { if v.on && v.group == grp && (grp == 2 || v.ch == c.id) { v.choke() } } }
        let (mut slot, mut best, mut live) = (None, (u64::MAX, 0), 0);
        for (i, v) in self.voices.iter().enumerate() { if !v.on { if slot.is_none() { slot = Some(i) } } else { live += 1; if v.age < best.0 { best = (v.age, i) } } }
        let i = if live >= self.max { best.1 } else { slot.unwrap_or(best.1) };
        let from = if c.inst == Inst::Synth && c.p[23] > 0.001 && c.last >= 0. { Some(c.last) } else { None }; self.ch[ci].last = pitch as f32;
        self.voices[i].start(c.id, ci, c.inst, pitch, vel, at, gate, self.age, from, smp, &c.p);
    }

    /// Starts every note of a pattern that falls in steps [a, b). `start` is where the pattern begins; it repeats every pattern length until `end`.
    fn pattern(&mut self, pat: &Pattern, start: f64, end: f64, a: f64, b: f64, sps: f32) {
        let len = pat.len as f64; let k0 = ((a - start) / len).floor(); let sw = self.proj.swing as f64 * 0.6;
        for (ch, notes) in &pat.notes {
            let Some(ci) = self.ci(*ch) else { continue };
            for n in notes { let s = n.s as f64 + if (n.s as i64) & 1 == 1 { sw } else { 0. }; for k in [k0 - 1., k0, k0 + 1.] { let t = start + k * len + s; if k >= 0. && t >= a && t < b && t < end { let cut = (end - t).min(n.l as f64); self.note(ci, n.p, n.v, ((t - a) * sps as f64 + 0.01) as u32, Some((cut * sps as f64) as i64)) } } }
        }
    }

    pub fn length(&self) -> f64 { if self.song { self.proj.song_len() as f64 } else { self.proj.cur_pat().len as f64 } }

    /// Fills interleaved stereo output.
    pub fn process(&mut self, out: &mut [f32]) {
        let total = out.len() / 2; let mut done = 0;
        while done < total {
            let mut n = (total - done).min(CHUNK); let sps = stepf(self.bpm, self.sr); let mut run = self.playing;
            if self.playing && self.count > 0 {
                run = false; n = n.min(self.count as usize); let beat = (sps * 4.) as i64; let into = self.count_len - self.count; if beat > 0 && into % beat < n as i64 && (into % beat == 0 || into % beat + n as i64 > beat) { self.click = (1., 0., if into < beat { 1.5 } else { 1. }) } self.count -= n as i64;
            }
            let mut wrap_to = None;
            if run {
                let (lo, hi) = if self.song && self.proj.loop_on && self.pos < self.proj.loop_b as f64 { (self.proj.loop_a as f64, self.proj.loop_b as f64) } else { (0., self.length()) };
                if self.pos >= hi { self.pos = if self.offline { self.pos } else { lo } } let left = ((hi - self.pos) * sps as f64).ceil().max(1.) as usize; if left <= n && !self.offline { n = left; wrap_to = Some(lo) }
            }
            let span = n as f64 / sps as f64; let (a, b) = (self.pos, self.pos + span);
            self.automate(run && self.song, a);
            if run { self.sequence(a, b, sps) }
            for i in 0..INSERTS { self.bl[i][..n].fill(0.); self.br[i][..n].fill(0.) }
            self.voices_to_mix(n); if run && self.song { self.audio_clips(a, sps, n) }
            self.mix(n, sps);
            let o = &mut out[done * 2..(done + n) * 2]; let mut click = self.click;
            for i in 0..n { let mut c = 0.; if click.0 > 1e-3 { click.1 = wrap(click.1 + 1000. * click.2 / self.sr); c = fsin(click.1) * click.0 * 0.35; click.0 *= 0.9975 } o[i * 2] = (self.bl[0][i] + c).clamp(-1., 1.); o[i * 2 + 1] = (self.br[0][i] + c).clamp(-1., 1.) }
            self.click = click; if !self.offline { let mut s = self.sh.sc.load(Relaxed) as usize; for i in (0..n).step_by(4) { fbits(&self.sh.scope[s % SCOPE], (o[i * 2] + o[i * 2 + 1]) * 0.5); s += 1 } self.sh.sc.store(s as u32, Relaxed) }
            if run { self.pos = wrap_to.unwrap_or(b) } done += n;
        }
        if !self.offline {
            for i in 0..INSERTS { for s in 0..2 { fbits(&self.sh.peaks[i][s], self.pk[i][s]); self.pk[i][s] *= (-(total as f32) / (0.18 * self.sr)).exp() } }
            self.sh.pos.store(self.pos.to_bits(), Relaxed); self.sh.playing.store(self.playing, Relaxed); self.sh.seen.store(self.playing, Relaxed); self.sh.voices.store(self.voices.iter().filter(|v| v.on).count() as u32, Relaxed); self.sh.count.store((self.count.max(0) as f32 / (stepf(self.bpm, self.sr) * 4.)).ceil() as u32, Relaxed);
        }
    }

    fn automate(&mut self, on: bool, pos: f64) {
        let p = self.proj.clone(); self.bpm = p.bpm; if !on { drop(p); return }
        for i in 0..self.nch { let c = &p.channels[i]; self.ch[i].p = c.p; self.ch[i].vol = c.vol; self.ch[i].pan = c.pan }
        for c in &p.clips { if let ClipKind::Auto(id) = c.kind { if pos >= c.start as f64 && pos < (c.start + c.len) as f64 && !p.track_mute[c.track] { if let Some(a) = p.autos.iter().find(|a| a.id == id) {
            let x = a.at((pos - c.start as f64) as f32); match a.target { Target::Tempo => self.bpm = 40. + 200. * x, Target::ChanVol(i) => if let Some(i) = self.ci(i) { self.ch[i].vol = x * 1.25 }, Target::ChanPan(i) => if let Some(i) = self.ci(i) { self.ch[i].pan = x * 2. - 1. },
                Target::ChanParam(i, k) => if let Some(i) = self.ci(i) { if let Some(s) = self.ch[i].inst.specs().get(k as usize) { self.ch[i].p[k as usize] = s.from01(x) } }, _ => {} }
        } } } }
    }
    /// Value of an automated mixer control right now, if a clip is driving it.
    fn auto_mix(&self, t: Target, spec: Option<&Spec>, base: f32) -> f32 {
        if !(self.playing && self.song) { return base } let mut v = base;
        for c in &self.proj.clips { if let ClipKind::Auto(id) = c.kind { if self.pos >= c.start as f64 && self.pos < (c.start + c.len) as f64 && !self.proj.track_mute[c.track] { if let Some(a) = self.proj.autos.iter().find(|a| a.id == id && a.target == t) { let x = a.at((self.pos - c.start as f64) as f32); v = match (t, spec) { (_, Some(s)) => s.from01(x), (Target::InsertVol(_), _) => x * 1.25, (Target::InsertPan(_), _) => x * 2. - 1., _ => x } } } } }
        v
    }

    fn sequence(&mut self, a: f64, b: f64, sps: f32) {
        let p = self.proj.clone();
        if self.song { for c in &p.clips { if let ClipKind::Pattern(id) = c.kind { let (s, e) = (c.start as f64, (c.start + c.len) as f64); if b > s && a < e && !p.track_mute[c.track] { if let Some(pt) = p.pat(id) { self.pattern(pt, s, e, a, b, sps) } } } } }
        else { let pt = p.cur_pat().clone(); self.pattern(&pt, 0., pt.len as f64, a, b, sps) }
        if self.metro { let q = (a / 4.).ceil() * 4.; if q < b { self.click = (1., 0., if (q as i64) % 16 == 0 { 1.5 } else { 1. }) } }
    }

    fn voices_to_mix(&mut self, n: usize) {
        let mut ramps = [((0f32, 0f32), (0f32, 0f32)); MAX_CH + 1];
        for i in (0..self.nch).chain([PV]) { let c = &mut self.ch[i]; let v = if c.on { c.vol * c.vol * 1.25 } else { 0. }; let (l, r) = ((0.5 - c.pan * 0.5).sqrt() * 1.414 * v, (0.5 + c.pan * 0.5).sqrt() * 1.414 * v); if c.g[0] < 0. { c.g = [l, r] } ramps[i] = ((c.g[0], (l - c.g[0]) / n as f32), (c.g[1], (r - c.g[1]) / n as f32)); c.g = [l, r] }
        for v in &mut self.voices { if !v.on { continue } let c = &self.ch[v.ci]; let t = c.insert as usize; let r = &ramps[v.ci]; v.render(&mut self.bl[t][..n], &mut self.br[t][..n], &c.p, r.0, r.1, self.sr) }
        for q in &mut self.plugs {
            let mut i = 0; while i < q.no { q.off[i].1 -= n as i64; if q.off[i].1 <= 0 { if q.n < 128 { q.ev[q.n] = PEvent { on: false, pitch: q.off[i].0, vel: 0., at: (q.off[i].1 + n as i64).clamp(0, n as i64 - 1) as u32 }; q.n += 1 } q.no -= 1; q.off[i] = q.off[q.no] } else { i += 1 } }
            let ci = if q.id == PVID { PV } else { let Some(ci) = self.ch[..self.nch].iter().position(|c| c.id == q.id) else { continue }; ci }; let (mut l, mut r) = ([0f32; CHUNK], [0f32; CHUNK]); let ctx = FxCtx { sr: self.sr, sps: stepf(self.bpm, self.sr), playing: self.playing, pos: self.pos, levels: &self.lv };
            q.ev[..q.n].sort_unstable_by_key(|e| (e.at, e.on)); match &mut q.rt { Rt::Vst(x) => x.process(&mut l[..n], &mut r[..n], &q.ev[..q.n], &ctx), Rt::Real(x) => x.process(&mut l[..n], &mut r[..n], &q.ev[..q.n], &self.ch[ci].p) } q.n = 0; let t = self.ch[ci].insert as usize; let g = &ramps[ci];
            for i in 0..n { self.bl[t][i] += l[i] * (g.0.0 + g.0.1 * i as f32); self.br[t][i] += r[i] * (g.1.0 + g.1.1 * i as f32) }
        }
    }

    fn audio_clips(&mut self, a: f64, sps: f32, n: usize) {
        for c in &self.proj.clips { if let ClipKind::Audio { smp, offset, gain, insert } = c.kind {
            let f0 = (a - c.start as f64) * sps as f64; let len = (c.len * sps) as f64; if f0 + n as f64 <= 0. || f0 >= len || self.proj.track_mute[c.track] { continue }
            let Some(s) = self.bank.iter().find(|b| b.0 == smp).map(|b| &b.1) else { continue }; let k = s.sr as f64 / self.sr as f64; let base = offset as f64 * s.sr as f64; let t = insert as usize; let fd = 0.004 * self.sr as f64;
            for i in 0..n { let f = f0 + i as f64; if f < 0. || f >= len { continue } let e = ((f / fd).min((len - f) / fd)).min(1.) as f32 * gain; let (x, y) = s.read(base + f * k); self.bl[t][i] += x * e; self.br[t][i] += y * e }
        } }
    }

    fn mix(&mut self, n: usize, sps: f32) {
        let p = self.proj.clone(); let solo = p.mixer.iter().skip(1).any(|m| m.solo);
        for t in (1..INSERTS).chain([0]) {
            let m = &p.mixer[t]; let ctx = FxCtx { sr: self.sr, sps, playing: self.playing && self.count <= 0, pos: self.pos, levels: &self.lv };
            for f in &m.fx { if !f.on { continue } let Some(k) = self.fx.iter().position(|x| x.id == f.id) else { continue };
                let mut fp = f.p; let mut mx = f.mix; if self.song && self.playing && !p.autos.is_empty() { for (i, s) in f.kind.specs().iter().enumerate() { fp[i] = self.auto_mix(Target::FxParam(t as u8, f.id, i as u8), Some(s), fp[i]) } mx = self.auto_mix(Target::FxMix(t as u8, f.id), None, mx) }
                let rest = self.rest; self.fx[k].run(&mut self.bl[t][..n], &mut self.br[t][..n], f, &fp, mx, &ctx, rest) }
            let on = !m.mute && (t == 0 || !solo || m.solo || p.mixer.iter().enumerate().any(|(i, x)| x.solo && x.out as usize == t && i > 0));
            let v = if on { let v = self.auto_mix(Target::InsertVol(t as u8), None, m.vol); v * v * 1.5625 } else { 0. }; let pn = self.auto_mix(Target::InsertPan(t as u8), None, m.pan); let (l, r) = ((1. - pn).min(1.) * v, (1. + pn).min(1.) * v);
            let g = &mut self.g[t]; if g[0] < 0. { *g = [l, r] } let (dl, dr) = ((l - g[0]) / n as f32, (r - g[1]) / n as f32); let mut pk = [0f32; 2];
            for i in 0..n { let x = self.bl[t][i] * (g[0] + dl * i as f32); let y = self.br[t][i] * (g[1] + dr * i as f32); pk[0] = pk[0].max(x.abs()); pk[1] = pk[1].max(y.abs()); self.bl[t][i] = x; self.br[t][i] = y }
            *g = [l, r]; self.lv[t] = pk[0].max(pk[1]); for s in 0..2 { self.pk[t][s] = self.pk[t][s].max(pk[s]) }
            if t > 0 && self.lv[t] > 0. { let o = m.out as usize; for i in 0..n { let (x, y) = (self.bl[t][i], self.br[t][i]); self.bl[o][i] += x; self.br[o][i] += y } }
        }
    }
}
fn push_ev(q: &mut Plug, e: PEvent) { if q.n < 128 { q.ev[q.n] = e; q.n += 1 } }
#[inline] pub fn stepf(bpm: f32, sr: f32) -> f32 { sr * 15. / bpm }
