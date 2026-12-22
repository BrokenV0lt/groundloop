//! Voices: drum synthesis, the Volt synth and the sampler. No allocation while playing.
use crate::{dsp::*, model::*};
use std::sync::Arc;

pub struct Sample { pub l: Vec<f32>, pub r: Vec<f32>, pub sr: f32, pub peaks: Vec<(f32, f32)> }
impl Sample {
    pub fn new(l: Vec<f32>, r: Vec<f32>, sr: f32) -> Self { let peaks = l.chunks(256).map(|c| c.iter().fold((0f32, 0f32), |a, x| (a.0.min(*x), a.1.max(*x)))).collect(); Sample { l, r, sr, peaks } }
    pub fn secs(&self) -> f32 { self.l.len() as f32 / self.sr }
    #[inline(always)] pub fn read(&self, pos: f64) -> (f32, f32) {
        let i = pos as usize; if pos < 0. || i + 2 >= self.l.len() { return (0., 0.) }
        let f = (pos - i as f64) as f32; let h = |d: &[f32]| { let (a, b, c, e) = (d[i.saturating_sub(1)], d[i], d[i + 1], d[i + 2]); let (c1, c2, c3) = (0.5 * (c - a), a - 2.5 * b + 2. * c - 0.5 * e, 0.5 * (e - a) + 1.5 * (b - c)); ((c3 * f + c2) * f + c1) * f + b };
        (h(&self.l), h(&self.r))
    }
}

#[derive(Clone, Copy, PartialEq)] enum Stage { A, D, R, Off }

pub struct Voice {
    pub on: bool, pub ch: Id, pub ci: usize, pub inst: Inst, pub pitch: u8, pub vel: f32, pub delay: u32, pub gate: i64, pub held: bool, pub group: u8, pub age: u64,
    t: u32, fade: f32, fading: bool, stage: Stage, env: f32, fenv: f32, ph: [f32; 7], pb: [f32; 7], ps: f32, pm: f32, lfo: f32, rng: u32, f: [Svf; 2], g: [Svf; 2], note: f32,
    e1: f32, e2: f32, pe: f32, smp: Option<Arc<Sample>>, pos: f64, ks: Vec<f32>, kw: usize, fm: [Svf; 6], pub pan: f32, bend: f32, bend_to: f32, bend_k: f32,
}
/// Matches loudness between sounds, so each one arrives at a sensible level.
fn trim(i: Inst) -> f32 { use Inst::*; match i { Kick => 0.95, Sub => 0.8, Snare => 0.75, Clap => 0.9, Snap => 1.0, Hat => 0.5, OpenHat => 0.42, Ride => 0.55, Crash => 0.45, Shaker => 0.5, Rim => 0.6, Tom => 0.8, Conga => 0.75, Cowbell => 0.35, Riser => 0.5, Impact => 0.9, Zap => 0.45, Synth => 0.32, Sampler => 0.8, Plugin | Real => 1., Pluck => 0.75, Vox => 0.8 } }

