//! Effect chains: ready-made ones for voices and drums, and the user's own, kept as small files.
use crate::{files::{data_dir, safe_name}, model::*};
use std::path::PathBuf;
type Step = (FxKind, f32, &'static [(usize, f32)]);
pub struct Chain { pub name: &'static str, pub tip: &'static str, pub voice: bool, steps: &'static [Step] }
use FxKind::*;
pub static READY: [Chain; 8] = [
    Chain { name: "Clear voice", tip: "Rumble out, even level, a little air", voice: true, steps: &[(Gate, 1., &[(0, -55.)]), (Eq, 1., &[(0, 220.), (1, -2.5), (2, 3200.), (3, 2.), (5, 9000.), (6, 2.5), (7, 85.)]), (Compressor, 1., &[(0, -22.), (1, 3.5), (2, 6.), (3, 90.), (4, 5.)]), (Reverb, 0.09, &[(0, 0.35), (1, 1.1)])] },
    Chain { name: "Up-front rap", tip: "Tight, loud and dry, with a short echo", voice: true, steps: &[(Gate, 1., &[(0, -50.)]), (Eq, 1., &[(0, 250.), (1, -3.), (2, 2500.), (3, 2.5), (5, 7500.), (6, 2.), (7, 100.)]), (Compressor, 1., &[(0, -26.), (1, 6.), (2, 2.), (3, 60.), (4, 8.)]), (Tape, 0.35, &[]), (Delay, 0.07, &[(0, 4.), (1, 0.2), (2, 3500.)])] },
    Chain { name: "Dreamy singer", tip: "Wide, with a long reverb and echoes", voice: true, steps: &[(Eq, 1., &[(0, 200.), (1, -2.), (5, 9000.), (6, 3.), (7, 110.)]), (Compressor, 1., &[(0, -24.), (1, 4.), (2, 5.), (3, 120.), (4, 6.)]), (Chorus, 0.2, &[]), (Delay, 0.18, &[(0, 6.), (1, 0.4), (2, 4000.)]), (Reverb, 0.28, &[(0, 0.85), (1, 4.), (3, 30.)])] },
    Chain { name: "Phone call", tip: "Thin and crunchy, for intros and doubles", voice: true, steps: &[(Eq, 1., &[(2, 1500.), (3, 5.), (5, 4000.), (6, -14.), (7, 550.)]), (Distortion, 0.6, &[(0, 0.35), (1, 4000.)]), (Compressor, 1., &[(0, -24.), (1, 6.), (4, 5.)])] },
    Chain { name: "Punchy drums", tip: "Sharper hits, glued together", voice: false, steps: &[(Transient, 1., &[]), (Compressor, 1., &[(0, -16.), (1, 4.), (2, 25.), (3, 90.), (4, 3.)]), (Tape, 0.3, &[])] },
    Chain { name: "Lo-fi", tip: "Dusty and warm", voice: false, steps: &[(Eq, 1., &[(5, 6000.), (6, -9.), (7, 90.)]), (Tape, 0.8, &[]), (Distortion, 0.25, &[(0, 0.2), (1, 6000.)]), (Chorus, 0.2, &[(0, 0.4)])] },
    Chain { name: "Wide and dreamy synth", tip: "Chorus, echo and a big room", voice: false, steps: &[(Chorus, 0.45, &[]), (Stereo, 1., &[(0, 1.4), (1, 140.)]), (Delay, 0.2, &[(0, 3.), (1, 0.4)]), (Reverb, 0.25, &[(0, 0.8), (1, 3.5)])] },
    Chain { name: "Finished master", tip: "Gentle glue and a limiter", voice: false, steps: &[(Eq, 1., &[(5, 10000.), (6, 1.), (7, 25.)]), (Compressor, 1., &[(0, -14.), (1, 2.), (2, 30.), (3, 150.), (4, 1.5)]), (Limiter, 1., &[(0, 2.), (1, -1.)])] },
];
impl Chain { pub fn build(&self, p: &mut Project) -> Vec<Fx> { self.steps.iter().map(|(k, m, v)| { let mut f = p.new_fx(*k); f.mix = *m; for (i, x) in v.iter() { let s = &k.specs()[*i]; f.p[*i] = x.clamp(s.min, s.max) } f }).collect() } }
fn dir() -> PathBuf { data_dir().join("chains") }
/// The names of the user's own chains.
pub fn mine() -> Vec<String> { let mut v: Vec<String> = std::fs::read_dir(dir()).into_iter().flatten().flatten().map(|e| e.path()).filter(|f| f.extension().is_some_and(|e| e == "json")).filter_map(|f| f.file_stem().map(|s| s.to_string_lossy().into())).collect(); v.sort_by_key(|s| s.to_lowercase()); v.truncate(200); v }
pub fn save(name: &str, fx: &[Fx]) -> Result<(), String> { let e = |e: std::io::Error| format!("Couldn't save the chain: {e}"); std::fs::create_dir_all(dir()).map_err(e)?; let n = safe_name(name); let t = dir().join(format!("{n}.tmp")); std::fs::write(&t, serde_json::to_vec(fx).map_err(|e| e.to_string())?).map_err(e)?; std::fs::rename(&t, dir().join(format!("{n}.json"))).map_err(e) }
pub fn delete(name: &str) { let _ = std::fs::remove_file(dir().join(format!("{}.json", safe_name(name)))); }
/// Reads a saved chain. Every value is checked, since these files can be copied from anywhere.
pub fn load(name: &str, p: &mut Project) -> Result<Vec<Fx>, String> {
    let f = dir().join(format!("{}.json", safe_name(name))); if f.metadata().map_or(0, |m| m.len()) > 32 << 20 { return Err("That chain's file is too big.".into()) } let b = std::fs::read(f).map_err(|e| format!("Couldn't read the chain: {e}"))?; let v: Vec<Fx> = serde_json::from_slice(&b).map_err(|_| "That chain's file is damaged.".to_string())?;
    Ok(v.into_iter().take(32).filter(|x| (x.kind == FxKind::Plugin) == x.plugin.is_some()).map(|mut x| { x.id = p.id(); for (i, s) in x.kind.specs().iter().enumerate() { x.p[i] = if x.p[i].is_finite() { x.p[i].clamp(s.min, s.max) } else { s.def } } x.mix = if x.mix.is_finite() { x.mix.clamp(0., 1.) } else { 1. }; x }).collect())
}
