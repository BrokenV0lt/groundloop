//! Small DSP building blocks and the built-in effects.
use crate::model::*;
pub const CHUNK: usize = 64;
/// The longest plugin delay that gets evened out, in samples.
pub const MAX_LAT: usize = 48000;
pub type Buf = [f32; CHUNK];

/// sin(2*pi*ph) for ph in 0..1, accurate to about 1e-6.
#[inline(always)]
pub fn fsin(ph: f32) -> f32 {
    let mut x = 1. - 2. * ph; if x > 0.5 { x = 1. - x } else if x < -0.5 { x = -1. - x }
    let y = x * x; x * (3.141_592_6 + y * (-5.167_712 + y * (2.550_164 + y * (-0.599_264_5 + y * 0.082_145_9))))
}
#[inline(always)] pub fn wrap(p: f32) -> f32 { p - p.floor() }
#[inline(always)] pub fn tanh(x: f32) -> f32 { let x = x.clamp(-3., 3.); let y = x * x; x * (27. + y) / (27. + 9. * y) }
#[inline(always)] pub fn db(x: f32) -> f32 { 10f32.powf(x * 0.05) }
#[inline(always)] pub fn mtof(m: f32) -> f32 { 440. * ((m - 69.) / 12.).exp2() }
#[inline(always)] pub fn blep(t: f32, dt: f32) -> f32 { if t < dt { let t = t / dt; t + t - t * t - 1. } else if t > 1. - dt { let t = (t - 1.) / dt; t * t + t + t + 1. } else { 0. } }
#[inline(always)] pub fn noise(r: &mut u32) -> f32 { *r ^= *r << 13; *r ^= *r >> 17; *r ^= *r << 5; (*r as i32) as f32 / 2_147_483_648. }

#[inline(always)]
pub fn wave(k: u8, ph: f32, dt: f32) -> f32 {
    match k {
        0 => fsin(ph),
        1 => 1. - 4. * (ph - 0.5).abs(),
        2 => 2. * ph - 1. - blep(ph, dt),
        w => { let pw = if w == 3 { 0.5 } else { 0.22 }; let b = wrap(ph + 1. - pw); (if ph < pw { 1. } else { -1. }) + blep(ph, dt) - blep(b, dt) }
    }
}

/// State variable filter (trapezoidal), stable under fast modulation.
#[derive(Clone, Copy, Default)] pub struct Svf { a: f32, b: f32 }
#[derive(Clone, Copy, Default)] pub struct SvfC { g: f32, k: f32, d: f32 }
impl SvfC { #[inline] pub fn new(f: f32, res: f32, sr: f32) -> Self { let g = (std::f32::consts::PI * (f / sr).clamp(0.0005, 0.48)).tan(); let k = 2. - 1.94 * res.clamp(0., 1.); SvfC { g, k, d: 1. / (1. + g * (g + k)) } } }
impl Svf {
    #[inline(always)] pub fn run(&mut self, x: f32, c: &SvfC) -> (f32, f32, f32) {
        let hp = (x - self.a * (c.g + c.k) - self.b) * c.d; let v1 = c.g * hp; let bp = v1 + self.a; self.a = bp + v1; let v2 = c.g * bp; let lp = v2 + self.b; self.b = lp + v2; (lp, bp, hp)
    }
    #[inline(always)] pub fn pick(&mut self, x: f32, c: &SvfC, t: u8) -> f32 { let (l, b, h) = self.run(x, c); match t { 0 => l, 1 => b * c.k.max(0.3), _ => h } }
}

