//! Real instruments: sampled pianos, guitars, strings, brass and drum kits from Fluid R3 (MIT license).
//! The pack is built into the app and unpacked only when a song first uses it.
use crate::{dsp::*, model::*, vst::PEvent};
use rustysynth::{SoundFont, Synthesizer, SynthesizerSettings};
use std::sync::{Arc, OnceLock};

pub static NAMES: &[&str] = &["Grand Piano", "Bright Piano", "Rhodes", "DX Piano", "Harpsichord", "Glockenspiel", "Vibraphone", "Marimba", "Drawbar Organ", "Church Organ", "Accordion", "Harmonica", "Nylon Guitar", "Steel Guitar", "Jazz Guitar", "Clean Guitar", "Overdrive Guitar", "Distortion Guitar", "Upright Bass", "Finger Bass", "Pick Bass", "Fretless Bass", "Slap Bass", "Violin", "Cello", "Pizzicato", "Harp", "Timpani", "Strings", "Choir", "Orchestra Hit", "Trumpet", "Trombone", "French Horns", "Brass", "Alto Sax", "Tenor Sax", "Oboe", "Clarinet", "Flute", "Pan Flute", "Sitar", "Banjo", "Koto", "Kalimba", "Steel Drums", "Studio Kit", "Power Kit", "Analog Kit", "Brush Kit"];
const PRESET: [(u8, u8); 50] = [(0, 0), (0, 1), (0, 4), (0, 5), (0, 6), (0, 9), (0, 11), (0, 12), (0, 16), (0, 19), (0, 21), (0, 22), (0, 24), (0, 25), (0, 26), (0, 27), (0, 29), (0, 30), (0, 32), (0, 33), (0, 34), (0, 35), (0, 36), (0, 40), (0, 42), (0, 45), (0, 46), (0, 47), (0, 48), (0, 52), (0, 55), (0, 56), (0, 57), (0, 60), (0, 61), (0, 65), (0, 66), (0, 68), (0, 71), (0, 73), (0, 75), (0, 104), (0, 105), (0, 107), (0, 108), (0, 114), (128, 0), (128, 16), (128, 25), (128, 40)];
/// For kits: play the whole kit from the piano roll, or one drum on every note.
pub static PARTS: &[&str] = &["All of it", "Kick", "Snare", "Side stick", "Clap", "Closed hat", "Pedal hat", "Open hat", "Low tom", "Mid tom", "High tom", "Crash", "Ride", "Tambourine", "Cowbell"];
const PART: [u8; 15] = [0, 36, 38, 37, 39, 42, 44, 46, 45, 47, 50, 49, 51, 54, 56];
pub fn is_kit(i: f32) -> bool { i >= 46. }
/// Drum names for the piano roll when a whole kit is playing.
pub fn drum_name(k: i32) -> Option<&'static str> { Some(match k { 35 => "Kick 2", 36 => "Kick", 37 => "Stick", 38 => "Snare", 39 => "Clap", 40 => "Snare 2", 41 => "Floor tom", 42 => "Hat", 43 => "Tom 1", 44 => "Pedal hat", 45 => "Tom 2", 46 => "Open hat", 47 => "Tom 3", 48 => "Tom 4", 49 => "Crash", 50 => "Tom 5", 51 => "Ride", 52 => "China", 53 => "Ride bell", 54 => "Tamb", 55 => "Splash", 56 => "Cowbell", 57 => "Crash 2", 59 => "Ride 2", 60 => "Kick", 61 => "Bongo lo", 62 => "Conga", 64 => "Conga lo", 69 => "Cabasa", 70 => "Maracas", 75 => "Claves", _ => return None }) }

