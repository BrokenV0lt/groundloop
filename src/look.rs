//! Everything about how the app looks: themes, modes, wallpaper choices and the palette worked out from them.
use crate::icon;
use serde::{Deserialize, Serialize};

pub const PRESETS: [(&str, u32, u32); 18] = [("Voltage", 0xff2a4d, 0xff8a1f), ("Ice", 0x2f9bff, 0x9fe4ff), ("Toxic", 0x3fae1e, 0xd4ff4a), ("Ultraviolet", 0x8a5cff, 0xff7ac8), ("Sakura", 0xe8508a, 0xffc2d8), ("Blaze", 0xe0561a, 0xffd23f), ("Lagoon", 0x0f9f94, 0x7ff0d8), ("Stealth", 0x6b7386, 0xe6e9f2), ("Ground wire", 0x1f9d4d, 0xffd60a), ("Copper", 0xc06a2e, 0xffc48a), ("Overload", 0xff3d00, 0x00d5ff), ("Synthwave", 0xe0218a, 0x24d6f0), ("Midnight", 0x3f5bff, 0xb49bff), ("Mint", 0x12a874, 0xb7ffd8), ("Cherry", 0xc9184a, 0xffb3c1), ("Gold", 0xb8860b, 0xffe38a), ("Bubblegum", 0xd14fd8, 0x7fe3ff), ("Slate", 0x4a7a9c, 0xf2b872)];
pub const MODES: [&str; 4] = ["Dark", "Light", "Tinted dark", "Tinted light"];
/// The 24 built-in sound colors. The first eight match older projects.
pub const COLORS: [u32; 24] = [0xff2a4d, 0xff8a1f, 0xffd23f, 0x5fe3a1, 0x4db8ff, 0x9d8cff, 0xff7ac8, 0xe6e6ee, 0xc9184a, 0xff6f61, 0xc8733a, 0xffb86b, 0xc6e03a, 0x58c322, 0x1f9d6b, 0x2fd6c3, 0x18b5d8, 0x3f6bff, 0x6a4dff, 0xb44dff, 0xe03ad0, 0xffb3d1, 0x9aa3b8, 0x9c7b62];

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)] #[serde(default)]
pub struct Saved { pub name: String, pub mode: u8, pub colors: [Option<u32>; 5] }
impl Default for Saved { fn default() -> Self { Saved { name: "My theme".into(), mode: 0, colors: [None; 5] } } }

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)] #[serde(default)]
pub struct Look {
    pub mode: u8, pub follow: bool,
    /// Custom main, highlight, background, panel and text colors.
    pub colors: [Option<u32>; 5], pub saved: Vec<Saved>, pub mine: Vec<u32>,
    pub wall: String, pub fit: u8, pub dim: f32, pub blur: f32, pub see: f32,
    pub corners: u8, pub steps: u8, pub clips: u8, pub icon: icon::Look, pub icon_match: bool,
}
impl Default for Look { fn default() -> Self { Look { mode: 0, follow: false, colors: [None; 5], saved: vec![], mine: vec![], wall: String::new(), fit: 0, dim: 0.3, blur: 0., see: 0.35, corners: 1, steps: 0, clips: 0, icon: icon::PRESETS[0].1, icon_match: false } } }
impl Look {
    /// The app icon, in the app's own colors if that's switched on.
    pub fn icon_with(&self, p: &Pal) -> icon::Look { if self.icon_match { icon::Look { loop_: p.a, bolt: p.b, back: p.p1, edge: p.p4, shape: self.icon.shape } } else { self.icon } }
    pub fn tidy(&mut self) { let f = |x: f32, d: f32, hi: f32| if x.is_finite() { x.clamp(0., hi) } else { d }; self.mode %= 4; self.fit = self.fit.min(3); self.dim = f(self.dim, 0.3, 0.8); self.blur = f(self.blur, 0., 1.); self.see = f(self.see, 0.35, 0.8); self.corners = self.corners.min(2); self.steps = self.steps.min(2); self.clips = self.clips.min(2); self.icon.shape = self.icon.shape.min(2); self.saved.truncate(40); self.mine.truncate(16); for c in self.colors.iter_mut().chain(self.saved.iter_mut().flat_map(|s| s.colors.iter_mut())).flatten() { *c &= 0xff_ffff } for s in &mut self.saved { s.mode %= 4; s.name = s.name.chars().take(30).collect() } }
}

