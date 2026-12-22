//! The Groundloop mark: an open loop with a bolt running to ground through the gap. Drawn at any size, in any colors.
use serde::{Deserialize, Serialize};
pub const BOLT: [(f32, f32); 6] = [(168., 18.), (84., 138.), (126., 138.), (100., 232.), (186., 104.), (142., 104.)];
/// Loop: center, radius, half thickness, and the gap around the bolt's entry, in radians clockwise from the top.
pub const RING: (f32, f32, f32, f32) = (128., 88., 15., 0.);
pub const GAPS: [(f32, f32); 2] = [(0.10, 0.92), (3.05, 3.70)];

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq)] pub struct Look { pub loop_: u32, pub bolt: u32, pub back: u32, pub edge: u32, pub shape: u8 }
pub const PRESETS: [(&str, Look); 12] = {
    const fn k(loop_: u32, bolt: u32, back: u32, edge: u32) -> Look { Look { loop_, bolt, back, edge, shape: 0 } }
    [("BrokenV0lt", k(0xff2a4d, 0xff8a1f, 0x101218, 0x2b303d)), ("Ground wire", k(0x1faa52, 0xffd60a, 0x0c1410, 0x24382c)), ("Copper", k(0xc8733a, 0xffd0a0, 0x15100d, 0x3a2a20)), ("Ice", k(0x2f9bff, 0xc9f0ff, 0x0a1220, 0x21364f)), ("Toxic", k(0x58c322, 0xe4ff4a, 0x0d140a, 0x2b3f22)), ("Ultraviolet", k(0x8a5cff, 0xff7ac8, 0x120d1f, 0x352a55)), ("Blaze", k(0xe0561a, 0xffd23f, 0x170d08, 0x43281a)), ("Sakura", k(0xe8508a, 0xffd3e2, 0x1b0d14, 0x4a2a39)), ("Lagoon", k(0x0f9f94, 0x9ff5e3, 0x081514, 0x1e3d3a)), ("Stealth", k(0x6b7386, 0xf2f4fa, 0x101114, 0x32353d)), ("Daylight", k(0xe0243f, 0xff8a1f, 0xffffff, 0xd5d9e2)), ("Blackout", k(0xffffff, 0xffffff, 0x000000, 0x2a2a2a))]
};
fn poly(q: &[(f32, f32)], x: f32, y: f32) -> bool { let mut c = false; let mut j = q.len() - 1; for i in 0..q.len() { let ((a, b), (d, e)) = (q[i], q[j]); if (b > y) != (e > y) && x < (d - a) * (y - b) / (e - b) + a { c = !c } j = i } c }
pub fn render(n: usize, k: &Look) -> Vec<u8> {
    let rgb = |c: u32| [(c >> 16 & 255) as f32, (c >> 8 & 255) as f32, (c & 255) as f32]; let (lo, bo, ba, ed) = (rgb(k.loop_), rgb(k.bolt), rgb(k.back), rgb(k.edge)); let mut o = Vec::with_capacity(n * n * 4); let z = if k.shape == 2 { 1.08 } else { 0.8 };
    for py in 0..n { for px in 0..n { let mut s = [0f32; 4]; for i in 0..16 {
        let x = (px as f32 + (i % 4) as f32 / 4. + 0.125) / n as f32 * 256.; let y = (py as f32 + (i / 4) as f32 / 4. + 0.125) / n as f32 * 256.; let mut c = None;
        let d = match k.shape { 0 => { let (dx, dy) = ((x - 128.).abs() - 68., (y - 128.).abs() - 68.); dx.max(0.).hypot(dy.max(0.)) - 58. + dx.max(dy).min(0.) } 1 => (x - 128.).hypot(y - 128.) - 126., _ => 1. }; if d <= 0. { c = Some(if d > -7. { ed } else { ba }) }
        let (mx, my) = ((x - 128.) / z + 128., (y - 128.) / z + 128.); let (rx, ry) = (mx - RING.0, my - RING.0); let a = rx.atan2(-ry).rem_euclid(std::f32::consts::TAU); if (rx.hypot(ry) - RING.1).abs() < RING.2 && !GAPS.iter().any(|g| a > g.0 && a < g.1) { c = Some(lo) } if poly(&BOLT, mx, my) { c = Some(bo) }
        if let Some(c) = c { for j in 0..3 { s[j] += c[j] } s[3] += 1. } }
        for v in &s[..3] { o.push(if s[3] > 0. { (v / s[3]) as u8 } else { 0 }) } o.push((s[3] / 16. * 255.) as u8) } } o
}
/// One icon image the way Windows stores it: a bitmap, bottom row first, then an empty mask.
pub fn dib(n: usize, px: &[u8]) -> Vec<u8> { let mut b: Vec<u8> = vec![]; b.extend(40u32.to_le_bytes()); b.extend((n as i32).to_le_bytes()); b.extend((n as i32 * 2).to_le_bytes()); b.extend([1, 0, 32, 0]); b.extend([0u8; 24]); for y in (0..n).rev() { for x in 0..n { let i = (y * n + x) * 4; b.extend([px[i + 2], px[i + 1], px[i], px[i + 3]]) } } b.extend(vec![0u8; n.div_ceil(32) * 4 * n]); b }
pub fn ico(k: &Look) -> Vec<u8> {
    let sizes = [16usize, 20, 24, 32, 40, 48, 64, 128, 256]; let mut h: Vec<u8> = vec![0, 0, 1, 0, sizes.len() as u8, 0]; let mut body = vec![]; let mut at = 6 + 16 * sizes.len();
    for n in sizes { let px = render(n, k); let b: Vec<u8> = if n == 256 { let mut v = vec![]; let _ = image::ImageEncoder::write_image(image::codecs::png::PngEncoder::new(&mut v), &px, 256, 256, image::ExtendedColorType::Rgba8); v } else { dib(n, &px) }; h.extend([n as u8, n as u8, 0, 0, 1, 0, 32, 0]); h.extend((b.len() as u32).to_le_bytes()); h.extend((at as u32).to_le_bytes()); at += b.len(); body.extend(b) }
    h.extend(body); h
}