impl Voice {
    pub fn idle() -> Self { Voice { on: false, ch: 0, ci: 0, inst: Inst::Kick, pitch: 60, vel: 0., delay: 0, gate: 0, held: false, group: 0, age: 0, t: 0, fade: 1., fading: false, stage: Stage::Off, env: 0., fenv: 0., ph: [0.; 7], pb: [0.; 7], ps: 0., pm: 0., lfo: 0., rng: 1, f: Default::default(), g: Default::default(), note: 60., e1: 0., e2: 0., pe: 0., smp: None, pos: 0., ks: Vec::new(), kw: 0, fm: Default::default(), pan: 0., bend: 0., bend_to: 0., bend_k: 0. } }
    /// A voice with its string memory ready, so starting a note never allocates.
    pub fn ready() -> Self { Voice { ks: vec![0.; 8192], ..Voice::idle() } }
    #[allow(clippy::too_many_arguments)]
    pub fn start(&mut self, ch: Id, ci: usize, inst: Inst, pitch: u8, vel: f32, delay: u32, gate: Option<i64>, age: u64, from: Option<f32>, smp: Option<Arc<Sample>>, p: &[f32; PN]) {
        let ks = std::mem::take(&mut self.ks); *self = Voice { ks, on: true, ch, ci, inst, pitch, vel: vel.powf(1.3), delay, gate: gate.unwrap_or(i64::MAX), held: gate.is_none(), age, stage: Stage::A, rng: (age as u32).wrapping_mul(2_654_435_761) | 1, note: from.unwrap_or(pitch as f32), e1: 1., e2: 1., pe: 1., fenv: 1., ..Voice::idle() };
        self.group = match inst { Inst::Sub => 1, Inst::Hat | Inst::OpenHat => 2, _ => 0 };
        if inst == Inst::Synth && p[5] > 1. { for i in 0..7 { self.ph[i] = wrap(noise(&mut self.rng) + 1.); self.pb[i] = wrap(noise(&mut self.rng) + 1.) } }
        if inst == Inst::Sampler { match &smp { Some(s) => { let n = s.l.len() as f64; self.pos = if p[7] > 0.5 { n * p[3] as f64 - 2. } else { n * p[2] as f64 } } None => self.on = false } self.smp = smp }
        // An old sample handle is never the last one: the sample bank keeps every sample alive.
    }
    /// Slides to another pitch over `n` samples.
    pub fn slide(&mut self, to: u8, n: f32) { self.bend_to = to as f32 - self.pitch as f32; self.bend_k = (self.bend_to - self.bend) / n.max(64.) }
    pub fn sounding(&self) -> bool { self.on && !self.fading }
    pub fn release(&mut self) { self.gate = 0; self.held = false }
    pub fn choke(&mut self) { self.fading = true }
    pub fn dead(&self) -> bool { !self.on }

    /// Adds this voice to (l, r). `gl`/`gr` ramp from .0 by .1 per sample.
    pub fn render(&mut self, l: &mut [f32], r: &mut [f32], p: &[f32; PN], gl: (f32, f32), gr: (f32, f32), sr: f32) {
        let n = l.len(); let st = (self.delay as usize).min(n); self.delay -= st as u32; if st == n { return }
        let (mut bl, mut br) = ([0f32; CHUNK], [0f32; CHUNK]); let m = n - st;
        if self.bend != self.bend_to { let b = self.bend + self.bend_k * m as f32; self.bend = if (self.bend_k > 0.) == (b > self.bend_to) || self.bend_k == 0. { self.bend_to } else { b } }
        match self.inst { Inst::Synth => self.synth(&mut bl[..m], &mut br[..m], p, sr), Inst::Sampler => self.sampler(&mut bl[..m], &mut br[..m], p, sr), Inst::Vox => self.vox(&mut bl[..m], &mut br[..m], p, sr), Inst::Pluck => { self.pluck(&mut bl[..m], p, sr); br = bl } _ => { self.drum(&mut bl[..m], p, sr); br = bl } }
        self.t += m as u32; if self.gate != i64::MAX { self.gate -= m as i64 }
        let v = self.vel * trim(self.inst); let (pl, pr) = ((1. - self.pan).min(1.), (1. + self.pan).min(1.)); let fk = (-1. / (0.004 * sr)).exp();
        for i in 0..m { let j = (st + i) as f32; if self.fading { self.fade *= fk } let g = v * self.fade; l[st + i] += bl[i] * g * pl * (gl.0 + gl.1 * j); r[st + i] += br[i] * g * pr * (gr.0 + gr.1 * j) }
        if self.fading && self.fade < 1e-3 { self.on = false }
    }

