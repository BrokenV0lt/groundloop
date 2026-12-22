//! Fits audio loops to the song: changes their length without changing their pitch, or the other way round.
use crate::synth::Sample;

/// Returns a copy that is `ratio` times as long and `semis` semitones higher.
pub fn stretch(s: &Sample, ratio: f32, semis: f32) -> Sample {
    let n = (s.l.len() as f64 * ratio as f64).round() as usize; let sr = s.sr as u32; let mut st = signalsmith_stretch::Stretch::preset_default(2, sr); if semis != 0. { st.set_transpose_factor_semitones(semis, Some(8000. / s.sr)) }
    // Silence on both sides gives the algorithm something to work with at the edges, and keeps short sounds from being refused.
    let pad = (s.sr * 0.25) as usize; let pout = (pad as f64 * ratio as f64).round() as usize; let mut i = vec![0f32; (s.l.len() + pad * 2) * 2]; for (k, (l, r)) in s.l.iter().zip(&s.r).enumerate() { i[(k + pad) * 2] = *l; i[(k + pad) * 2 + 1] = *r }
    let mut o = vec![0f32; (n + pout * 2) * 2]; if !st.exact(&i, &mut o) { return Sample::new(s.l.clone(), s.r.clone(), s.sr) }
    let at = |c: usize| o[pout * 2..(pout + n) * 2].iter().skip(c).step_by(2).map(|x| if x.is_finite() { *x } else { 0. }).collect::<Vec<f32>>(); Sample::new(at(0), at(1), s.sr)
}

/// Reads a tempo written in a file name, such as "Dark Loop 140bpm" or "keys_92_Am".
pub fn bpm_in_name(name: &str) -> Option<f32> {
    let l = name.to_lowercase(); let b = l.as_bytes(); let mut nums = vec![]; let mut i = 0;
    while i < b.len() { if b[i].is_ascii_digit() { let s = i; while i < b.len() && (b[i].is_ascii_digit() || (b[i] == b'.' && i + 1 < b.len() && b[i + 1].is_ascii_digit())) { i += 1 } let v: f32 = l[s..i].parse().unwrap_or(0.); let after = l[i..].trim_start_matches([' ', '_', '-']); let before = l[..s].trim_end_matches([' ', '_', '-']); let tag = after.starts_with("bpm") || before.ends_with("bpm"); let alone = (s == 0 || !b[s - 1].is_ascii_alphanumeric()) && (i == b.len() || !b[i].is_ascii_alphanumeric()); if (40. ..=240.).contains(&v) { nums.push((v, tag, alone)) } } else { i += 1 } }
    nums.iter().find(|n| n.1).map(|n| n.0).or_else(|| { let c: Vec<&(f32, bool, bool)> = nums.iter().filter(|n| n.2 && n.0 >= 60. && n.0 <= 200. && n.0.fract() == 0.).collect(); if c.len() == 1 { Some(c[0].0) } else { None } })
}

/// Works out a loop's tempo. Loops are cut to whole bars, so only tempos that make the file a whole number of beats are considered.
pub fn guess_bpm(name: &str, s: &Sample) -> Option<f32> {
    let secs = s.secs(); if secs < 0.8 { return None }
    let cand: Vec<f32> = [1, 2, 4, 8, 12, 16, 24, 32, 48, 64, 128, 256].iter().map(|b| 60. * *b as f32 / secs).filter(|b| (60. ..=200.).contains(b)).collect();
    // A name like "140bpm" is trusted, and sharpened to the exact length of the file when the two agree.
    if let Some(n) = bpm_in_name(name) { return Some(cand.iter().copied().filter(|c| (c - n).abs() / n < 0.012).min_by(|a, b| (a - n).abs().total_cmp(&(b - n).abs())).unwrap_or(n)) }
    // How suddenly the loudness rises, 200 times a second.
    let hop = (s.sr / 200.) as usize; let e: Vec<f32> = s.l.chunks(hop).map(|c| (c.iter().map(|x| x * x).sum::<f32>() / c.len() as f32).sqrt()).collect(); let on: Vec<f32> = e.windows(2).map(|w| (w[1] - w[0]).max(0.)).take(200 * 40).collect(); let mean = on.iter().sum::<f32>() / on.len().max(1) as f32; if mean < 1e-6 { return None } let on: Vec<f32> = on.iter().map(|x| x - mean).collect(); let zero: f32 = on.iter().map(|x| x * x).sum::<f32>() / on.len() as f32;
    let score = |bpm: f32| { let mut t = 0.; for (k, w) in [(1., 1.), (2., 0.8), (4., 0.6), (0.5, 0.5)] { let lag = 60. / bpm * 200. * k; if lag as usize + 3 >= on.len() { continue } let mut best = f32::MIN; for d in -2i32..=2 { let g = (lag.round() as i32 + d) as usize; let v = on.iter().zip(&on[g..]).map(|(a, b)| a * b).sum::<f32>() / (on.len() - g) as f32; best = best.max(v) } t += best / zero * w } let l = (bpm / 120.).log2(); t * (-0.6 * l * l).exp() };
    cand.into_iter().map(|b| (score(b), b)).max_by(|a, b| a.0.total_cmp(&b.0)).filter(|x| x.0 > 0.05).map(|x| x.1)
}
