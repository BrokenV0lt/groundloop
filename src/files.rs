//! Samples, projects, settings and exports.
use crate::{engine::*, model::*, synth::Sample};
use serde::{Deserialize, Serialize};
use std::{collections::HashMap, fs, io::Write, path::{Path, PathBuf}, sync::Arc};

pub type Bank = HashMap<Id, Arc<Sample>>;
pub const AUDIO: [&str; 8] = ["wav", "mp3", "flac", "ogg", "aif", "aiff", "m4a", "aac"];
pub fn is_audio(p: &Path) -> bool { p.extension().and_then(|e| e.to_str()).is_some_and(|e| AUDIO.contains(&e.to_lowercase().as_str())) }

/// Reads an audio file. A damaged file can trip up the decoder, which must not take the app down.
pub fn load_sample(path: &Path) -> Result<Sample, String> { std::panic::catch_unwind(|| read_sample(path)).unwrap_or_else(|_| Err(format!("Couldn't read {}: the file is damaged", path.file_name().unwrap_or_default().to_string_lossy()))) }
fn read_sample(path: &Path) -> Result<Sample, String> {
    use symphonia::core::{codecs::audio::AudioDecoderOptions, errors::Error, formats::{probe::Hint, TrackType}, io::MediaSourceStream};
    let bad = |e: &dyn std::fmt::Display| format!("Couldn't read {}: {e}", path.file_name().unwrap_or_default().to_string_lossy());
    let f = fs::File::open(path).map_err(|e| bad(&e))?; let mut h = Hint::new(); if let Some(e) = path.extension().and_then(|e| e.to_str()) { h.with_extension(e); }
    let mut fm = symphonia::default::get_probe().probe(&h, MediaSourceStream::new(Box::new(f), Default::default()), Default::default(), Default::default()).map_err(|e| bad(&e))?;
    let tr = fm.default_track(TrackType::Audio).ok_or_else(|| bad(&"no audio in the file"))?; let id = tr.id; let cp = tr.codec_params.as_ref().and_then(|c| c.audio()).ok_or_else(|| bad(&"unknown audio type"))?;
    let mut dec = symphonia::default::get_codecs().make_audio_decoder(cp, &AudioDecoderOptions::default()).map_err(|e| bad(&e))?;
    let (mut l, mut r, mut buf, mut sr) = (vec![], vec![], Vec::<f32>::new(), 0f32);
    while let Ok(Some(pk)) = fm.next_packet() {
        if pk.track_id != id { continue }
        match dec.decode(&pk) { Ok(a) => { let ch = a.spec().channels().count().max(1); sr = a.spec().rate() as f32; buf.resize(a.samples_interleaved(), 0.); a.copy_to_slice_interleaved(&mut buf); for f in buf.chunks_exact(ch) { l.push(f[0]); r.push(if ch > 1 { f[1] } else { f[0] }) } }, Err(Error::DecodeError(_)) => (), Err(_) => break }
        if l.len() > 48000 * 60 * 30 { return Err(bad(&"longer than 30 minutes")) }
    }
    if l.is_empty() || sr < 1000. { return Err(bad(&"no audio in the file")) }
    for x in l.iter_mut().chain(r.iter_mut()) { if !x.is_finite() { *x = 0. } }
    Ok(Sample::new(l, r, sr))
}

#[derive(Clone, Copy, PartialEq, Serialize, Deserialize, Debug)] pub enum Bits { B16, B24, F32 }
pub fn write_wav(path: &Path, lr: &[f32], sr: u32, bits: Bits) -> std::io::Result<()> {
    let bps = match bits { Bits::B16 => 2, Bits::B24 => 3, Bits::F32 => 4u32 }; let n = lr.len() as u32 * bps; let mut f = std::io::BufWriter::new(fs::File::create(path)?);
    f.write_all(b"RIFF")?; f.write_all(&(36 + n).to_le_bytes())?; f.write_all(b"WAVEfmt ")?; f.write_all(&16u32.to_le_bytes())?; f.write_all(&(if bits == Bits::F32 { 3u16 } else { 1 }).to_le_bytes())?; f.write_all(&2u16.to_le_bytes())?; f.write_all(&sr.to_le_bytes())?; f.write_all(&(sr * 2 * bps).to_le_bytes())?; f.write_all(&(2 * bps as u16).to_le_bytes())?; f.write_all(&(bps as u16 * 8).to_le_bytes())?; f.write_all(b"data")?; f.write_all(&n.to_le_bytes())?;
    let mut rng = 12345u32; for x in lr { let x = x.clamp(-1., 1.); match bits { Bits::B16 => { let d = (crate::dsp::noise(&mut rng) + crate::dsp::noise(&mut rng)) * 0.5; f.write_all(&(((x * 32766.) + d).round() as i16).to_le_bytes())? } Bits::B24 => f.write_all(&((x * 8_388_607.) as i32).to_le_bytes()[..3])?, Bits::F32 => f.write_all(&x.to_le_bytes())? } }
    f.flush()
}