#[derive(Clone, Copy, Default)] pub struct Bq { b0: f32, b1: f32, b2: f32, a1: f32, a2: f32 }
#[derive(Clone, Copy, Default)] pub struct BqS { z1: f32, z2: f32 }
impl Bq {
    /// kind: 0 low shelf, 1 bell, 2 high shelf, 3 high pass
    pub fn new(kind: u8, f: f32, g: f32, q: f32, sr: f32) -> Self {
        let w = std::f32::consts::TAU * (f / sr).clamp(0.0002, 0.49); let (sn, cs) = w.sin_cos(); let a = 10f32.powf(g / 40.); let al = sn / (2. * q); let r = 2. * a.sqrt() * al;
        let (b0, b1, b2, a0, a1, a2) = match kind {
            0 => (a * ((a + 1.) - (a - 1.) * cs + r), 2. * a * ((a - 1.) - (a + 1.) * cs), a * ((a + 1.) - (a - 1.) * cs - r), (a + 1.) + (a - 1.) * cs + r, -2. * ((a - 1.) + (a + 1.) * cs), (a + 1.) + (a - 1.) * cs - r),
            1 => (1. + al * a, -2. * cs, 1. - al * a, 1. + al / a, -2. * cs, 1. - al / a),
            2 => (a * ((a + 1.) + (a - 1.) * cs + r), -2. * a * ((a - 1.) + (a + 1.) * cs), a * ((a + 1.) + (a - 1.) * cs - r), (a + 1.) - (a - 1.) * cs + r, 2. * ((a - 1.) - (a + 1.) * cs), (a + 1.) - (a - 1.) * cs - r),
            _ => ((1. + cs) / 2., -(1. + cs), (1. + cs) / 2., 1. + al, -2. * cs, 1. - al),
        };
        Bq { b0: b0 / a0, b1: b1 / a0, b2: b2 / a0, a1: a1 / a0, a2: a2 / a0 }
    }
    #[inline(always)] pub fn run(&self, s: &mut BqS, x: f32) -> f32 { let y = self.b0 * x + s.z1; s.z1 = self.b1 * x - self.a1 * y + s.z2; s.z2 = self.b2 * x - self.a2 * y; y }
    /// Gain in dB at a frequency, for drawing the curve.
    pub fn mag(&self, f: f32, sr: f32) -> f32 {
        let w = std::f32::consts::TAU * f / sr; let (s1, c1) = w.sin_cos(); let (s2, c2) = (2. * w).sin_cos();
        let n = (self.b0 + self.b1 * c1 + self.b2 * c2).hypot(self.b1 * s1 + self.b2 * s2); let d = (1. + self.a1 * c1 + self.a2 * c2).hypot(self.a1 * s1 + self.a2 * s2);
        20. * (n / d).max(1e-6).log10()
    }
}
pub fn eq_bands(p: &[f32; FN], sr: f32) -> [Bq; 4] { [Bq::new(0, p[0], p[1], 0.7, sr), Bq::new(1, p[2], p[3], p[4].max(0.1), sr), Bq::new(2, p[5], p[6], 0.7, sr), Bq::new(3, p[7], 0., 0.7, sr)] }

struct Line { b: Vec<f32>, w: usize }
impl Line {
    fn new(n: usize) -> Self { Line { b: vec![0.; n.next_power_of_two()], w: 0 } }
    #[inline(always)] fn push(&mut self, x: f32) { self.w = (self.w + 1) & (self.b.len() - 1); self.b[self.w] = x }
    #[inline(always)] fn at(&self, d: usize) -> f32 { self.b[(self.w + self.b.len() - d) & (self.b.len() - 1)] }
    #[inline(always)] fn frac(&self, d: f32) -> f32 { let i = d as usize; let f = d - i as f32; self.at(i) * (1. - f) + self.at(i + 1) * f }
}

pub struct FxCtx<'a> { pub sr: f32, pub sps: f32, pub playing: bool, pub pos: f64, pub levels: &'a [f32; INSERTS] }

