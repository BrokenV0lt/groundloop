//! Project data: everything that is saved, undone and sent to the audio engine.
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::sync::Arc;

pub type Id = u64;
/// Colors are 0 to 23 for the built-in set, or 0x01RRGGBB for a custom one.
pub const COLORS: u32 = 24;
pub fn color_ok(c: u32) -> u32 { if (0x0100_0000..0x0200_0000).contains(&c) { c } else { c % COLORS } }
pub const INSERTS: usize = 33; // 0 is the master
pub const PN: usize = 28;
pub const FN: usize = 12;
pub const MAX_CH: usize = 200;
pub const PL_TRACKS: usize = 64;
/// The Jam grid. Its columns are the first tracks of the song.
pub const JAM_COLS: usize = 8; pub const JAM_ROWS: usize = 12;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Unit { Pct, St, Ct, Hz, Sec, Ms, Db, Num, Int, X, Steps, Pan, Choice(&'static [&'static str]) }

#[derive(Clone, Copy)]
pub struct Spec { pub name: &'static str, pub min: f32, pub max: f32, pub def: f32, pub unit: Unit, pub log: bool }
const fn s(name: &'static str, min: f32, max: f32, def: f32, unit: Unit) -> Spec { Spec { name, min, max, def, unit, log: false } }
const fn l(name: &'static str, min: f32, max: f32, def: f32, unit: Unit) -> Spec { Spec { name, min, max, def, unit, log: true } }
impl Spec {
    pub fn to01(&self, v: f32) -> f32 { (if self.log { (v / self.min).ln() / (self.max / self.min).ln() } else { (v - self.min) / (self.max - self.min) }).clamp(0., 1.) }
    pub fn from01(&self, x: f32) -> f32 {
        let x = x.clamp(0., 1.);
        let v = if self.log { self.min * (self.max / self.min).powf(x) } else { self.min + x * (self.max - self.min) };
        if self.stepped() { v.round() } else { v }
    }
    pub fn stepped(&self) -> bool { matches!(self.unit, Unit::Int | Unit::St | Unit::Choice(_)) }
    pub fn clean(&self, v: f32) -> f32 { if v.is_finite() { let v = v.clamp(self.min, self.max); if self.stepped() { v.round() } else { v } } else { self.def } }
    pub fn show(&self, v: f32) -> String {
        match self.unit {
            Unit::Pct => format!("{:.0}%", v * 100.), Unit::St => format!("{:+.0} st", v), Unit::Ct => format!("{:.0} ct", v),
            Unit::Hz => if v < 1000. { format!("{:.0} Hz", v) } else { format!("{:.1} kHz", v / 1000.) },
            Unit::Sec => if v < 1. { format!("{:.0} ms", v * 1000.) } else { format!("{:.2} s", v) },
            Unit::Ms => format!("{:.0} ms", v), Unit::Db => format!("{:+.1} dB", v), Unit::Num => format!("{:.1}", v), Unit::Int => format!("{:.0}", v),
            Unit::X => format!("{:.1}:1", v), Unit::Steps => format!("{:.1} steps", v),
            Unit::Pan => if v.abs() < 0.01 { "Center".into() } else { format!("{:.0} {}", v.abs() * 100., if v < 0. { "L" } else { "R" }) },
            Unit::Choice(c) => c.get(v as usize).unwrap_or(&"").to_string(),
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub enum Inst { Kick, Sub, Snare, Clap, Snap, Hat, OpenHat, Ride, Crash, Shaker, Rim, Tom, Conga, Cowbell, Riser, Impact, Zap, Synth, Sampler, Plugin, Real, Pluck, Vox }

use Unit::*;
static WAVES: &[&str] = &["Sine", "Triangle", "Saw", "Square", "Pulse"];
pub static DRUM: [Spec; 4] = [s("Tune", -24., 24., 0., St), l("Decay", 0.2, 4., 1., Pct), s("Tone", 0., 1., 0.5, Pct), s("Drive", 0., 1., 0., Pct)];
pub static SAMPLER: [Spec; 9] = [s("Tune", -36., 36., 0., St), s("Fine", -100., 100., 0., Ct), s("Start", 0., 0.99, 0., Pct), s("End", 0.01, 1., 1., Pct), l("Attack", 0.001, 4., 0.001, Sec), l("Release", 0.005, 6., 0.05, Sec),
    s("Mode", 0., 2., 0., Choice(&["One shot", "Hold", "Loop"])), s("Reverse", 0., 1., 0., Choice(&["Off", "On"])), l("Cutoff", 60., 20000., 20000., Hz)];
pub static SYNTH: [Spec; 26] = [
    s("Tune", -36., 36., 0., St), s("Shape A", 0., 4., 2., Choice(WAVES)), s("Shape B", 0., 4., 2., Choice(WAVES)), s("B pitch", -24., 24., 0., St), s("B level", 0., 1., 0., Pct),
    s("Voices", 1., 7., 1., Int), s("Detune", 0., 100., 15., Ct), s("Width", 0., 1., 0.7, Pct), s("Sub", 0., 1., 0., Pct), s("Noise", 0., 1., 0., Pct), s("FM", 0., 1., 0., Pct), s("FM ratio", 0.5, 12., 2., Num),
    l("Cutoff", 40., 19000., 6000., Hz), s("Reso", 0., 1., 0.1, Pct), s("Env", -1., 1., 0., Pct), l("Env decay", 0.01, 6., 0.3, Sec),
    l("Attack", 0.001, 6., 0.003, Sec), l("Decay", 0.01, 8., 0.4, Sec), s("Sustain", 0., 1., 0.7, Pct), l("Release", 0.005, 8., 0.2, Sec),
    l("LFO rate", 0.05, 20., 4., Hz), s("LFO pitch", 0., 1., 0., Pct), s("LFO filter", 0., 1., 0., Pct), s("Glide", 0., 1., 0., Sec), s("Filter", 0., 2., 0., Choice(&["Low", "Band", "High"])), s("Drive", 0., 1., 0., Pct)];

pub static REAL: [Spec; 6] = [s("Instrument", 0., 49., 0., Choice(crate::real::NAMES)), s("Plays", 0., 14., 0., Choice(crate::real::PARTS)), s("Tune", -36., 36., 0., St), l("Cutoff", 100., 20000., 20000., Hz), s("Drive", 0., 1., 0., Pct), s("Pedal", 0., 1., 0., Choice(&["Off", "On"]))];
pub static PLUCK: [Spec; 8] = [s("Tune", -36., 36., 0., St), s("Brightness", 0., 1., 0.6, Pct), l("Ring", 0.1, 12., 3., Sec), s("Pick spot", 0.02, 0.5, 0.18, Pct), s("Body", 0., 1., 0.4, Pct), s("Hardness", 0., 1., 0.6, Pct), l("Release", 0.02, 4., 0.25, Sec), s("Drive", 0., 1., 0., Pct)];
pub static VOX: [Spec; 10] = [s("Tune", -36., 36., 0., St), s("Vowel", 0., 4., 0., Num), s("Size", 0.6, 1.6, 1., Pct), s("Voices", 1., 7., 3., Int), s("Detune", 0., 60., 14., Ct), s("Breath", 0., 1., 0.1, Pct), s("Vibrato", 0., 1., 0.2, Pct), l("Attack", 0.002, 4., 0.06, Sec), l("Release", 0.01, 6., 0.3, Sec), s("Vowel move", 0., 1., 0., Pct)];

impl Inst {
    pub fn specs(self) -> &'static [Spec] { match self { Inst::Synth => &SYNTH, Inst::Sampler => &SAMPLER, Inst::Plugin => &[], Inst::Real => &REAL, Inst::Pluck => &PLUCK, Inst::Vox => &VOX, _ => &DRUM } }
    pub fn is_drum(self) -> bool { !matches!(self, Inst::Synth | Inst::Sampler | Inst::Plugin | Inst::Sub | Inst::Real | Inst::Pluck | Inst::Vox) }
    pub fn defaults(self) -> [f32; PN] { let mut p = [0.; PN]; for (i, s) in self.specs().iter().enumerate() { p[i] = s.def } p }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub enum FxKind { Eq, Compressor, Distortion, Filter, Delay, Reverb, Chorus, Limiter, Pump, Stereo, Plugin, Phaser, Flanger, Tremolo, Gate, Multiband, Tape, Stutter, Ring, Transient, Exciter }
pub static FX_ALL: [FxKind; 20] = [FxKind::Eq, FxKind::Compressor, FxKind::Distortion, FxKind::Filter, FxKind::Delay, FxKind::Reverb, FxKind::Chorus, FxKind::Limiter, FxKind::Pump, FxKind::Stereo, FxKind::Phaser, FxKind::Flanger, FxKind::Tremolo, FxKind::Gate, FxKind::Multiband, FxKind::Tape, FxKind::Stutter, FxKind::Ring, FxKind::Transient, FxKind::Exciter];
static F_EQ: [Spec; 8] = [l("Low freq", 30., 600., 110., Hz), s("Low", -18., 18., 0., Db), l("Mid freq", 150., 8000., 1000., Hz), s("Mid", -18., 18., 0., Db), l("Mid width", 0.2, 8., 0.9, Num), l("High freq", 1500., 16000., 6000., Hz), s("High", -18., 18., 0., Db), l("Low cut", 10., 1000., 10., Hz)];
static F_COMP: [Spec; 6] = [s("Threshold", -60., 0., -18., Db), l("Ratio", 1., 20., 4., X), l("Attack", 0.1, 200., 5., Ms), l("Release", 5., 1500., 120., Ms), s("Gain", 0., 24., 0., Db), s("Listen to", 0., 32., 0., Int)];
static F_DIST: [Spec; 3] = [s("Drive", 0., 1., 0.3, Pct), l("Tone", 300., 19000., 12000., Hz), s("Type", 0., 3., 0., Choice(&["Warm", "Hard", "Fold", "Crush"]))];
static F_FILT: [Spec; 5] = [l("Cutoff", 40., 19000., 2000., Hz), s("Reso", 0., 1., 0.2, Pct), s("Type", 0., 2., 0., Choice(&["Low", "Band", "High"])), l("LFO rate", 0.05, 20., 1., Hz), s("LFO", 0., 1., 0., Pct)];
static F_DELAY: [Spec; 4] = [s("Time", 0.5, 16., 3., Steps), s("Feedback", 0., 0.95, 0.4, Pct), l("Tone", 300., 18000., 5000., Hz), s("Ping-pong", 0., 1., 1., Choice(&["Off", "On"]))];
static F_REV: [Spec; 5] = [s("Size", 0.1, 1., 0.6, Pct), l("Decay", 0.2, 15., 2.2, Sec), s("Damping", 0., 1., 0.4, Pct), s("Pre-delay", 0., 150., 12., Ms), l("Low cut", 20., 1000., 200., Hz)];
static F_CHO: [Spec; 2] = [l("Rate", 0.05, 8., 0.6, Hz), s("Depth", 0., 1., 0.4, Pct)];
static F_LIM: [Spec; 3] = [s("Gain", 0., 24., 0., Db), s("Ceiling", -12., 0., -0.3, Db), l("Release", 10., 1000., 90., Ms)];
static F_PUMP: [Spec; 3] = [s("Amount", 0., 1., 0.8, Pct), s("Every", 1., 16., 4., Steps), s("Shape", 0., 1., 0.5, Pct)];
static F_ST: [Spec; 2] = [s("Width", 0., 2., 1., Pct), l("Mono below", 20., 500., 20., Hz)];
static F_PHA: [Spec; 4] = [l("Rate", 0.02, 8., 0.4, Hz), s("Depth", 0., 1., 0.7, Pct), s("Feedback", 0., 0.92, 0.5, Pct), l("Center", 150., 4000., 900., Hz)];
static F_FLA: [Spec; 4] = [l("Rate", 0.02, 6., 0.25, Hz), s("Depth", 0., 1., 0.6, Pct), s("Feedback", -0.93, 0.93, 0.6, Pct), s("Delay", 0.3, 10., 1.5, Ms)];
static F_TRE: [Spec; 4] = [s("Every", 0.5, 16., 2., Steps), s("Depth", 0., 1., 0.7, Pct), s("Shape", 0., 2., 0., Choice(&["Sine", "Square", "Saw"])), s("Moves", 0., 1., 0., Choice(&["Volume", "Pan"]))];
static F_GAT: [Spec; 4] = [s("Threshold", -80., 0., -40., Db), l("Attack", 0.1, 50., 1., Ms), l("Hold", 1., 500., 40., Ms), l("Release", 5., 1000., 90., Ms)];
static F_MUL: [Spec; 6] = [s("Squash", 0., 1., 0.4, Pct), s("Low", -12., 12., 0., Db), s("Mid", -12., 12., 0., Db), s("High", -12., 12., 0., Db), l("Low split", 60., 600., 180., Hz), l("High split", 1200., 9000., 3200., Hz)];
static F_TAP: [Spec; 5] = [s("Wobble", 0., 1., 0.3, Pct), s("Age", 0., 1., 0.35, Pct), s("Hiss", 0., 1., 0.1, Pct), s("Crackle", 0., 1., 0., Pct), s("Warmth", 0., 1., 0.3, Pct)];
static F_STU: [Spec; 4] = [s("Pattern", 0., 7., 0., Choice(&["Eighths", "Offbeat", "Gallop", "Triplet", "Trance", "Broken", "Half", "Rush"])), s("Length", 0.1, 1., 0.6, Pct), s("Smooth", 0., 1., 0.2, Pct), s("Amount", 0., 1., 1., Pct)];
static F_RIN: [Spec; 3] = [l("Pitch", 10., 5000., 220., Hz), s("Drift", 0., 1., 0., Pct), l("Drift rate", 0.05, 10., 0.5, Hz)];
static F_TRA: [Spec; 3] = [s("Attack", -1., 1., 0.4, Pct), s("Body", -1., 1., 0., Pct), s("Gain", -12., 12., 0., Db)];
static F_EXC: [Spec; 3] = [l("Above", 800., 10000., 3000., Hz), s("Amount", 0., 1., 0.35, Pct), s("Sub", 0., 1., 0., Pct)];
impl FxKind {
    pub fn specs(self) -> &'static [Spec] { use FxKind::*; match self { Eq => &F_EQ, Compressor => &F_COMP, Distortion => &F_DIST, Filter => &F_FILT, Delay => &F_DELAY, Reverb => &F_REV, Chorus => &F_CHO, Limiter => &F_LIM, Pump => &F_PUMP, Stereo => &F_ST, Plugin => &[], Phaser => &F_PHA, Flanger => &F_FLA, Tremolo => &F_TRE, Gate => &F_GAT, Multiband => &F_MUL, Tape => &F_TAP, Stutter => &F_STU, Ring => &F_RIN, Transient => &F_TRA, Exciter => &F_EXC } }
    pub fn name(self) -> &'static str { use FxKind::*; match self { Eq => "Equalizer", Compressor => "Compressor", Distortion => "Distortion", Filter => "Filter", Delay => "Delay", Reverb => "Reverb", Chorus => "Chorus", Limiter => "Limiter", Pump => "Pump", Stereo => "Stereo", Plugin => "Plugin", Phaser => "Phaser", Flanger => "Flanger", Tremolo => "Tremolo", Gate => "Noise gate", Multiband => "Multiband", Tape => "Old tape", Stutter => "Stutter", Ring => "Ring mod", Transient => "Punch", Exciter => "Exciter" } }
    pub fn def_mix(self) -> f32 { match self { FxKind::Delay | FxKind::Reverb => 0.25, FxKind::Chorus | FxKind::Phaser | FxKind::Flanger | FxKind::Ring => 0.5, _ => 1. } }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct PluginRef { pub path: String, pub cid: String, pub name: String, #[serde(default)] pub state: Arc<str> }

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Fx { pub id: Id, pub kind: FxKind, pub on: bool, pub mix: f32, pub p: [f32; FN], #[serde(default)] pub plugin: Option<PluginRef> }

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Insert { pub name: String, pub vol: f32, pub pan: f32, pub mute: bool, pub solo: bool, pub out: u8, pub fx: Vec<Fx>, #[serde(default)] pub color: Option<u32>, /// Copies of this track sent to later tracks, with their level.
    #[serde(default)] pub sends: Vec<(u8, f32)> }

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Channel { pub id: Id, pub name: String, pub color: u32, pub inst: Inst, pub p: [f32; PN], pub sample: Option<Id>, pub vol: f32, pub pan: f32, pub mute: bool, pub solo: bool, pub insert: u8, #[serde(default)] pub plugin: Option<PluginRef> }

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq)]
pub struct Note { pub s: f32, pub l: f32, pub p: u8, pub v: f32, #[serde(default, skip_serializing_if = "zero")] pub pan: f32, /// Bends the notes already sounding to this pitch instead of starting a new one.
    #[serde(default, skip_serializing_if = "off")] pub slide: bool }
fn zero(x: &f32) -> bool { *x == 0. } fn off(x: &bool) -> bool { !*x } fn none(x: &Id) -> bool { *x == 0 }
pub const NOTE: Note = Note { s: 0., l: 1., p: 60, v: 0.8, pan: 0., slide: false };

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Pattern { pub id: Id, pub name: String, pub len: u32, pub color: u32, pub notes: BTreeMap<Id, Vec<Note>> }

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq)]
pub enum ClipKind { Pattern(Id), Audio { smp: Id, offset: f32, gain: f32, insert: u8, #[serde(default)] x: ClipFx }, Auto(Id) }
/// Extras for an audio clip. `fit` is the loop's own tempo when it follows the song, or 0. Fades are in steps.
#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq)] #[serde(default)] pub struct ClipFx { pub fit: f32, pub pitch: f32, pub fin: f32, pub fout: f32 }
impl ClipFx {
    /// How much longer the audio plays than the file.
    pub fn ratio(&self, bpm: f32) -> f32 { if self.fit > 0. { (self.fit / bpm).clamp(0.25, 4.) } else { 1. } }
    /// The id of the stretched copy this clip plays, or None when it plays the file as it is.
    pub fn key(&self, smp: Id, bpm: f32) -> Option<Id> { let r = self.ratio(bpm); if (r - 1.).abs() < 5e-4 && self.pitch.abs() < 0.005 { return None } let mut h = 0xcbf2_9ce4_8422_2325u64; for b in smp.to_le_bytes().into_iter().chain(r.to_bits().to_le_bytes()).chain(self.pitch.to_bits().to_le_bytes()) { h = (h ^ b as u64).wrapping_mul(0x100_0000_01b3) } Some((h | 1 << 63) & !1) }
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Clip { pub id: Id, pub track: usize, pub start: f32, pub len: f32, pub kind: ClipKind, /// Steps skipped at the start of a pattern or automation clip.
    #[serde(default, skip_serializing_if = "zero")] pub off: f32, #[serde(default, skip_serializing_if = "off")] pub mute: bool, /// Recordings made in one go share this number, so the best parts of each can be picked.
    #[serde(default, skip_serializing_if = "none")] pub take: Id }
/// One slot of the Jam grid.
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq)] pub struct Cell { pub col: u8, pub row: u8, pub kind: ClipKind }
pub const CLIP: Clip = Clip { id: 0, track: 0, start: 0., len: 16., kind: ClipKind::Pattern(0), off: 0., mute: false, take: 0 };

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq)]
pub enum Target { Tempo, InsertVol(u8), InsertPan(u8), ChanVol(Id), ChanPan(Id), ChanParam(Id, u8), FxMix(u8, Id), FxParam(u8, Id, u8), /// A knob inside a plugin: the sound or effect it belongs to, and the plugin's own number for the knob.
    PlugParam(Id, u32) }
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Auto { pub id: Id, pub name: String, pub color: u32, pub target: Target, pub pts: Vec<(f32, f32)> }
impl Auto {
    pub fn at(&self, x: f32) -> f32 {
        let i = self.pts.partition_point(|p| p.0 <= x);
        if i == 0 { return self.pts.first().map_or(0.5, |p| p.1) }
        if i == self.pts.len() { return self.pts[i - 1].1 }
        let (a, b) = (self.pts[i - 1], self.pts[i]);
        a.1 + (b.1 - a.1) * ((x - a.0) / (b.0 - a.0).max(1e-4))
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SampleRef { pub id: Id, pub name: String, pub path: String, #[serde(default)] pub color: Option<u32> }

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Project {
    pub v: u32, pub name: String, pub bpm: f32, pub swing: f32, pub channels: Vec<Channel>, pub patterns: Vec<Arc<Pattern>>, pub clips: Vec<Clip>, pub track_names: Vec<String>, pub track_mute: Vec<bool>,
    pub mixer: Vec<Insert>, pub autos: Vec<Arc<Auto>>, pub samples: Vec<SampleRef>, pub cur: Id, pub next: Id, pub loop_on: bool, pub loop_a: f32, pub loop_b: f32, #[serde(default)] pub markers: Vec<(f32, String)>, #[serde(default)] pub track_color: Vec<Option<u32>>, #[serde(default)] pub jam: Vec<Cell>, #[serde(default)] pub scenes: Vec<String>,
}

impl Project {
    pub fn new(name: &str, bpm: f32) -> Self {
        let mut p = Project { v: 2, name: name.into(), bpm, swing: 0., channels: vec![], patterns: vec![], clips: vec![], track_names: vec![], track_mute: vec![], mixer: vec![], autos: vec![], samples: vec![], cur: 0, next: 1, loop_on: false, loop_a: 0., loop_b: 64., markers: vec![], track_color: vec![None; PL_TRACKS], jam: vec![], scenes: vec![] };
        p.track_names = (1..=PL_TRACKS).map(|i| format!("Track {i}")).collect();
        p.track_mute = vec![false; PL_TRACKS];
        p.mixer = (0..INSERTS).map(|i| Insert { name: if i == 0 { "Master".into() } else { format!("Insert {i}") }, vol: 0.8, pan: 0., mute: false, solo: false, out: 0, fx: vec![], color: None, sends: vec![] }).collect();
        let lim = p.new_fx(FxKind::Limiter); p.mixer[0].fx.push(lim);
        let id = p.id(); p.patterns.push(Arc::new(Pattern { id, name: "Pattern 1".into(), len: 16, color: 0, notes: BTreeMap::new() })); p.cur = id;
        p
    }
    pub fn id(&mut self) -> Id { self.next += 1; self.next }
    pub fn new_fx(&mut self, kind: FxKind) -> Fx { let mut p = [0.; FN]; for (i, s) in kind.specs().iter().enumerate() { p[i] = s.def } Fx { id: self.id(), kind, on: true, mix: kind.def_mix(), p, plugin: None } }
    pub fn pat(&self, id: Id) -> Option<&Arc<Pattern>> { self.patterns.iter().find(|p| p.id == id) }
    pub fn cur_pat(&self) -> &Arc<Pattern> { self.pat(self.cur).unwrap_or(&self.patterns[0]) }
    pub fn cur_mut(&mut self) -> &mut Pattern { let i = self.patterns.iter().position(|p| p.id == self.cur).unwrap_or(0); Arc::make_mut(&mut self.patterns[i]) }
    pub fn cell(&self, col: usize, row: usize) -> Option<ClipKind> { self.jam.iter().find(|c| c.col as usize == col && c.row as usize == row).map(|c| c.kind) }
    pub fn song_len(&self) -> f32 { self.clips.iter().map(|c| c.start + c.len).fold(16., f32::max) }
    pub fn free_insert(&self) -> u8 { (1..INSERTS as u8).find(|i| self.channels.iter().all(|c| c.insert != *i) && self.mixer[*i as usize].fx.is_empty() && self.mixer[*i as usize].name.starts_with("Insert")).unwrap_or(0) }
    pub fn target_spec(&self, t: Target) -> Option<(Spec, String)> {
        let vol = Spec { name: "Volume", min: 0., max: 1.25, def: 0.8, unit: Unit::Pct, log: false };
        let pan = Spec { name: "Pan", min: -1., max: 1., def: 0., unit: Unit::Pan, log: false };
        let ch = |id: Id| self.channels.iter().find(|c| c.id == id);
        Some(match t {
            Target::Tempo => (Spec { name: "Tempo", min: 40., max: 240., def: 120., unit: Unit::Num, log: false }, "Song".into()),
            Target::InsertVol(i) => (vol, self.mixer.get(i as usize)?.name.clone()), Target::InsertPan(i) => (pan, self.mixer.get(i as usize)?.name.clone()),
            Target::ChanVol(c) => (vol, ch(c)?.name.clone()), Target::ChanPan(c) => (pan, ch(c)?.name.clone()),
            Target::ChanParam(c, i) => { let c = ch(c)?; (*c.inst.specs().get(i as usize)?, c.name.clone()) }
            Target::FxMix(t, f) => { let m = self.mixer.get(t as usize)?; let f = m.fx.iter().find(|x| x.id == f)?; (Spec { name: "Mix", min: 0., max: 1., def: 1., unit: Unit::Pct, log: false }, format!("{} {}", m.name, f.kind.name())) }
            Target::PlugParam(id, _) => { let n = self.channels.iter().find(|c| c.id == id).and_then(|c| c.plugin.as_ref()).or_else(|| self.mixer.iter().flat_map(|m| &m.fx).find(|f| f.id == id).and_then(|f| f.plugin.as_ref()))?; (Spec { name: "Knob", min: 0., max: 1., def: 0.5, unit: Unit::Pct, log: false }, n.name.clone()) }
            Target::FxParam(t, f, i) => { let m = self.mixer.get(t as usize)?; let f = m.fx.iter().find(|x| x.id == f)?; (*f.kind.specs().get(i as usize)?, format!("{} {}", m.name, f.kind.name())) }
        })
    }
    pub fn target_value(&self, t: Target) -> f32 {
        let ch = |id: Id| self.channels.iter().find(|c| c.id == id); let fx = |t: u8, f: Id| self.mixer.get(t as usize).and_then(|m| m.fx.iter().find(|x| x.id == f));
        match t { Target::PlugParam(..) => 0.5, Target::Tempo => self.bpm, Target::InsertVol(i) => self.mixer[i as usize].vol, Target::InsertPan(i) => self.mixer[i as usize].pan, Target::ChanVol(c) => ch(c).map_or(0.8, |c| c.vol), Target::ChanPan(c) => ch(c).map_or(0., |c| c.pan),
            Target::ChanParam(c, i) => ch(c).map_or(0., |c| c.p[i as usize]), Target::FxMix(t, f) => fx(t, f).map_or(1., |f| f.mix), Target::FxParam(t, f, i) => fx(t, f).map_or(0., |f| f.p[i as usize]) }
    }
    /// Projects can come from other people, so every value is forced into range before use.
    pub fn sanitize(mut self) -> Result<Self, String> {
        let f = |v: f32, a: f32, b: f32, d: f32| if v.is_finite() { v.clamp(a, b) } else { d };
        let cut = |s: &mut String| if s.chars().count() > 60 { *s = s.chars().take(60).collect() };
        cut(&mut self.name); self.bpm = f(self.bpm, 40., 240., 120.); self.swing = f(self.swing, 0., 1., 0.);
        self.channels.truncate(MAX_CH); self.patterns.truncate(500); self.clips.truncate(5000); self.autos.truncate(500); self.samples.truncate(500); for s in &mut self.samples { cut(&mut s.name) }
        for c in &mut self.channels { cut(&mut c.name); c.color = color_ok(c.color); c.vol = f(c.vol, 0., 1.25, 0.8); c.pan = f(c.pan, -1., 1., 0.); c.insert = c.insert.min(INSERTS as u8 - 1); for (i, s) in c.inst.specs().iter().enumerate() { c.p[i] = s.clean(c.p[i]) } }
        if self.patterns.is_empty() { return Err("The project has no patterns.".into()) }
        for p in &mut self.patterns { let p = Arc::make_mut(p); cut(&mut p.name); p.color = color_ok(p.color); p.len = p.len.clamp(1, 512); let len = p.len as f32;
            for n in p.notes.values_mut() { n.truncate(8000); for n in n.iter_mut() { n.s = f(n.s, 0., len - 0.125, 0.); n.l = f(n.l, 0.125, 512., 1.); n.p = n.p.min(127); n.v = f(n.v, 0.02, 1., 0.8); n.pan = f(n.pan, -1., 1., 0.) } } }
        for a in &mut self.autos { let a = Arc::make_mut(a); cut(&mut a.name); a.color = color_ok(a.color); a.pts.truncate(2000); for p in &mut a.pts { p.0 = f(p.0, 0., 8192., 0.); p.1 = f(p.1, 0., 1., 0.5) } a.pts.sort_by(|a, b| a.0.total_cmp(&b.0)); }
        let (pi, ai, si): (Vec<Id>, Vec<Id>, Vec<Id>) = (self.patterns.iter().map(|p| p.id).collect(), self.autos.iter().map(|p| p.id).collect(), self.samples.iter().map(|p| p.id).collect());
        self.clips.retain(|c| match c.kind { ClipKind::Pattern(i) => pi.contains(&i), ClipKind::Auto(i) => ai.contains(&i), ClipKind::Audio { smp, .. } => si.contains(&smp) });
        for c in &mut self.clips { c.track = c.track.min(PL_TRACKS - 1); c.start = f(c.start, 0., 16384., 0.); c.len = f(c.len, 0.25, 8192., 16.); c.off = f(c.off, 0., 8192., 0.); if let ClipKind::Audio { offset, gain, insert, x, .. } = &mut c.kind { x.fit = f(x.fit, 0., 300., 0.); if x.fit < 30. { x.fit = 0. } x.pitch = f(x.pitch, -24., 24., 0.); x.fin = f(x.fin, 0., 8192., 0.); x.fout = f(x.fout, 0., 8192., 0.); *offset = f(*offset, 0., 36000., 0.); *gain = f(*gain, 0., 4., 1.); *insert = (*insert).min(INSERTS as u8 - 1) } }
        self.jam.retain(|c| (c.col as usize) < JAM_COLS && (c.row as usize) < JAM_ROWS && match c.kind { ClipKind::Pattern(i) => pi.contains(&i), ClipKind::Audio { smp, .. } => si.contains(&smp), _ => false }); self.jam.truncate(JAM_COLS * JAM_ROWS); let mut seen = [[false; JAM_ROWS]; JAM_COLS]; self.jam.retain(|c| !std::mem::replace(&mut seen[c.col as usize][c.row as usize], true));
        for c in &mut self.jam { if let ClipKind::Audio { offset, gain, insert, x, .. } = &mut c.kind { *offset = f(*offset, 0., 36000., 0.); *gain = f(*gain, 0., 4., 1.); *insert = (*insert).min(INSERTS as u8 - 1); x.fit = f(x.fit, 0., 300., 0.); if x.fit < 30. { x.fit = 0. } x.pitch = f(x.pitch, -24., 24., 0.); x.fin = 0.; x.fout = 0. } } self.scenes.truncate(JAM_ROWS); self.scenes.iter_mut().for_each(cut);
        let base = Project::new("x", 120.); self.mixer.truncate(INSERTS); while self.mixer.len() < INSERTS { self.mixer.push(base.mixer[self.mixer.len()].clone()) }
        for x in &mut self.samples { x.color = x.color.map(color_ok) } for (i, m) in self.mixer.iter_mut().enumerate() { m.color = m.color.map(color_ok); cut(&mut m.name); m.vol = f(m.vol, 0., 1.25, 0.8); m.pan = f(m.pan, -1., 1., 0.); if m.out as usize <= i || m.out as usize >= INSERTS { m.out = 0 } m.sends.retain(|s| s.0 as usize > i && (s.0 as usize) < INSERTS && i > 0 && s.1.is_finite()); m.sends.truncate(8); for s in &mut m.sends { s.1 = s.1.clamp(0., 1.25) } m.fx.truncate(10);
            for x in &mut m.fx { x.mix = f(x.mix, 0., 1., 1.); for (i, s) in x.kind.specs().iter().enumerate() { x.p[i] = s.clean(x.p[i]) } } }
        self.track_names.truncate(PL_TRACKS); while self.track_names.len() < PL_TRACKS { let n = self.track_names.len() + 1; self.track_names.push(format!("Track {n}")) } self.track_color.resize(PL_TRACKS, None); for c in &mut self.track_color { *c = c.map(color_ok) } self.markers.truncate(200); for m in &mut self.markers { m.0 = f(m.0, 0., 16384., 0.); cut(&mut m.1) } self.markers.sort_by(|a, b| a.0.total_cmp(&b.0)); self.track_names.iter_mut().for_each(cut); self.track_mute.resize(PL_TRACKS, false);
        if !pi.contains(&self.cur) { self.cur = pi[0] }
        self.loop_a = f(self.loop_a, 0., 16384., 0.); self.loop_b = f(self.loop_b, self.loop_a + 1., 16400., self.loop_a + 16.);
        let top = self.channels.iter().map(|c| c.id).chain(pi).chain(ai).chain(si).chain(self.clips.iter().map(|c| c.id)).chain(self.mixer.iter().flat_map(|m| m.fx.iter().map(|f| f.id))).max().unwrap_or(1);
        self.next = self.next.max(top); if self.next > u64::MAX / 2 { return Err("The project has invalid ids.".into()) }
        Ok(self)
    }
}