/// Writes an MP3 at a fixed number of kilobits per second.
pub fn write_mp3(path: &Path, lr: &[f32], sr: u32, kbps: u32, title: &str) -> Result<(), String> {
    use mp3lame_encoder::*; let e = |x: &dyn std::fmt::Display| format!("Couldn't make the MP3: {x}"); let rate = match kbps { 128 => Bitrate::Kbps128, 192 => Bitrate::Kbps192, 256 => Bitrate::Kbps256, _ => Bitrate::Kbps320 };
    let mut b = Builder::new().ok_or("Couldn't make the MP3.")?; b.set_num_channels(2).map_err(|x| e(&x))?; b.set_sample_rate(sr).map_err(|x| e(&x))?; b.set_brate(rate).map_err(|x| e(&x))?; b.set_quality(Quality::Best).map_err(|x| e(&x))?; let t = title.as_bytes(); let _ = b.set_id3_tag(Id3Tag { title: t, artist: &[], album: &[], album_art: &[], year: &[], comment: &[] });
    let mut enc = b.build().map_err(|x| e(&x))?; let mut o: Vec<u8> = Vec::new();
    for c in lr.chunks(1152 * 2 * 64) { let c: Vec<f32> = c.iter().map(|x| x.clamp(-1., 1.)).collect(); o.reserve(max_required_buffer_size(c.len() / 2)); enc.encode_to_vec(InterleavedPcm(&c), &mut o).map_err(|x| e(&x))?; }
    o.reserve(7200); enc.flush_to_vec::<FlushNoGap>(&mut o).map_err(|x| e(&x))?; fs::write(path, o).map_err(|x| e(&x))
}