    fn synth(&mut self, l: &mut [f32], r: &mut [f32], p: &[f32; PN], sr: f32) {
        let dt = 1. / sr; let n = l.len(); let tgt = self.pitch as f32 + self.bend; let uni = (p[5] as usize).clamp(1, 7); let ug = 1. / (uni as f32).sqrt();
        let (wa, wb, ft) = (p[1] as u8, p[2] as u8, p[24] as u8); let gk = if p[23] > 0.001 { 1. - (-(CHUNK as f32) * dt / (p[23] * 0.3)).exp() } else { 1. };
        self.note += (tgt - self.note) * gk; self.lfo = wrap(self.lfo + p[20] * n as f32 * dt); let lf = fsin(self.lfo);
        let f0 = mtof(self.note + p[0] + lf * p[21] * p[21] * 12.); let fb = f0 * (p[3] / 12.).exp2();
        let fk = (-(n as f32) * dt / (p[15] * 0.35)).exp(); let cut = p[12] * (p[14] * 6. * self.fenv + lf * p[22] * 3.).exp2(); let co = SvfC::new(cut.clamp(25., 19500.), p[13], sr);
        let fm = p[10] * p[10] * 7. * (0.25 + 0.75 * self.fenv); self.fenv *= fk;
        let (mut da, mut db_, mut pl, mut pr) = ([0f32; 7], [0f32; 7], [0f32; 7], [0f32; 7]);
        for u in 0..uni { let x = if uni == 1 { 0. } else { u as f32 / (uni - 1) as f32 * 2. - 1. }; let d = (x * p[6] / 1200.).exp2(); da[u] = (f0 * d * dt).min(0.45); db_[u] = (fb * d * dt).min(0.45); let w = x * p[7] * if u % 2 == 0 { 1. } else { -1. }; pl[u] = (0.5 - w * 0.5).sqrt() * ug * 1.414; pr[u] = (0.5 + w * 0.5).sqrt() * ug * 1.414 }
        let (ds, dm) = (f0 * 0.5 * dt, f0 * p[11] * dt); let (at, dk, rk) = (dt / p[16], (-dt / (p[17] * 0.3)).exp(), (-dt / (p[19] * 0.25)).exp()); let dr = 1. + p[25] * p[25] * 12.; let dg = 1. / (1. + p[25] * 1.2);
        for i in 0..n {
            if self.stage != Stage::R && self.gate <= i as i64 { self.stage = Stage::R }
            match self.stage { Stage::A => { self.env += at; if self.env >= 1. { self.env = 1.; self.stage = Stage::D } } Stage::D => self.env = p[18] + (self.env - p[18]) * dk, _ => { self.env *= rk; if self.env < 2e-4 { self.on = false; break } } }
            let mo = if fm > 0. { self.pm = wrap(self.pm + dm); fsin(self.pm) * fm * 0.16 } else { 0. };
            let (mut a, mut b) = (0., 0.);
            for u in 0..uni { let ph = &mut self.ph[u]; *ph += da[u]; if *ph >= 1. { *ph -= 1. } let mut s = wave(wa, if mo != 0. { wrap(*ph + mo) } else { *ph }, da[u]);
                if p[4] > 0. { let q = &mut self.pb[u]; *q += db_[u]; if *q >= 1. { *q -= 1. } s += wave(wb, *q, db_[u]) * p[4] } a += s * pl[u]; b += s * pr[u] }
            if p[8] > 0. { self.ps = wrap(self.ps + ds); let s = fsin(self.ps) * p[8]; a += s; b += s } if p[9] > 0. { let s = noise(&mut self.rng) * p[9]; a += s; b += s }
            if p[25] > 0. { a = tanh(a * dr) * dg; b = tanh(b * dr) * dg }
            a = self.f[0].pick(a, &co, ft); b = self.f[1].pick(b, &co, ft); l[i] = a * self.env; r[i] = b * self.env;
        }
    }

    fn sampler(&mut self, l: &mut [f32], r: &mut [f32], p: &[f32; PN], sr: f32) {
        let Some(s) = self.smp.take() else { self.on = false; return }; let len = s.l.len() as f64; let (a, b) = (len * p[2] as f64, (len * p[3] as f64).max(len * p[2] as f64 + 32.)); let rev = p[7] > 0.5; let mode = p[6] as u8;
        let rate = ((self.pitch as f32 + self.bend - 60. + p[0] + p[1] / 100.) / 12.).exp2() as f64 * s.sr as f64 / sr as f64; let step = if rev { -rate } else { rate }; let (at, rk) = (1. / (p[4] * sr), (-1. / (p[5] * 0.25 * sr)).exp()); let lp = p[8] < 19500.; let co = SvfC::new(p[8], 0.05, sr); let edge = 0.003 * sr as f64 * rate;
        for i in 0..l.len() {
            if mode > 0 && self.gate <= i as i64 { self.stage = Stage::R }
            if self.stage == Stage::R { self.env *= rk; if self.env < 1e-4 { self.on = false; break } } else { self.env = (self.env + at).min(1.) }
            let left = if rev { self.pos - a } else { b - self.pos }; if left <= 0. { if mode == 2 { self.pos = if rev { b - 1. } else { a } } else { self.on = false; break } }
            let e = if mode == 2 { 1. } else { (left / edge).min(1.) as f32 }; let (mut x, mut y) = s.read(self.pos); if lp { x = self.f[0].run(x, &co).0; y = self.f[1].run(y, &co).0 }
            l[i] = x * self.env * e; r[i] = y * self.env * e; self.pos += step;
        }
        self.smp = Some(s);
    }

