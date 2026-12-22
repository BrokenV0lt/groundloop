//! The parts of the Jam grid and of recording takes that don't depend on the screen: turning a live performance into clips, and picking the best parts of several takes.
use crate::{engine::loop_len, model::*};
use std::collections::HashMap;

/// Writes down what one column played between two moments as clips, moved later by `shift`. `secs` gives the length of an audio file.
#[allow(clippy::too_many_arguments)]
pub fn jam_clips(p: &mut Project, col: usize, kind: ClipKind, at: f64, from: f64, to: f64, shift: f64, secs: &dyn Fn(Id) -> f32) {
    let from = from.max(at); if to - from < 0.05 { return }
    match kind {
        ClipKind::Pattern(id) => { let Some(l) = p.pat(id).map(|q| q.len as f64) else { return }; let cid = p.id(); p.clips.push(Clip { id: cid, track: col, start: (from + shift) as f32, len: (to - from) as f32, kind, off: (from - at).rem_euclid(l) as f32, ..CLIP }) }
        ClipKind::Audio { smp, offset, gain, insert, x } => { let l = loop_len(secs(smp) - offset, &x, p.bpm) as f64; let full = ((secs(smp) - offset) * x.ratio(p.bpm) * p.bpm / 15.) as f64; let mut r = ((from - at) / l).floor(); while at + r * l < to && p.clips.len() < 20_000 { let s = at + r * l; let (a, b) = (s.max(from), (s + l.min(full.max(0.25))).min(to)); r += 1.; if b - a < 0.05 { continue } let cid = p.id(); let off = offset + ((a - s) * 15.) as f32 / p.bpm / x.ratio(p.bpm); p.clips.push(Clip { id: cid, track: col, start: (a + shift) as f32, len: (b - a) as f32, kind: ClipKind::Audio { smp, offset: off, gain, insert, x }, ..CLIP }) } }
        _ => {}
    }
}
/// Fills the grid from the song: every part with its own mix of clips becomes a row, named after the marker it starts at. Returns how many rows it made.
pub fn jam_fill(p: &mut Project) -> usize {
    let end = p.clips.iter().map(|c| c.start + c.len).fold(0f32, f32::max); let mut cuts: Vec<f32> = p.markers.iter().map(|m| m.0).filter(|m| *m < end).collect(); if cuts.first().is_none_or(|c| *c > 0.5) { cuts.insert(0, 0.) } if p.markers.is_empty() { cuts = (0..(end / 64.).ceil() as usize).map(|i| i as f32 * 64.).collect() }
    let mut rows: Vec<(String, [Option<ClipKind>; JAM_COLS])> = vec![];
    for (n, at) in cuts.iter().copied().enumerate() { let to = cuts.get(n + 1).copied().unwrap_or(end); let part = |c: &Clip| (c.start + c.len).min(to) - c.start.max(at); let mut r = [None; JAM_COLS]; for (t, s) in r.iter_mut().enumerate() { *s = p.clips.iter().filter(|c| c.track == t && !c.mute && !matches!(c.kind, ClipKind::Auto(_)) && part(c) > 0.5).max_by(|a, b| part(a).total_cmp(&part(b))).map(|c| match c.kind { ClipKind::Audio { smp, gain, insert, x, .. } => ClipKind::Audio { smp, offset: 0., gain, insert, x: ClipFx { fin: 0., fout: 0., ..x } }, k => k }) } if r.iter().all(|x| x.is_none()) || rows.iter().any(|q| q.1 == r) { continue } let n = p.markers.iter().find(|m| (m.0 - at).abs() < 0.5).map_or(String::new(), |m| m.1.clone()); rows.push((n, r)); if rows.len() == JAM_ROWS { break } }
    p.jam.clear(); p.scenes.clear(); for (i, (n, r)) in rows.iter().enumerate() { p.scenes.push(n.clone()); for (c, k) in r.iter().enumerate() { if let Some(kind) = k { p.jam.push(Cell { col: c as u8, row: i as u8, kind: *kind }) } } } rows.len()
}