enum St {
    Eq { s: [[BqS; 2]; 4], last: [f32; FN], c: [Bq; 4] },
    Comp { env: f32 }, Dist { f: [Svf; 2], hold: [f32; 2], n: f32 }, Filt { f: [Svf; 2], ph: f32, cut: f32 },
    Delay { l: Line, r: Line, t: f32, f: [f32; 2] },
    Rev { pre: Line, ap: [Line; 4], d: [Line; 8], lp: [f32; 8], hp: [f32; 2] },
    Cho { l: Line, r: Line, ph: f32 }, Lim { l: Line, r: Line, g: f32 }, Pump { ph: f32, g: f32 }, Stereo { lp: f32 },
    Plug(Option<Box<crate::vst::PluginRt>>),
    Phaser { z: [[f32; 6]; 2], fb: [f32; 2], ph: f32 }, Flanger { l: Line, r: Line, ph: f32 }, Trem { ph: f32, g: [f32; 2] }, Gate { env: f32, hold: f32, g: f32 }, Multi { f: [[Svf; 4]; 2], env: [f32; 3] },
    Tape { l: Line, r: Line, ph: [f32; 2], lp: [Svf; 2], rng: u32, drift: f32, pop: f32 }, Stutter { ph: f32, g: f32 }, Ring { ph: f32, lfo: f32 }, Trans { fast: f32, slow: f32, body: f32, g: f32 }, Exc { hp: [Svf; 2], lp: [Svf; 2] },
}
pub struct FxRt { pub id: Id, st: St, silent: f32, mix: f32, dry: Option<(Line, Line, usize)> }
/// How many samples late the limiter's output is, because it looks ahead.
pub fn lim_lat(sr: f32) -> usize { (0.0015 * sr) as usize }
const RL: [usize; 8] = [1433, 1601, 1867, 2053, 2251, 2399, 2617, 2797];