    /// A plucked string: a short burst goes round a delay line that loses its highs a little on every trip.
    fn pluck(&mut self, o: &mut [f32], p: &[f32; PN], sr: f32) {
        let f = mtof(self.pitch as f32 + self.bend + p[0]).clamp(20., 6000.); let len = sr / f; let mask = 8191usize; let damp = 0.08 + 0.9 * p[1]; let co = SvfC::new(1200. + p[1] * 9000., 0.05, sr); let body = SvfC::new(185., 0.55, sr); let body2 = SvfC::new(420., 0.5, sr);
        if self.t == 0 { let n = (len as usize).clamp(8, 8000); self.ks.fill(0.); let hard = SvfC::new(500. + self.vel * p[5] * 11000., 0.05, sr); let mut q = Svf::default(); let pk = ((n as f32 * p[3]) as usize).max(1); let mut hist = [0f32; 1]; for i in 0..n { let x = q.run(noise(&mut self.rng), &hard).0; self.ks[i] = x; hist[0] = x } let copy: f32 = hist[0] * 0.; for i in (pk..n).rev() { self.ks[i] -= self.ks[i - pk] * 0.8 + copy } let pkv = self.ks[..n].iter().fold(0.01f32, |a, x| a.max(x.abs())); for x in &mut self.ks[..n] { *x /= pkv } self.kw = n }
        let ring = if self.gate <= 0 && self.gate != i64::MAX { p[6] } else { p[2] }; let loss = 10f32.powf(-3. / (ring * f)); let d = (len - 0.5 - (1. - damp) / damp.max(0.05) * 0.5).max(2.); let di = d as usize; let fr = d - di as f32; let dr = 1. + p[7] * p[7] * 14.; let mut pk = 0f32;
        for x in o.iter_mut() { let a = self.ks[(self.kw + 8192 - di) & mask]; let b = self.ks[(self.kw + 8192 - di - 1) & mask]; let y = a + (b - a) * fr; self.e2 += (y - self.e2) * damp; if self.e2.abs() < 1e-12 { self.e2 = 0. } self.ks[self.kw & mask] = self.e2 * loss; self.kw = (self.kw + 1) & mask; let bd = self.g[0].run(y, &body).1 * 0.5 + self.g[1].run(y, &body2).1 * 0.35; let v = self.f[0].run(y, &co).0 + bd * p[4]; *x = if p[7] > 0. { tanh(v * dr) / (1. + p[7]) } else { v }; pk = pk.max(y.abs()) }
        if self.t as f32 > sr * 0.05 && pk < 2e-4 { self.on = false }
    }

    /// A singing voice: bright saws through three moving formants, sliding between A, E, I, O and U.
    fn vox(&mut self, l: &mut [f32], r: &mut [f32], p: &[f32; PN], sr: f32) {
        const F: [[f32; 3]; 5] = [[800., 1150., 2900.], [400., 1700., 2600.], [300., 2100., 3100.], [450., 800., 2830.], [325., 700., 2700.]]; const G: [[f32; 3]; 5] = [[1., 0.6, 0.22], [1., 0.45, 0.3], [1., 0.35, 0.3], [1., 0.4, 0.12], [1., 0.25, 0.1]];
        let dt = 1. / sr; let n = l.len(); self.lfo = wrap(self.lfo + 5.3 * n as f32 * dt); let late = (self.t as f32 * dt * 2.).min(1.); let f0 = mtof(self.pitch as f32 + self.bend + p[0] + fsin(self.lfo) * p[6] * 0.6 * late); let vw = (p[1] + p[9] * 4. * (1. - (-(self.t as f32) * dt * 2.5).exp())).clamp(0., 3.999); let (a, k) = (vw as usize, vw.fract());
        let fc: [SvfC; 3] = std::array::from_fn(|i| SvfC::new((F[a][i] + (F[a + 1][i] - F[a][i]) * k) * p[2], 0.93, sr)); let g: [f32; 3] = std::array::from_fn(|i| G[a][i] + (G[a + 1][i] - G[a][i]) * k); let uni = (p[3] as usize).clamp(1, 7); let ug = 0.5 / (uni as f32).sqrt(); let rk = (-dt / (p[8] * 0.25)).exp(); let at = dt / p[7];
        if self.t == 0 { for i in 0..7 { self.ph[i] = wrap(noise(&mut self.rng) + 1.) } } let inc: [f32; 7] = std::array::from_fn(|u| { let x = if uni == 1 { 0. } else { u as f32 / (uni - 1) as f32 * 2. - 1. }; (f0 * (x * p[4] / 1200.).exp2() * dt).min(0.45) });
        for i in 0..n { if self.gate <= i as i64 { self.stage = Stage::R } if self.stage == Stage::R { self.env *= rk; if self.env < 2e-4 { self.on = false; break } } else { self.env = (self.env + at).min(1.) }
            let (mut x, mut y) = (0., 0.); for u in 0..uni { self.ph[u] += inc[u]; if self.ph[u] >= 1. { self.ph[u] -= 1. } let s = wave(2, self.ph[u], inc[u]); if u % 2 == 0 { x += s; y += s * 0.5 } else { y += s; x += s * 0.5 } } let nz = noise(&mut self.rng) * p[5] * 0.7; x = x * ug + nz; y = y * ug + nz;
            let (mut a, mut b) = (0., 0.); for j in 0..3 { a += self.fm[j].run(x, &fc[j]).1 * g[j] * 0.35; b += self.fm[j + 3].run(y, &fc[j]).1 * g[j] * 0.35 } l[i] = a * self.env; r[i] = b * self.env }
    }