pub fn rgb(c: u32) -> [f32; 3] { [(c >> 16 & 255) as f32 / 255., (c >> 8 & 255) as f32 / 255., (c & 255) as f32 / 255.] }
pub fn hex(c: [f32; 3]) -> u32 { let q = |x: f32| (x.clamp(0., 1.) * 255.).round() as u32; q(c[0]) << 16 | q(c[1]) << 8 | q(c[2]) }
pub fn mix(a: u32, b: u32, t: f32) -> u32 { let (a, b) = (rgb(a), rgb(b)); hex(std::array::from_fn(|i| a[i] + (b[i] - a[i]) * t)) }
pub fn hsl(h: f32, s: f32, l: f32) -> u32 { let a = s * l.min(1. - l); let f = |n: f32| { let k = (n + h * 12.) % 12.; l - a * (k - 3.).min(9. - k).clamp(-1., 1.) }; hex([f(0.), f(8.), f(4.)]) }
/// Hue, saturation and lightness, each 0 to 1.
pub fn to_hsl(c: u32) -> (f32, f32, f32) { let [r, g, b] = rgb(c); let (hi, lo) = (r.max(g).max(b), r.min(g).min(b)); let (l, d) = ((hi + lo) / 2., hi - lo); if d < 1e-4 { return (0., 0., l) } let h = if hi == r { ((g - b) / d).rem_euclid(6.) } else if hi == g { (b - r) / d + 2. } else { (r - g) / d + 4. } / 6.; (h, d / (1. - (2. * l - 1.).abs()).max(1e-4), l) }
pub fn lum(c: u32) -> f32 { let f = |x: f32| if x <= 0.04045 { x / 12.92 } else { ((x + 0.055) / 1.055).powf(2.4) }; let [r, g, b] = rgb(c); 0.2126 * f(r) + 0.7152 * f(g) + 0.0722 * f(b) }
pub fn contrast(a: u32, b: u32) -> f32 { let (x, y) = (lum(a), lum(b)); (x.max(y) + 0.05) / (x.min(y) + 0.05) }
/// Near-black or white, whichever reads better on `c`.
pub fn over(c: u32) -> u32 { if contrast(c, 0xffffff) * 1.6 >= contrast(c, 0x0b0c10) { 0xffffff } else { 0x0b0c10 } }