/// Builds everything a project needs from the engine: samples, effects and plugins.
pub fn setup(e: &mut Engine, p: &Project, bank: &Bank, sr: f32) -> Vec<(Id, crate::vst::Host)> {
    let mut hosts = vec![];
    for s in &p.samples { if let Some(b) = bank.get(&s.id) { e.apply(Cmd::Sample(s.id, b.clone())) } }
    let mut load = |id: Id, r: &Option<PluginRef>| r.as_ref().and_then(|r| crate::vst::load(r, sr).ok()).map(|(h, rt)| { hosts.push((id, h)); rt });
    for f in p.mixer.iter().flat_map(|m| &m.fx) { let pl = load(f.id, &f.plugin); e.apply(Cmd::Fx(Box::new(crate::dsp::FxRt::new(f.id, f.kind, sr, pl)))) }
    for c in &p.channels { if let Some(rt) = load(c.id, &c.plugin) { e.apply(Cmd::Plug(c.id, Rt::Vst(rt))) } if c.inst == Inst::Real { if let Some(rt) = crate::real::RealRt::new(sr) { e.apply(Cmd::Plug(c.id, Rt::Real(Box::new(rt)))) } } }
    let lat: HashMap<Id, usize> = hosts.iter().map(|h: &(Id, crate::vst::Host)| (h.0, h.1.latency())).collect(); e.apply(Cmd::Pdc(Pdc::new(&plan(p, sr, |i| lat.get(&i).copied().unwrap_or(0))))); for (k, _, _) in fits(p) { if let Some(b) = bank.get(&k) { e.apply(Cmd::Sample(k, b.clone())) } }
    hosts
}
/// The stretched copies a song needs: id, sample, and how to stretch it.
pub fn fits(p: &Project) -> Vec<(Id, Id, ClipFx)> { let mut o: Vec<(Id, Id, ClipFx)> = vec![]; for c in p.clips.iter().map(|c| c.kind).chain(p.jam.iter().map(|c| c.kind)) { if let ClipKind::Audio { smp, x, .. } = c { if let Some(k) = x.key(smp, p.bpm) { if !o.iter().any(|y| y.0 == k) { o.push((k, smp, x)) } } } } o }
/// Renders faster than real time. `stem` renders only one mixer insert.
pub fn render(p: &Project, bank: &Bank, sr: f32, song: bool, stem: Option<usize>, mut tick: impl FnMut(f32) -> bool) -> Option<Vec<f32>> {
    let mut p = p.clone(); p.loop_on = false; if let Some(t) = stem { for (i, m) in p.mixer.iter_mut().enumerate() { m.solo = i == t } p.mixer[0].fx.clear() }
    let mut bank = bank.clone(); let bank = &mut bank; if song { for (k, s, x) in fits(&p) { if !bank.contains_key(&k) { if let Some(b) = bank.get(&s) { let n = crate::stretch::stretch(b, x.ratio(p.bpm), x.pitch); bank.insert(k, Arc::new(n)); } } } }
    let mut e = Engine::new(sr, Arc::new(p.clone()), Shared::new()); e.offline = true; let _hosts = setup(&mut e, &p, bank, sr); let late = e.latency(); e.apply(Cmd::Song(song)); e.apply(Cmd::Play(0.)); let end = e.length();
    let mut out = Vec::with_capacity((end as f32 * stepf(p.bpm, sr)) as usize * 2 + 400_000); let mut b = [0f32; 1024]; let mut n = 0;
    while e.pos < end && out.len() < 48000 * 2 * 3600 { let left = ((end - e.pos) * stepf(p.bpm, sr) as f64).ceil() as usize; let k = left.clamp(1, 512) * 2; e.process(&mut b[..k]); out.extend_from_slice(&b[..k]); n += 1; if n % 64 == 0 && !tick((e.pos / end) as f32) { return None } }
    e.playing = false; for i in 0..((12. * sr) as usize + late) / 512 { e.process(&mut b); out.extend_from_slice(&b); if i * 512 > late && b.iter().all(|x| x.abs() < 1e-4) { break } }
    // Plugins that work ahead make everything come out late. Cut that off so the song starts on time.
    out.drain(..(late * 2).min(out.len())); Some(out)
}

pub fn midi(p: &Project, song: bool) -> Vec<u8> {
    const T: f32 = 120.; let cp = p.cur_pat(); let clips: Vec<(f32, f32, &Pattern)> = if song { p.clips.iter().filter_map(|c| if let ClipKind::Pattern(i) = c.kind { p.pat(i).map(|x| (c.start, c.len, x.as_ref())) } else { None }).collect() } else { vec![(0., cp.len as f32, cp.as_ref())] };
    let vlq = |mut n: u32, o: &mut Vec<u8>| { let mut b = vec![(n & 127) as u8]; while { n >>= 7; n > 0 } { b.insert(0, (n & 127) as u8 | 128) } o.extend(b) };
    let mut tr: Vec<Vec<u8>> = vec![]; let us = (6e7 / p.bpm) as u32; let mut t0 = vec![0, 255, 81, 3]; t0.extend(&us.to_be_bytes()[1..]); tr.push(t0);
    for c in &p.channels {
        let mut ev: Vec<(u32, u8, u8, u8)> = vec![]; for (st, len, pt) in &clips { let Some(ns) = pt.notes.get(&c.id) else { continue }; let mut k = 0.; while k < *len { for n in ns { let t = k + n.s; if t < *len { let l = n.l.min(len - t); ev.push((((st + t) * T) as u32, 1, n.p, ((n.v * 127.) as u8).max(1))); ev.push((((st + t + l) * T) as u32 - 1, 0, n.p, 0)) } } k += pt.len as f32 } }
        if ev.is_empty() { continue } ev.sort(); let nm: Vec<u8> = c.name.bytes().take(60).collect(); let mut d = vec![0, 255, 3, nm.len() as u8]; d.extend(nm); let mut last = 0; for (t, on, k, v) in ev { vlq(t - last, &mut d); last = t; d.extend([if on == 1 { 0x90 } else { 0x80 }, k, v]) } tr.push(d);
    }
    let mut o = b"MThd\0\0\0\x06\0\x01".to_vec(); o.extend((tr.len() as u16).to_be_bytes()); o.extend(480u16.to_be_bytes()); for mut t in tr { t.extend([0, 255, 47, 0]); o.extend(b"MTrk"); o.extend((t.len() as u32).to_be_bytes()); o.extend(t) } o
}