    fn drum(&mut self, o: &mut [f32], p: &[f32; PN], sr: f32) {
        let dt = 1. / sr; let k = ((self.pitch as f32 + self.bend - 60. + p[0]) / 12.).exp2(); let (dm, tn) = (p[1], p[2]); let d = |sec: f32| (-dt / sec).exp(); let mut t = self.t as f32 * dt; let rng = &mut self.rng;
        let (d1, d2, dp) = { use Inst::*; match self.inst { Kick => (d(0.11 * dm), d(0.004), d(0.012 + 0.012 * (1. - tn))), Sub => (d(0.42 * dm), 1., d(0.013)), Snare => (d(0.032 * dm), d(0.052 * dm), d(0.01)), Snap => (d(0.02 * dm), 1., 1.), Hat => (d(0.014 * dm), 1., 1.), OpenHat => (d(0.1 * dm), 1., 1.), Ride => (d(0.24 * dm), d(0.02), 1.), Crash => (d(0.4 * dm), d(0.3 * dm), 1.), Rim => (d(0.008 * dm), d(0.006 * dm), 1.), Tom => (d(0.1 * dm), d(0.01), d(0.03)), Conga => (d(0.045 * dm), d(0.004), d(0.008)), Cowbell => (d(0.06 * dm), 1., 1.), Impact => (d(0.4 * dm), d(0.25 * dm), d(0.22)), Zap => (d(0.05 * dm), 1., d(0.035 * dm)), Shaker => (d(0.018 * dm), 1., 1.), _ => (1., 1., 1.) } };
        const M: [f32; 6] = [389., 578., 702., 993., 1026., 1520.]; let sf = |f: f32, q: f32| SvfC::new((f).clamp(20., 20000.), q, sr);
        let dr = 1. + p[3] * p[3] * 20.; let (c1, c2) = { use Inst::*; match self.inst { Kick => (sf(2500., 0.1), sf(100., 0.)), Snare => (sf(700. + tn * 2600., 0.2), sf(100., 0.)), Clap => (sf((850. + tn * 1000.) * k, 0.55), sf(500., 0.)), Snap => (sf((1700. + tn * 1900.) * k, 0.85), sf(100., 0.)), Hat | OpenHat => (sf(6200. + tn * 3500., 0.25), sf(5000., 0.)), Ride => (sf(4500. + tn * 4000., 0.4), sf(3000., 0.)), Crash => (sf(3800. + tn * 3000., 0.1), sf(3000., 0.)), Shaker => (sf((5500. + tn * 4500.) * k, 0.6), sf(3000., 0.)), Conga => (sf(1500., 0.4), sf(100., 0.)), Cowbell => (sf(880. * k, 0.55), sf(100., 0.)), Impact => (sf(400. + tn * 3500., 0.1), sf(100., 0.)), Zap => (sf(1500. + tn * 9000., 0.3), sf(100., 0.)), Rim => (sf(900., 0.2), sf(100., 0.)), _ => (sf(1000., 0.), sf(100., 0.)) } };
        for x in o.iter_mut() {
            let mut osc = |i: usize, f: f32, w: u8| { let inc = (f * dt).min(0.45); let v = wave(w, self.ph[i], inc); self.ph[i] = wrap(self.ph[i] + inc); v };
            use Inst::*;
            let y = match self.inst {
                Kick => { let s = osc(0, 47. * k * (1. + self.pe * (2.5 + tn * 5.)), 0); tanh(s * (1. + tn)) * self.e1 + self.f[0].run(noise(rng), &c1).2 * self.e2 * (0.1 + tn * 0.35) }
                Sub => { let s = osc(0, mtof(self.pitch as f32 + self.bend - 24. + p[0]) * (1. + self.pe * 3.), 0); tanh(s * (1.1 + tn * 4.)) * self.e1 * (1. - tn * 0.2) }
                Snare => (osc(0, 182. * k * (1. + self.pe * 0.6), 1) + 0.7 * osc(1, 331. * k * (1. + self.pe * 0.4), 1)) * 0.5 * self.e1 + self.f[0].run(noise(rng), &c1).2 * self.e2 * (0.5 + tn * 0.3),
                Clap => { let e = if t < 0.011 { (-t / 0.004).exp() } else if t < 0.023 { (-(t - 0.011) / 0.004).exp() } else if t < 0.034 { (-(t - 0.023) / 0.005).exp() } else { (-(t - 0.034) / (0.045 * dm)).exp() }; if t > 0.034 + 0.4 * dm { self.on = false } let v = self.f[0].run(noise(rng), &c1).1; self.f[1].run(v, &c2).2 * e * 1.3 }
                Snap => self.f[0].run(noise(rng), &c1).1 * self.e1 * 1.2,
                Shaker => self.f[0].run(noise(rng), &c1).1 * self.e1 * (t * 60.).min(1.),
                Hat | OpenHat | Ride | Crash => {
                    let mut s = 0.; let kk = k * match self.inst { Ride => 1.3, Crash => 1.12, _ => 1. }; for (i, f) in M.iter().enumerate() { s += osc(i, f * kk, 3) } s = s * 0.22 + noise(rng) * 0.18;
                    match self.inst { Ride => self.f[0].run(s, &c1).1 * self.e1 + self.g[0].run(s, &c2).2 * self.e2 * 0.6, Crash => (self.f[0].run(s, &c1).2 + self.g[0].run(noise(rng), &c2).2 * 0.6) * self.e1, _ => { let v = self.f[0].run(s, &c1).2; self.g[0].run(v, &c2).2 * self.e1 * 1.6 } }
                }
                Rim => osc(0, 1720. * k, 1) * self.e1 + self.f[0].run(osc(1, 830. * k, 3), &c1).2 * self.e2 * 0.4,
                Tom => osc(0, 105. * k * (1. + self.pe * (0.5 + tn)), 0) * self.e1 + noise(rng) * self.e2 * 0.15,
                Conga => osc(0, 212. * k * (1. + self.pe * tn * 0.6), 0) * self.e1 + self.f[0].run(noise(rng), &c1).1 * self.e2 * 0.4,
                Cowbell => { let s = osc(0, 562. * k, 3) + osc(1, 845. * k, 3); self.f[0].run(s, &c1).1 * self.e1 }
                Riser => { let len = 1.0f32.max(self.gate as f32 * dt); let _ = len; let total = t + (self.gate.max(0) as f32) * dt; let q = if self.held { (t / 3.).min(1.) } else { (t / total.max(0.05)).min(1.) }; let c = sf(300. * (4. + tn * 32.).powf(q), 0.7); if self.gate <= 0 { self.fading = true } self.f[0].run(noise(rng), &c).1 * q * q * 1.4 }
                Impact => osc(0, 30. * k * (1. + self.pe * 3.6), 0) * self.e1 + self.f[0].run(noise(rng), &c1).0 * self.e2 * 0.7,
                Zap => self.f[0].run(osc(0, 60. * k + 3400. * k * self.pe * self.pe, 2), &c1).0 * self.e1,
                _ => 0.,
            };
            *x = if p[3] > 0. { tanh(y * dr) / (1. + p[3] * 0.7) } else { y }; self.e1 *= d1; self.e2 *= d2; self.pe *= dp; t += dt;
        }
        if self.e1.max(if self.e2 == 1. { 0. } else { self.e2 }) < 1e-4 { self.on = false }
    }
}