impl FxRt {
    pub fn new(id: Id, kind: FxKind, sr: f32, plug: Option<Box<crate::vst::PluginRt>>) -> Self {
        let n = |s: f32| Line::new((s * sr) as usize + 8);
        let st = match kind {
            FxKind::Eq => St::Eq { s: Default::default(), last: [f32::NAN; FN], c: Default::default() }, FxKind::Compressor => St::Comp { env: 0. },
            FxKind::Distortion => St::Dist { f: Default::default(), hold: [0.; 2], n: 0. }, FxKind::Filter => St::Filt { f: Default::default(), ph: 0., cut: 0. },
            FxKind::Delay => St::Delay { l: n(6.1), r: n(6.1), t: 0., f: [0.; 2] },
            FxKind::Reverb => St::Rev { pre: n(0.2), ap: [n(0.02), n(0.02), n(0.02), n(0.02)], d: std::array::from_fn(|_| n(0.15)), lp: [0.; 8], hp: [0.; 2] },
            FxKind::Chorus => St::Cho { l: n(0.06), r: n(0.06), ph: 0. }, FxKind::Limiter => St::Lim { l: n(0.01), r: n(0.01), g: 1. },
            FxKind::Pump => St::Pump { ph: 0., g: 1. }, FxKind::Stereo => St::Stereo { lp: 0. }, FxKind::Plugin => St::Plug(plug),
            FxKind::Phaser => St::Phaser { z: [[0.; 6]; 2], fb: [0.; 2], ph: 0. }, FxKind::Flanger => St::Flanger { l: n(0.03), r: n(0.03), ph: 0. }, FxKind::Tremolo => St::Trem { ph: 0., g: [1.; 2] }, FxKind::Gate => St::Gate { env: 0., hold: 0., g: 0. }, FxKind::Multiband => St::Multi { f: Default::default(), env: [0.; 3] },
            FxKind::Tape => St::Tape { l: n(0.04), r: n(0.04), ph: [0.; 2], lp: Default::default(), rng: 991, drift: 0., pop: 0. }, FxKind::Stutter => St::Stutter { ph: 0., g: 1. }, FxKind::Ring => St::Ring { ph: 0., lfo: 0. }, FxKind::Transient => St::Trans { fast: 0., slow: 0., body: 0., g: 1. }, FxKind::Exciter => St::Exc { hp: Default::default(), lp: Default::default() },
        };
        // The untouched signal waits as long as the effect does, so mixing the two doesn't sound hollow.
        let lat = match &st { St::Lim { .. } => lim_lat(sr), St::Plug(Some(p)) => p.latency().min(MAX_LAT), _ => 0 };
        FxRt { id, st, silent: 0., mix: -1., dry: (lat > 0).then(|| (Line::new(lat + 8), Line::new(lat + 8), lat)) }
    }
    /// Moves a knob, if this effect is a plugin.
    pub fn set_param(&mut self, id: u32, v: f64) { if let St::Plug(Some(p)) = &mut self.st { p.set_param(id, v) } }
    /// Processes one chunk in place. Effects rest once both input and tail are silent.
    pub fn run(&mut self, l: &mut [f32], r: &mut [f32], fx: &Fx, p: &[f32; FN], mix: f32, c: &FxCtx, rest: bool) {
        let n = l.len(); let sr = c.sr;
        let loud = l.iter().chain(r.iter()).any(|x| x.abs() > 2e-5);
        if loud { self.silent = 0. } else if rest && self.silent > 6.5 && fx.kind != FxKind::Plugin { return }
        let (mut dl, mut dr) = ([0f32; CHUNK], [0f32; CHUNK]); dl[..n].copy_from_slice(l); dr[..n].copy_from_slice(r); if let Some((a, b, d)) = &mut self.dry { for i in 0..n { a.push(dl[i]); b.push(dr[i]); dl[i] = a.at(*d); dr[i] = b.at(*d) } }
        match &mut self.st {
            St::Eq { s, last, c } => {
                if last != p { *last = *p; *c = eq_bands(p, sr) }
                for (b, s) in c.iter().zip(s.iter_mut()).filter({ let mut i = 0; move |_| { i += 1; match i { 1 => p[1] != 0., 2 => p[3] != 0., 3 => p[6] != 0., _ => p[7] > 10.5 } } }) { for i in 0..n { l[i] = b.run(&mut s[0], l[i]); r[i] = b.run(&mut s[1], r[i]) } }
            }
            St::Comp { env } => {
                let (a, re) = ((-1. / (p[2] * 0.001 * sr)).exp(), (-1. / (p[3] * 0.001 * sr)).exp()); let src = p[5] as usize; let key = if src > 0 { Some(c.levels[src.min(INSERTS - 1)]) } else { None }; let mk = db(p[4]); let slope = 1. - 1. / p[1];
                for i in 0..n { let x = key.unwrap_or(l[i].abs().max(r[i].abs())); let k = if x > *env { a } else { re }; *env = x + (*env - x) * k; let over = 20. * (*env + 1e-7).log10() - p[0]; let g = if over > 0. { db(-over * slope) } else { 1. } * mk; l[i] *= g; r[i] *= g }
            }
            St::Dist { f, hold, n: cnt } => {
                let dr = 1. + p[0] * p[0] * 40.; let ty = p[2] as u8; let out = 1. / (1. + p[0] * 1.6); let co = SvfC::new(p[1], 0.3, sr); let (bits, step) = ((2f32).powf(12. - p[0] * 9.), 1. + p[0] * 20.);
                let sh = |x: f32| match ty { 0 => tanh(x * dr) * out, 1 => (x * dr).clamp(-0.8, 0.8) * out, _ => fsin(wrap(x * dr * 0.2)) * out };
                for i in 0..n {
                    if ty == 3 { *cnt += 1.; if *cnt >= step { *cnt -= step; hold[0] = (l[i] * bits).round() / bits; hold[1] = (r[i] * bits).round() / bits } l[i] = hold[0]; r[i] = hold[1] } else { l[i] = sh(l[i]); r[i] = sh(r[i]) }
                    l[i] = f[0].run(l[i], &co).0; r[i] = f[1].run(r[i], &co).0;
                }
            }
            St::Filt { f, ph, cut } => {
                *ph = wrap(*ph + p[3] / sr * n as f32); let tgt = p[0] * (fsin(*ph) * p[4] * 4.).exp2(); if *cut == 0. { *cut = tgt } *cut += (tgt - *cut) * 0.35;
                let co = SvfC::new(*cut, p[1] * 0.97, sr); let t = p[2] as u8; for i in 0..n { l[i] = f[0].pick(l[i], &co, t); r[i] = f[1].pick(r[i], &co, t) }
            }
            St::Delay { l: a, r: b, t, f } => {
                let want = (p[0] * c.sps).clamp(16., a.b.len() as f32 - 4.); if *t == 0. { *t = want } let k = 1. - (-std::f32::consts::TAU * p[2] / sr).exp(); let pp = p[3] > 0.5;
                for i in 0..n { *t += (want - *t) * 0.0004; let (x, y) = (a.frac(*t), b.frac(*t)); f[0] += (x - f[0]) * k; f[1] += (y - f[1]) * k;
                    if pp { a.push((l[i] + r[i]) * 0.5 + f[1] * p[1]); b.push(f[0] * p[1].max(0.02)) } else { a.push(l[i] + f[0] * p[1]); b.push(r[i] + f[1] * p[1]) } l[i] = f[0]; r[i] = f[1] }
            }
            St::Rev { pre, ap, d, lp, hp } => {
                let sc = p[0] * sr / 48000. * 1.4; let pd = (p[3] * 0.001 * sr) as usize + 1; let da = 1. - p[2] * 0.75; let hk = 1. - (-std::f32::consts::TAU * p[4] / sr).exp();
                let len: [usize; 8] = std::array::from_fn(|i| ((RL[i] as f32 * sc) as usize).clamp(32, d[i].b.len() - 2)); let g: [f32; 8] = std::array::from_fn(|i| 10f32.powf(-3. * len[i] as f32 / (p[1] * sr)));
                let al = [(0.0047 * sr) as usize, (0.0113 * sr) as usize, (0.0053 * sr) as usize, (0.0107 * sr) as usize];
                for i in 0..n {
                    pre.push((l[i] + r[i]) * 0.5); let x = pre.at(pd); let (mut a, mut b) = (x, x);
                    for (j, q) in ap.iter_mut().enumerate() { let v = if j < 2 { &mut a } else { &mut b }; let o = q.at(al[j]); let w = *v - 0.62 * o; q.push(w); *v = o + 0.62 * w }
                    let mut o: [f32; 8] = [0.; 8]; for j in 0..8 { let y = d[j].at(len[j]); lp[j] += (y - lp[j]) * da; o[j] = lp[j] * g[j] }
                    let (ol, or) = (o[0] + o[2] - o[4] + o[6], o[1] - o[3] + o[5] + o[7]);
                    let mut h = 1; while h < 8 { let mut j = 0; while j < 8 { for k in j..j + h { let (x, y) = (o[k], o[k + h]); o[k] = x + y; o[k + h] = x - y } j += h * 2 } h *= 2 }
                    for j in 0..8 { d[j].push(o[j] * 0.353_553_4 + if j & 1 == 0 { a } else { b } * 0.5) }
                    hp[0] += (ol - hp[0]) * hk; hp[1] += (or - hp[1]) * hk; l[i] = ol - hp[0]; r[i] = or - hp[1];
                }
            }
            St::Cho { l: a, r: b, ph } => { let dp = p[1] * 0.006 * sr; let base = 0.011 * sr; for i in 0..n { *ph = wrap(*ph + p[0] / sr); a.push(l[i]); b.push(r[i]); l[i] = a.frac(base + dp * fsin(*ph)); r[i] = b.frac(base + dp * fsin(wrap(*ph + 0.25))) } }
            St::Lim { l: a, r: b, g } => {
                let (gi, ce) = (db(p[0]), db(p[1])); let la = lim_lat(sr); let at = 1. - (-5. / la as f32).exp(); let re = 1. - (-1. / (p[2] * 0.001 * sr)).exp();
                for i in 0..n { let (x, y) = (l[i] * gi, r[i] * gi); let pk = x.abs().max(y.abs()); let want = if pk > ce { ce / pk } else { 1. }; *g += (want - *g) * if want < *g { at } else { re }; a.push(x); b.push(y); l[i] = (a.at(la) * *g).clamp(-ce, ce); r[i] = (b.at(la) * *g).clamp(-ce, ce) }
            }
            St::Pump { ph, g } => {
                let inc = 1. / (p[1] * c.sps); if c.playing { *ph = ((c.pos / p[1] as f64).fract()) as f32 }
                for i in 0..n { let e = 1. - p[0] * (1. - ph.powf(0.4 + p[2] * 2.2)); let want = if c.playing { e } else { 1. }; *g += (want - *g) * 0.02; l[i] *= *g; r[i] *= *g; *ph = wrap(*ph + inc) }
            }
            St::Stereo { lp } => { let k = 1. - (-std::f32::consts::TAU * p[1] / sr).exp(); for i in 0..n { let (m, s) = ((l[i] + r[i]) * 0.5, (l[i] - r[i]) * 0.5); *lp += (s - *lp) * k; let s = (if p[1] > 21. { s - *lp } else { s }) * p[0]; l[i] = m + s; r[i] = m - s } }
            St::Phaser { z, fb, ph } => for i in 0..n {
                *ph = wrap(*ph + p[0] / sr); for (c, x) in [&mut l[i], &mut r[i]].into_iter().enumerate() { let m = fsin(wrap(*ph + c as f32 * 0.25)) * p[1]; let t = (std::f32::consts::PI * (p[3] * (m * 1.8).exp2()).min(sr * 0.45) / sr).tan(); let a = (t - 1.) / (t + 1.); let mut v = *x + fb[c] * p[2]; for q in z[c].iter_mut() { let y = a * v + *q; *q = v - a * y; v = y } fb[c] = tanh(v); *x = v } }
            St::Flanger { l: a, r: b, ph } => for i in 0..n { *ph = wrap(*ph + p[0] / sr); let base = p[3] * 0.001 * sr; let d = |o: f32| base + p[1] * 0.004 * sr * (0.5 + 0.5 * fsin(wrap(*ph + o))) + 1.; let (x, y) = (a.frac(d(0.)), b.frac(d(0.25))); a.push(l[i] + tanh(x * p[2])); b.push(r[i] + tanh(y * p[2])); l[i] = x; r[i] = y },
            St::Trem { ph, g } => {
                let inc = 1. / (p[0] * c.sps); if c.playing { *ph = ((c.pos / p[0] as f64).fract()) as f32 }
                for i in 0..n { *ph = wrap(*ph + inc); let w = match p[2] as u8 { 0 => 0.5 + 0.5 * fsin(wrap(*ph + 0.25)), 1 => if *ph < 0.5 { 1. } else { 0. }, _ => 1. - *ph }; let t = if p[3] > 0.5 { let q = (w * 2. - 1.) * p[1]; [(1. - q).min(1.), (1. + q).min(1.)] } else { [1. - p[1] * (1. - w); 2] }; for k in 0..2 { g[k] += (t[k] - g[k]) * 0.012 } l[i] *= g[0]; r[i] *= g[1] }
            }
            St::Gate { env, hold, g } => { let th = db(p[0]); let (a, re) = (1. - (-1. / (p[1] * 0.001 * sr)).exp(), 1. - (-1. / (p[3] * 0.001 * sr)).exp()); let k = (-1. / (0.01 * sr)).exp(); for i in 0..n { let x = l[i].abs().max(r[i].abs()); *env = x.max(*env * k); if *env > th { *hold = p[2] * 0.001 * sr } else { *hold -= 1. } let open = *hold > 0.; *g += (if open { 1. } else { 0. } - *g) * if open { a } else { re }; l[i] *= *g; r[i] *= *g } }
            St::Multi { f, env } => {
                let (c1, c2) = (SvfC::new(p[4], 0.3, sr), SvfC::new(p[5], 0.3, sr)); let gn = [db(p[1]), db(p[2]), db(p[3])]; let at = 1. - (-1. / (0.004 * sr)).exp(); let re = 1. - (-1. / (0.12 * sr)).exp();
                for i in 0..n { let mut b = [[0f32; 2]; 3]; for (k, x) in [l[i], r[i]].into_iter().enumerate() { let q = f[k][0].run(x, &c1); let lo = q.0; let rest = x - lo; let q = f[k][1].run(rest, &c2); let hi = rest - q.0; b[0][k] = lo; b[1][k] = q.0; b[2][k] = hi }
                    let (mut a, mut z) = (0., 0.); for j in 0..3 { let x = b[j][0].abs().max(b[j][1].abs()); env[j] += (x - env[j]) * if x > env[j] { at } else { re }; let lv = 20. * (env[j] + 1e-5).log10(); let want = if lv > -24. { (-24. - lv) * 0.7 } else if lv > -60. { (-24. - lv) * 0.35 } else { 0. }; let g = db((want * p[0]).clamp(-24., 14.) + p[0] * 4.) * gn[j]; a += b[j][0] * g; z += b[j][1] * g } l[i] = a; r[i] = z }
            }
            St::Tape { l: a, r: b, ph, lp, rng, drift, pop } => {
                let co = SvfC::new(16000. * (0.14f32).powf(p[1]), 0.15, sr); let dr = 1. + p[4] * 3.; let base = 0.012 * sr;
                for i in 0..n { ph[0] = wrap(ph[0] + 0.7 / sr); ph[1] = wrap(ph[1] + 6.3 / sr); *drift += (noise(rng) - *drift) * 0.00002 * 48000. / sr; let d = base + p[0] * sr * (0.0022 * fsin(ph[0]) + 0.00012 * fsin(ph[1]) + 0.05 * *drift).clamp(-0.009, 0.009); a.push(l[i]); b.push(r[i]);
                    let nz = noise(rng); if noise(rng) > 1. - 0.00007 * p[3] * 48000. / sr { *pop = nz } *pop *= 0.93; let h = nz * p[2] * p[2] * 0.03 + *pop * p[3] * 0.5; l[i] = lp[0].run(tanh((a.frac(d) + h) * dr) / (1. + p[4] * 1.4), &co).0; r[i] = lp[1].run(tanh((b.frac(d + 3.) + h * 0.9) * dr) / (1. + p[4] * 1.4), &co).0 }
            }
            St::Stutter { ph, g } => {
                const P: [(f32, [u8; 16]); 8] = [(1., [1, 0, 1, 0, 1, 0, 1, 0, 1, 0, 1, 0, 1, 0, 1, 0]), (1., [0, 0, 1, 0, 0, 0, 1, 0, 0, 0, 1, 0, 0, 0, 1, 0]), (1., [1, 0, 1, 1, 1, 0, 1, 1, 1, 0, 1, 1, 1, 0, 1, 1]), (1.333_333, [1; 16]), (1., [1, 0, 1, 1, 0, 1, 1, 0, 1, 0, 1, 1, 0, 1, 1, 0]), (1., [1, 1, 0, 1, 0, 0, 1, 0, 1, 0, 0, 1, 0, 1, 0, 0]), (1., [1, 1, 1, 1, 0, 0, 0, 0, 1, 1, 1, 1, 0, 0, 0, 0]), (0.5, [1; 16])];
                let (st, pt) = P[(p[0] as usize).min(7)]; if c.playing { *ph = ((c.pos / st as f64) % 16.) as f32 } let inc = 1. / (st * c.sps); let k = 1. - (-1. / ((0.0008 + p[2] * 0.02) * sr)).exp();
                for i in 0..n { let j = *ph as usize & 15; let on = pt[j] == 1 && (ph.fract() < p[1] || pt[(j + 1) & 15] == 1 && p[0] as u8 == 6); let t = if !c.playing || on { 1. } else { 1. - p[3] }; *g += (t - *g) * k; l[i] *= *g; r[i] *= *g; *ph += inc; if *ph >= 16. { *ph -= 16. } }
            }
            St::Ring { ph, lfo } => for i in 0..n { *lfo = wrap(*lfo + p[2] / sr); *ph = wrap(*ph + p[0] * (fsin(*lfo) * p[1]).exp2() / sr); let m = fsin(*ph); l[i] *= m; r[i] *= m },
            St::Trans { fast, slow, body, g } => { let k = |ms: f32| 1. - (-1. / (ms * 0.001 * sr)).exp(); let (fa, sa, fr, br) = (k(0.6), k(18.), k(45.), k(260.)); let gn = db(p[2]); for i in 0..n { let x = l[i].abs().max(r[i].abs()) + 1e-6; *fast += (x - *fast) * if x > *fast { fa } else { fr }; *slow += (x - *slow) * if x > *slow { sa } else { fr }; *body += (x - *body) * if x > *body { fa } else { br }; let hit = (*fast / *slow).max(1.).log2().min(3.); let tail = (*body / *fast).max(1.).log2().min(3.); let w = db((hit * p[0] * 6. + tail * p[1] * 5.).clamp(-24., 15.)) * gn; *g += (w - *g) * 0.08; l[i] *= *g; r[i] *= *g } }
            St::Exc { hp, lp } => { let (c1, c2) = (SvfC::new(p[0], 0.2, sr), SvfC::new(110., 0.2, sr)); for i in 0..n { for (k, x) in [&mut l[i], &mut r[i]].into_iter().enumerate() { let h = hp[k].run(*x, &c1).2; let b = lp[k].run(*x, &c2).0; let e = tanh(h * 5.); *x += (e * e.abs() * 0.4 + e * 0.35) * p[1] * 0.6 + tanh(b * 3.) * p[2] * 0.5 } } }
            St::Plug(pl) => if let Some(pl) = pl { pl.process(l, r, &[], c) },
        }
        if self.mix < 0. { self.mix = mix } let m0 = self.mix; let dm = (mix - m0) / n as f32; self.mix = mix;
        if m0 < 1. || mix < 1. { for i in 0..n { let m = m0 + dm * i as f32; l[i] = dl[i] + (l[i] - dl[i]) * m; r[i] = dr[i] + (r[i] - dr[i]) * m } }
        if !loud { if l.iter().chain(r.iter()).all(|x| x.abs() < 2e-5) { self.silent += n as f32 / sr } else { self.silent = 0. } }
        if !l.iter().chain(r.iter()).all(|x| x.is_finite()) { l.fill(0.); r.fill(0.); *self = FxRt { id: self.id, st: std::mem::replace(&mut self.st, St::Comp { env: 0. }), silent: 0., mix, dry: self.dry.take() }; self.clear() }
    }
    fn clear(&mut self) { match &mut self.st { St::Eq { s, .. } => *s = Default::default(), St::Comp { env } => *env = 0., St::Dist { f, .. } | St::Filt { f, .. } => *f = Default::default(), St::Delay { l, r, f, .. } => { l.b.fill(0.); r.b.fill(0.); *f = [0.; 2] } St::Rev { pre, ap, d, lp, hp } => { pre.b.fill(0.); ap.iter_mut().chain(d.iter_mut()).for_each(|x| x.b.fill(0.)); *lp = [0.; 8]; *hp = [0.; 2] } St::Cho { l, r, .. } | St::Lim { l, r, .. } => { l.b.fill(0.); r.b.fill(0.) } St::Stereo { lp } => *lp = 0., St::Phaser { z, fb, .. } => { *z = [[0.; 6]; 2]; *fb = [0.; 2] } St::Flanger { l, r, .. } | St::Tape { l, r, .. } => { l.b.fill(0.); r.b.fill(0.) } St::Multi { f, env } => { *f = Default::default(); *env = [0.; 3] } St::Exc { hp, lp } => { *hp = Default::default(); *lp = Default::default() } St::Gate { env, .. } => *env = 0., St::Trans { fast, slow, body, g } => { *fast = 0.; *slow = 0.; *body = 0.; *g = 1. } _ => {} } }
}