fn safe(s: &str) -> String { let t: String = s.chars().filter(|c| c.is_alphanumeric() || " ._-".contains(*c)).collect(); let t = t.trim().trim_matches('.').to_string(); if t.is_empty() { "Untitled".into() } else { t } }
pub fn safe_name(s: &str) -> String { safe(s) }
fn write_atomic(path: &Path, d: &[u8]) -> std::io::Result<()> { let t = path.with_extension("tmp"); { let mut f = fs::File::create(&t)?; f.write_all(d)?; f.sync_all()? } fs::rename(t, path) }
/// Saves the project and copies its samples into a folder beside it, so the pair can be moved or shared.
pub fn save_project(p: &mut Project, path: &Path) -> Result<(), String> {
    let e = |e: std::io::Error| format!("Couldn't save: {e}"); let dir = path.parent().unwrap_or(Path::new(".")); let sub = format!("{} samples", path.file_stem().unwrap_or_default().to_string_lossy()); let mut out = p.clone();
    for (i, s) in p.samples.iter_mut().enumerate() { let src = PathBuf::from(&s.path); if !src.is_file() { continue } let folder = dir.join(&sub); if src.parent() != Some(&folder) { fs::create_dir_all(&folder).map_err(e)?; let ext = src.extension().unwrap_or_default().to_string_lossy().to_string(); let dst = folder.join(format!("{}-{}.{ext}", safe(&s.name), s.id)); if !dst.exists() { fs::copy(&src, &dst).map_err(e)?; } s.path = dst.to_string_lossy().into() } out.samples[i].path = format!("{sub}/{}", Path::new(&s.path).file_name().unwrap_or_default().to_string_lossy()) }
    write_atomic(path, &serde_json::to_vec(&out).map_err(|e| e.to_string())?).map_err(e)
}
/// Network addresses. A song from someone else must not make this PC contact their server.
fn remote(p: &str) -> bool { let b: Vec<char> = p.trim_start().chars().take(2).map(|c| if c == '/' { '\\' } else { c }).collect(); b == ['\\', '\\'] || p.contains("://") }
pub fn load_project(path: &Path) -> Result<(Project, Bank, Vec<String>), String> {
    if fs::metadata(path).map_err(|e| format!("Couldn't open the file: {e}"))?.len() > 64 << 20 { return Err("That file is too big to be a project.".into()) }
    let d = fs::read(path).map_err(|e| format!("Couldn't open the file: {e}"))?; let mut p: Project = serde_json::from_slice(&d).map_err(|_| "That isn't a Groundloop project.".to_string())?; let dir = path.parent().unwrap_or(Path::new(".")); p = p.sanitize()?; let (bank, missing) = read_samples(&mut p, dir); Ok((p, bank, missing))
}
/// Reads the audio files a song uses. Returns them with the names of any that are missing.
pub fn read_samples(p: &mut Project, dir: &Path) -> (Bank, Vec<String>) {
    let mut bank = Bank::new(); let mut missing = vec![];
    let mut secs = 0.; for s in &mut p.samples { if remote(&s.path) { s.path.clear(); missing.push(s.name.clone()); continue } let q = PathBuf::from(&s.path); let q = if q.is_absolute() { q } else { dir.join(q) }; s.path = q.to_string_lossy().into(); if !is_audio(&q) { missing.push(s.name.clone()); continue } if secs > 3. * 3600. { missing.push(s.name.clone()); continue } match load_sample(&q) { Ok(x) => { secs += x.secs(); bank.insert(s.id, Arc::new(x)); } Err(_) => missing.push(s.name.clone()) } }
    (bank, missing)
}