static FONT: OnceLock<Option<Arc<SoundFont>>> = OnceLock::new();
pub fn loaded() -> bool { FONT.get().is_some() }
/// Unpacks the instruments. Takes about a second the first time, so the app calls it early on another thread.
pub fn font() -> Option<Arc<SoundFont>> { FONT.get_or_init(|| unpack(include_bytes!("../assets/real.pack")).ok().map(Arc::new)).clone() }
pub fn unpack(d: &'static [u8]) -> Result<SoundFont, String> {
    use symphonia::core::{codecs::audio::AudioDecoderOptions, formats::{probe::Hint, TrackType}, io::MediaSourceStream};
    if d.len() < 16 || &d[..4] != b"GLP1" { return Err("bad pack".into()) } let u = |i: usize| u32::from_le_bytes(d[i..i + 4].try_into().unwrap()) as usize; let (frames, a, b) = (u(4), u(8), u(12)); let (info, rest) = d[16..].split_at(a); let (pdta, ogg) = rest.split_at(b); let e = |x: &dyn std::fmt::Display| x.to_string();
    let mut h = Hint::new(); h.with_extension("ogg"); let mut fm = symphonia::default::get_probe().probe(&h, MediaSourceStream::new(Box::new(std::io::Cursor::new(ogg)), Default::default()), Default::default(), Default::default()).map_err(|x| e(&x))?; let t = fm.default_track(TrackType::Audio).ok_or("no track")?; let mut dec = symphonia::default::get_codecs().make_audio_decoder(t.codec_params.as_ref().and_then(|c| c.audio()).ok_or("no codec")?, &AudioDecoderOptions::default()).map_err(|x| e(&x))?;
    let n = frames * 2; let mut o: Vec<u8> = Vec::with_capacity(n + a + b + 64); let list = |o: &mut Vec<u8>, id: &[u8], n: usize| { o.extend(id); o.extend((n as u32).to_le_bytes()) };
    list(&mut o, b"RIFF", 4 + a + 8 + 4 + 8 + n + b); o.extend(b"sfbk"); o.extend(info); list(&mut o, b"LIST", 4 + 8 + n); o.extend(b"sdta"); list(&mut o, b"smpl", n); let end = o.len() + n; let mut buf: Vec<i16> = vec![];
    while let Ok(Some(pk)) = fm.next_packet() { if let Ok(x) = dec.decode(&pk) { buf.resize(x.samples_interleaved(), 0); x.copy_to_slice_interleaved(&mut buf); for s in &buf { if o.len() < end { o.extend(s.to_le_bytes()) } } } } if std::env::var_os("FONT_LOG").is_some() { println!("missing {} frames", (end - o.len()) / 2) } o.resize(end, 0); o.extend(pdta); SoundFont::new(&mut std::io::Cursor::new(o)).map_err(|x| e(&x))
}

pub struct RealRt { s: Synthesizer, cur: i32, pedal: bool, idle: f32, sr: f32, lp: [Svf; 2], on: [u8; 128] }
impl RealRt {
    pub fn new(sr: f32) -> Option<Self> { let f = font()?; let mut c = SynthesizerSettings::new(sr as i32); c.enable_reverb_and_chorus = false; c.block_size = 64; c.maximum_polyphony = 64; let s = Synthesizer::new(&f, &c).ok()?; Some(RealRt { s, cur: -1, pedal: false, idle: 9., sr, lp: Default::default(), on: [0; 128] }) }
    pub fn process(&mut self, l: &mut [f32], r: &mut [f32], ev: &[PEvent], p: &[f32; PN]) {
        let i = (p[0] as i32).clamp(0, 49); let kit = is_kit(p[0]); let ch = if kit { 9 } else { 0 };
        if i != self.cur { self.s.note_off_all(false); self.on = [0; 128]; self.cur = i; let (b, n) = PRESET[i as usize]; if b == 0 { self.s.process_midi_message(ch, 0xB0, 0, 0) } self.s.process_midi_message(ch, 0xC0, n as i32, 0) }
        let ped = p[5] > 0.5; if ped != self.pedal { self.pedal = ped; self.s.process_midi_message(0, 0xB0, 64, if ped { 127 } else { 0 }) }
        for e in ev { let q = e.pitch as usize & 127; if e.on { let k = if kit && p[1] >= 1. { PART[(p[1] as usize).min(14)] as i32 } else if kit && q == 60 { 36 } else { (q as i32 + if kit { 0 } else { p[2] as i32 }).clamp(0, 127) }; if self.on[q] > 0 { self.s.note_off(ch, self.on[q] as i32 - 1) } self.on[q] = k as u8 + 1; self.s.note_on(ch, k, (e.vel.powf(0.8) * 127.).clamp(1., 127.) as i32); self.idle = 0. } else if self.on[q] > 0 { self.s.note_off(ch, self.on[q] as i32 - 1); self.on[q] = 0 } }
        if self.idle > 2. { l.fill(0.); r.fill(0.); return }
        self.s.render(l, r); let pk = l.iter().chain(r.iter()).fold(0f32, |a, x| a.max(x.abs())); if pk < 1e-5 { self.idle += l.len() as f32 / self.sr } else { self.idle = 0. }
        let co = SvfC::new(p[3], 0.05, self.sr); let (f, dr) = (p[3] < 19500., 1. + p[4] * p[4] * 16.); for (k, b) in [l, r].into_iter().enumerate() { for x in b.iter_mut() { let mut v = *x * 2.4; if p[4] > 0. { v = tanh(v * dr) / (1. + p[4] * 0.8) } if f { v = self.lp[k].run(v, &co).0 } *x = v } }
    }
}