/// One pass of a recording: where it goes in the song, how long it is, and where it begins in the file. Lengths are in steps, the file in seconds.
#[derive(Clone, Copy, Debug, PartialEq)] pub struct Pass { pub start: f32, pub len: f32, pub offset: f32 }
/// Splits a recording made over a repeating part of the song into one pass per repeat. `at` is where it began, `secs` how long the file is, `lat` how late it arrived.
pub fn passes(at: f32, secs: f32, lat: f32, bpm: f32, part: Option<(f32, f32)>) -> Vec<Pass> {
    let sps = bpm / 15.; let total = (secs - lat) * sps; if total < 0.25 { return vec![] } let Some((a, b)) = part.filter(|(a, b)| at < *b && b - a >= 1. && at + 0.01 >= *a) else { return vec![Pass { start: at, len: total, offset: lat }] };
    let mut o = vec![]; let mut t = 0.; let mut s = at; while t < total && o.len() < 32 { let l = (b - s).min(total - t); if l >= 1. { o.push(Pass { start: s, len: l, offset: lat + t / sps }) } t += b - s; s = a } o
}
/// The take to hear first: the newest one that got (nearly) all the way through.
pub fn best_pass(l: &[Pass]) -> usize { let full = l.iter().map(|p| p.len).fold(0f32, f32::max); l.iter().rposition(|p| p.len > full * 0.9).unwrap_or(0) }

fn split(p: &mut Project, take: Id, at: f32) { let bpm = p.bpm; let ids: Vec<Id> = p.clips.iter().filter(|c| c.take == take && at > c.start + 0.05 && at < c.start + c.len - 0.05).map(|c| c.id).collect(); for id in ids { let i = p.clips.iter().position(|c| c.id == id).unwrap(); let mut n = p.clips[i].clone(); n.id = p.id(); let d = at - n.start; n.start = at; n.len -= d; if let ClipKind::Audio { offset, x, .. } = &mut n.kind { *offset += d * 15. / bpm / x.ratio(bpm); x.fin = 0. } p.clips[i].len = d; if let ClipKind::Audio { x, .. } = &mut p.clips[i].kind { x.fout = 0. } p.clips.push(n) } }
/// Makes one take the one that's heard between two points. The other takes of the same recording go quiet there.
pub fn pick_take(p: &mut Project, take: Id, track: usize, a: f32, b: f32) -> bool {
    if take == 0 || b - a < 0.1 { return false } let (a, b) = p.clips.iter().filter(|c| c.take == take && c.track == track).fold((f32::MAX, f32::MIN), |x, c| (x.0.min(c.start), x.1.max(c.start + c.len))).clip(a, b); if b - a < 0.1 { return false }
    split(p, take, a); split(p, take, b); for c in p.clips.iter_mut().filter(|c| c.take == take && c.start + 0.03 >= a && c.start + c.len <= b + 0.03) { c.mute = c.track != track } heal(p, take); true
}
trait Clip2 { fn clip(self, a: f32, b: f32) -> (f32, f32); } impl Clip2 for (f32, f32) { fn clip(self, a: f32, b: f32) -> (f32, f32) { (self.0.max(a), self.1.min(b)) } }
/// Joins neighbors again when both are on or both are off and they carry on from each other.
fn heal(p: &mut Project, take: Id) {
    let bpm = p.bpm; let mut by: HashMap<usize, Vec<Clip>> = HashMap::new(); for c in p.clips.iter().filter(|c| c.take == take) { by.entry(c.track).or_default().push(c.clone()) } p.clips.retain(|c| c.take != take); let mut by: Vec<_> = by.into_iter().collect(); by.sort_by_key(|x| x.0);
    for (_, mut l) in by { l.sort_by(|a, b| a.start.total_cmp(&b.start)); let mut o: Vec<Clip> = vec![]; for c in l { if let Some(q) = o.last_mut() { if let (ClipKind::Audio { smp: s1, offset: o1, gain: g1, insert: i1, x: x1 }, ClipKind::Audio { smp: s2, offset: o2, gain: g2, insert: i2, x: x2 }) = (q.kind, c.kind) { if q.mute == c.mute && s1 == s2 && g1 == g2 && i1 == i2 && x1.fit == x2.fit && x1.pitch == x2.pitch && (q.start + q.len - c.start).abs() < 0.03 && (o1 + q.len * 15. / bpm / x1.ratio(bpm) - o2).abs() < 0.01 && x1.fout == 0. && x2.fin == 0. { q.len = c.start + c.len - q.start; if let ClipKind::Audio { x, .. } = &mut q.kind { x.fout = x2.fout } continue } } } o.push(c) } p.clips.extend(o) }
}