#[derive(Clone, Serialize, Deserialize, Debug)] #[serde(default)]
pub struct Settings {
    pub out_dev: String, pub in_dev: String, pub buffer: u32, pub rate: u32, pub monitor: bool, /// The ASIO driver in use, or empty for Windows audio.
    pub driver: String, /// 0 is automatic, 1 and up one input, 101 and up a stereo pair.
    pub in_ch: u8, /// Moves recordings earlier (or later) by this many milliseconds.
    pub rec_ms: f32, pub midi_in: String, pub velocity: bool, pub typing: bool, pub rec_snap: f32, pub count_in: u32, pub rec_metro: bool, pub metro: bool,
    pub theme: usize, pub scale: f32, pub glow: bool, pub fps: u32, pub autosave: bool, pub autosave_min: u32, pub folders: Vec<String>, pub vst_folders: Vec<String>, pub bits: Bits, pub exp_rate: u32, pub rest: bool, pub voices: u32, pub pause_min: bool, pub plugins: Vec<crate::vst::PlugInfo>, pub recent: Vec<String>, pub welcomed: bool, pub look: crate::look::Look, pub scanned: String, pub check_updates: bool, pub start: String, /// Where songs are kept, or empty for the usual folder.
    pub projects: String, pub lay: Layout, pub clock: bool, /// Kilobits per second for MP3 exports.
    pub mp3: u32,
}
impl Default for Settings { fn default() -> Self { Settings { out_dev: String::new(), in_dev: String::new(), buffer: 960, rate: 48000, monitor: false, driver: String::new(), in_ch: 0, rec_ms: 0., midi_in: String::new(), velocity: true, typing: true, rec_snap: 1., count_in: 1, rec_metro: true, metro: false, theme: 0, scale: 1., glow: true, fps: 60, autosave: true, autosave_min: 2, folders: vec![], vst_folders: vec![], bits: Bits::B24, exp_rate: 48000, rest: true, voices: 256, pause_min: true, plugins: vec![], recent: vec![], welcomed: false, look: Default::default(), scanned: String::new(), check_updates: true, start: "Blank".into(), projects: String::new(), lay: Layout::default(), clock: false, mp3: 320 } } }
/// How the window is arranged. `space` is Studio, Write, Mix or Arrange; `split` is the song's share of the height in each.
#[derive(Clone, Serialize, Deserialize, Debug)] #[serde(default)] pub struct Layout { pub space: u8, pub split: [f32; 4], pub across: f32, pub lib: bool, pub picker: bool }
impl Default for Layout { fn default() -> Self { Layout { space: 0, split: [0.45, 0.3, 0., 1.], across: 0.54, lib: true, picker: true } } }
/// The settings folder. The first time, it brings over settings and backups from Voltage Studio, the app's old name.
pub fn data_dir() -> PathBuf {
    if let Some(d) = std::env::var_os("VS_DATA") { let b = PathBuf::from(d); let _ = fs::create_dir_all(&b); return b } let root = if cfg!(windows) { std::env::var_os("APPDATA").map(PathBuf::from).unwrap_or_default() } else { std::env::temp_dir() }; let (b, old) = (root.join("Groundloop"), root.join("Voltage Studio"));
    if !b.exists() { let _ = fs::create_dir_all(b.join("Backups")); if old.is_dir() { let _ = fs::copy(old.join("settings.json"), b.join("settings.json")); if let Ok(r) = fs::read_dir(old.join("Backups")) { for e in r.flatten() { let _ = fs::copy(e.path(), b.join("Backups").join(e.file_name())); } } } } b
}
pub fn music_dir() -> PathBuf { let b = home().join("Groundloop"); for s in ["Projects", "Recordings", "Exports"] { let _ = fs::create_dir_all(b.join(s)); } b }
fn home() -> PathBuf { std::env::var_os("USERPROFILE").or(std::env::var_os("HOME")).map(PathBuf::from).unwrap_or_default().join("Music") }
/// Where Open starts: the new projects folder, or the old app's one until something is saved in the new one.
pub fn open_dir() -> PathBuf { let n = music_dir().join("Projects"); let old = home().join("Voltage Studio").join("Projects"); let any = |d: &Path| fs::read_dir(d).is_ok_and(|mut r| r.next().is_some()); if !any(&n) && any(&old) { old } else { n } }
/// The plugins that came with the installer.
pub fn bundled() -> Option<PathBuf> { std::env::current_exe().ok()?.parent().map(|d| d.join("Plugins")).filter(|d| d.is_dir()) }
impl Settings {
    pub fn load() -> Self { let mut s: Settings = fs::read(data_dir().join("settings.json")).ok().and_then(|d| serde_json::from_slice(&d).ok()).unwrap_or_default(); s.buffer = s.buffer.clamp(480, 8192); s.rate = s.rate.clamp(44100, 192000); s.exp_rate = s.exp_rate.clamp(44100, 192000); s.scale = if s.scale.is_finite() { s.scale.clamp(0.7, 2.) } else { 1. }; s.fps = s.fps.clamp(15, 240); s.theme = s.theme.min(crate::look::PRESETS.len() - 1); s.look.tidy(); s.voices = s.voices.clamp(16, 512); s.autosave_min = s.autosave_min.clamp(1, 60); s.count_in = s.count_in.min(4); s.recent.truncate(8); s.rec_ms = if s.rec_ms.is_finite() { s.rec_ms.clamp(-300., 300.) } else { 0. }; s.lay.space = s.lay.space.min(3); for (x, d) in s.lay.split.iter_mut().zip(Layout::default().split) { *x = if x.is_finite() { x.clamp(0., 1.) } else { d } } s.lay.across = if s.lay.across.is_finite() { s.lay.across.clamp(0.32, 0.68) } else { 0.54 }; s.mp3 = if [128, 192, 256, 320].contains(&s.mp3) { s.mp3 } else { 320 }; crate::vst::allow(&s.plugins); s }
    pub fn save(&self) { if let Ok(d) = serde_json::to_vec_pretty(self) { let _ = write_atomic(&data_dir().join("settings.json"), &d); } }
}
pub fn backups() -> Vec<PathBuf> { let mut v: Vec<PathBuf> = fs::read_dir(data_dir().join("Backups")).map(|d| d.flatten().map(|e| e.path()).filter(|p| p.file_name().is_some_and(|n| { let n = n.to_string_lossy(); n.starts_with("backup-") && n.ends_with(".volt") })).collect()).unwrap_or_default(); v.sort(); v.reverse(); v }
pub fn backup(p: &Project) -> Result<(), String> {
    let d = data_dir().join("Backups"); fs::create_dir_all(&d).map_err(|e| e.to_string())?; let t = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
    write_atomic(&d.join(format!("backup-{t:012}.volt")), &serde_json::to_vec(p).map_err(|e| e.to_string())?).map_err(|e| e.to_string())?; for old in backups().into_iter().skip(10) { let _ = fs::remove_file(old); } Ok(())
}
/// Keeps the song on disk while it has unsaved changes. The file is removed when the app closes normally, so finding one means it didn't.
/// Each running copy of the app holds a lock on its own file, so two open copies never take each other's songs.
pub struct Rescue { file: PathBuf, lock: Option<fs::File>, tx: Option<std::sync::mpsc::Sender<Option<Box<Rescued>>>>, th: Option<std::thread::JoinHandle<()>> }
#[derive(Serialize, Deserialize)] pub struct Rescued { pub path: Option<PathBuf>, pub project: Project }
impl Rescue {
    pub fn new() -> Self { let d = data_dir().join("Rescue"); let _ = fs::create_dir_all(&d); let id = std::process::id(); let lock = fs::File::create(d.join(format!("{id}.lock"))).ok().filter(|f| f.try_lock().is_ok()); let file = d.join(format!("{id}.volt")); let (tx, rx) = std::sync::mpsc::channel::<Option<Box<Rescued>>>(); let f = file.clone(); let th = std::thread::spawn(move || while let Ok(m) = rx.recv() { match m { Some(r) => { let _ = Rescue::write(&f, &r); } None => { let _ = fs::remove_file(&f); } } }); Rescue { file, lock, tx: Some(tx), th: Some(th) } }
    pub fn file(&self) -> PathBuf { self.file.clone() }
    pub fn write(file: &Path, r: &Rescued) -> Result<(), String> { write_atomic(file, &serde_json::to_vec(r).map_err(|e| e.to_string())?).map_err(|e| e.to_string()) }
    /// Writes on another thread, in order, so the interface never waits for the disk.
    pub fn keep(&self, r: Rescued) { if let Some(t) = &self.tx { let _ = t.send(Some(Box::new(r))); } }
    pub fn clear(&self) { if let Some(t) = &self.tx { let _ = t.send(None); } }
    /// Call when the app closes normally.
    pub fn close(&mut self) { self.tx = None; if let Some(t) = self.th.take() { let _ = t.join(); } self.lock = None; let _ = fs::remove_file(&self.file); let _ = fs::remove_file(self.file.with_extension("lock")); }
    /// Takes over the newest song left behind by a copy of the app that didn't close properly. Older ones become ordinary backups.
    pub fn found() -> Option<(PathBuf, u64)> {
        let d = data_dir().join("Rescue"); let mut o: Vec<(std::time::SystemTime, PathBuf)> = vec![]; let me = std::process::id().to_string();
        for e in fs::read_dir(&d).ok()?.flatten() { let p = e.path(); if p.extension().is_none_or(|x| x != "lock") { continue } let id = p.file_stem()?.to_string_lossy().to_string(); if id == me { continue } if fs::File::open(&p).is_ok_and(|f| f.try_lock().is_err()) { continue } let _ = fs::remove_file(&p); let s = p.with_extension("volt"); if let Ok(t) = fs::metadata(&s).and_then(|m| m.modified()) { o.push((t, s)) } }
        for e in fs::read_dir(&d).ok()?.flatten() { let p = e.path(); if p.extension().is_some_and(|x| x == "found") { if let Ok(t) = fs::metadata(&p).and_then(|m| m.modified()) { o.push((t, p)) } } }
        o.sort(); let (t, p) = o.pop()?; for (_, q) in o { if let Ok(r) = rescued(&q) { let _ = backup(&r.project); } let _ = fs::remove_file(q); }
        let keep = d.join("last.found"); if p != keep { fs::rename(&p, &keep).ok()?; } Some((keep, t.elapsed().map_or(0, |d| d.as_secs())))
    }
}
impl Default for Rescue { fn default() -> Self { Self::new() } }
impl Drop for Rescue { fn drop(&mut self) { self.close() } }
pub fn rescued(f: &Path) -> Result<Rescued, String> { if fs::metadata(f).map_err(|e| e.to_string())?.len() > 64 << 20 { return Err("too big".into()) } serde_json::from_slice(&fs::read(f).map_err(|e| e.to_string())?).map_err(|e| e.to_string()) }