/// Every color the interface draws with.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pal { pub a: u32, pub b: u32, pub bg: u32, pub p1: u32, pub p2: u32, pub p3: u32, pub p4: u32, pub ink: u32, pub dim: u32, pub card: u32, pub step: u32, pub grid: u32, pub lit: u32, pub line: u32, pub light: bool }
pub fn palette(l: &Look, preset: usize, windows_dark: Option<bool>) -> Pal {
    let (_, a0, b0) = PRESETS[preset.min(PRESETS.len() - 1)]; let (mut a, mut b) = (l.colors[0].unwrap_or(a0), l.colors[1].unwrap_or(b0));
    let mode = if l.follow { let t = l.mode & 2; t + if windows_dark == Some(false) { 1 } else { 0 } } else { l.mode }; let (h, s, _) = to_hsl(a); let k = s.min(1.) * 0.9 + 0.1;
    let mut p = match mode {
        0 => Pal { a, b, bg: 0x07080b, p1: 0x101218, p2: 0x1b1e28, p3: 0x262a36, p4: 0x343a4a, ink: 0xf2f2f2, dim: 0xa3a8b8, card: 0x171a23, step: 0x252936, grid: 0x12141c, lit: 0x1b1f2a, line: 0x181a24, light: false },
        1 => Pal { a, b, bg: 0xe6e9f0, p1: 0xf8f9fc, p2: 0xe9ecf3, p3: 0xdbdfe9, p4: 0xc3c9d7, ink: 0x14161d, dim: 0x555b6c, card: 0xf1f3f8, step: 0xdce0ea, grid: 0xf3f5fa, lit: 0xffffff, line: 0xe6e9f1, light: true },
        2 => { let c = |s: f32, l: f32| hsl(h, s * k, l); Pal { a, b, bg: c(0.45, 0.045), p1: c(0.38, 0.08), p2: c(0.32, 0.13), p3: c(0.29, 0.18), p4: c(0.26, 0.26), ink: 0xf5f3f5, dim: c(0.2, 0.72), card: c(0.34, 0.11), step: c(0.29, 0.18), grid: c(0.38, 0.09), lit: c(0.32, 0.13), line: c(0.32, 0.115), light: false } }
        _ => { let c = |s: f32, l: f32| hsl(h, s * k, l); Pal { a, b, bg: c(0.55, 0.9), p1: c(0.65, 0.975), p2: c(0.5, 0.93), p3: c(0.44, 0.875), p4: c(0.36, 0.79), ink: c(0.35, 0.09), dim: c(0.2, 0.34), card: c(0.6, 0.955), step: c(0.44, 0.88), grid: c(0.6, 0.96), lit: 0xffffff, line: c(0.5, 0.92), light: true } }
    };
    if l.colors[2].is_some() || l.colors[3].is_some() || l.colors[4].is_some() {
        let bg = l.colors[2].unwrap_or(p.bg); let mut p1 = l.colors[3].unwrap_or(if l.colors[2].is_some() { mix(bg, over(bg), 0.045) } else { p.p1 }); let both = |c: u32, p1: u32| contrast(c, p1).min(contrast(c, bg)); let want = p1; for i in 1..=20 { if both(0xf5f5f7, p1).max(both(0x111318, p1)) >= 4.5 { break } p1 = mix(want, bg, i as f32 / 20.) } let mut ink = l.colors[4].unwrap_or(p.ink); if contrast(ink, p1).min(contrast(ink, bg)) < 4.5 { let (w, d) = (0xf5f5f7, 0x111318); ink = if both(w, p1) > both(d, p1) { w } else { d } }
        let m = |t: f32| mix(p1, ink, t); let mut dim = m(0.62); if contrast(dim, p1) < 4.5 { dim = m(0.8) } p = Pal { bg, p1, p2: m(0.06), p3: m(0.11), p4: m(0.2), ink, dim, card: m(0.03), step: m(0.105), grid: mix(bg, p1, 0.9), lit: m(0.05), line: m(0.035), light: lum(p1) > 0.35, ..p };
    }
    // Accents must stand out from the panels they sit on.
    for (c, want) in [(&mut a, 2.6), (&mut b, 1.9)] { let (h, s, mut l) = to_hsl(*c); let d = if p.light { -0.02 } else { 0.02 }; let mut n = 0; while contrast(*c, p.p1) < if p.light { want } else { 2.2 } && n < 45 { l = (l + d).clamp(0.08, 0.95); *c = hsl(h, s, l); n += 1 } } p.a = a; p.b = b; p
}
/// Picks a main color, a highlight and a mode that suit a picture.
pub fn from_picture(px: &[u8]) -> (u32, u32, bool) {
    let mut bins = [(0f32, [0f32; 3]); 24]; let (mut light, mut n) = (0., 0.); for c in px.chunks_exact(4) { let v = [c[0] as f32 / 255., c[1] as f32 / 255., c[2] as f32 / 255.]; let (h, s, l) = to_hsl(hex(v)); light += l; n += 1.; let w = s * s * (1. - (2. * l - 1.).abs()) + 1e-5; let b = &mut bins[(h * 24.) as usize % 24]; b.0 += w; for i in 0..3 { b.1[i] += v[i] * w } }
    let pick = |skip: Option<usize>| (0..24).filter(|i| skip.is_none_or(|s| { let d = (*i as i32 - s as i32).unsigned_abs() as usize; d.min(24 - d) >= 3 })).max_by(|a, b| bins[*a].0.total_cmp(&bins[*b].0)).unwrap(); let of = |i: usize| { let b = bins[i]; hex(std::array::from_fn(|k| b.1[k] / b.0.max(1e-6))) }; let i = pick(None); let (h, s, l) = to_hsl(of(i)); let grey = bins[i].0 / f32::max(n, 1.) < 0.004; let a = if grey { 0x6b7386 } else { hsl(h, s.clamp(0.55, 0.95), l.clamp(0.42, 0.6)) };
    let j = pick(Some(i)); let b = if bins[j].0 < bins[i].0 * 0.06 { let (h, s, _) = to_hsl(a); hsl(h, s, 0.8) } else { let (h, s, l) = to_hsl(of(j)); hsl(h, s.clamp(0.5, 0.95), l.clamp(0.6, 0.8)) }; (a, b, light / f32::max(n, 1.) > 0.62)
}
#[cfg(test)] mod tests { use super::*;
    #[test] fn always_readable() { let mut l = Look::default(); let all = [0u32, 0xffffff, 0x808080, 0xff0000, 0x00ff00, 0x0000ff, 0xffff00, 0x123456]; let mut n = 0;
        for m in 0..4 { l.mode = m; l.colors = [None; 5]; for i in 0..PRESETS.len() { let p = palette(&l, i, None); assert!(contrast(p.ink, p.p1) > 7. && contrast(p.ink, p.p4) > 4.5 && contrast(p.dim, p.p2) > 4.5, "{m} {i} {p:x?}"); assert!(contrast(p.a, p.p1) > 2., "{m} {i}"); assert!(contrast(over(p.a), p.a) > 2.9, "{} {:x} {}", PRESETS[i].0, p.a, contrast(over(p.a), p.a)); n += 1 }
            for a in all { for b in all { for c in all { l.colors = [Some(a), Some(b), Some(b), Some(c), Some(a)]; let p = palette(&l, 0, None); assert!(contrast(p.ink, p.p1) >= 4.2, "{p:x?}"); n += 1 } } } } println!("{n} palettes") }
}