/// Finds .vst3 plugins in the usual folders and the user's own.
pub fn find_plugins(extra: &[String]) -> Vec<PathBuf> {
    let mut dirs: Vec<PathBuf> = extra.iter().map(PathBuf::from).chain(bundled()).collect(); if let Some(c) = std::env::var_os("CommonProgramFiles") { dirs.push(PathBuf::from(c).join("VST3")) } if let Some(c) = std::env::var_os("LOCALAPPDATA") { dirs.push(PathBuf::from(c).join("Programs/Common/VST3")) }
    fn walk(d: &Path, depth: u32, o: &mut Vec<PathBuf>) { if depth > 5 || o.len() > 2000 { return } let Ok(rd) = fs::read_dir(d) else { return }; for e in rd.flatten() { let p = e.path(); if p.extension().is_some_and(|x| x.eq_ignore_ascii_case("vst3")) { if p.is_file() { o.push(p) } else { let inner = p.join("Contents/x86_64-win"); if let Ok(r) = fs::read_dir(inner) { if let Some(f) = r.flatten().map(|e| e.path()).find(|p| p.extension().is_some_and(|x| x.eq_ignore_ascii_case("vst3"))) { o.push(f) } } } } else if p.is_dir() { walk(&p, depth + 1, o) } } }
    let mut o = vec![]; for d in dirs { walk(&d, 0, &mut o) } o.sort(); o.dedup(); o
}
