//! Recording: notes, voices and instruments, several takes in a row, and trying out the input.
use super::*; use crate::session::*;
/// A recording in progress. `buf` is stereo for the microphone. `track` is where it will go.
pub struct Rec { pub mic: bool, pub buf: Vec<f32>, pub held: HashMap<u8, f64>, pub track: usize, pub from: f64 }
impl App {
    /// The mixer track voices go through.
    fn vocal_track(&mut self) -> u8 { if let Some(i) = self.p.mixer.iter().position(|m| m.name == "Vocals") { return i as u8 } let i = self.p.free_insert(); if i > 0 { self.p.mixer[i as usize].name = "Vocals".into(); self.touch(); self.send(); } i }
    pub fn start_rec(&mut self, mic: bool) {
        if self.playing() { self.stop() } self.test_input(false); self.set_jam(false); let mut track = 0;
        if mic {
            self.set_song(true); if let Err(e) = self.a.start_input(&self.s) { self.say(e); return } self.a.shared.rec_at.store(f64::NAN.to_bits(), Relaxed); self.a.shared.arm.store(true, Relaxed); let v = self.vocal_track(); let on = self.s.monitor; self.a.send(Cmd::Monitor(on.then_some(v)));
            let pos = self.a.shared.pos(); if self.p.loop_on && !(self.p.loop_a as f64..self.p.loop_b as f64 - 1.).contains(&pos) { self.seek(self.p.loop_a as f64) } track = self.free_track(self.a.shared.pos() as f32, 4000.);
        } else { self.set_song(false) }
        self.a.send(Cmd::CountIn(self.s.count_in)); self.a.send(Cmd::Metro(self.s.rec_metro)); self.rec = Some(Rec { mic, buf: vec![], held: HashMap::new(), track, from: self.a.shared.pos() }); while self.a.notes.try_recv().is_ok() {} let from = if mic { self.a.shared.pos() } else { 0. }; self.play(from); if !self.playing() { self.rec = None; self.a.stop_input(); return }
        if mic { let n = if self.a.interface() { self.a.out_name.clone() } else { self.a.in_name.clone() }; self.pl.y = (track as f32 * (self.pl.h + 4.) - 60.).max(0.); self.say(if self.p.loop_on { format!("Recording from {n}. Every repeat is kept as its own take. Press Record or Space to finish.") } else { format!("Recording from {n}. Press Record or Space to finish.") }) } else { let n = self.chan().map(|c| c.name.clone()).unwrap_or_default(); self.say(format!("Recording {n}. Play a MIDI keyboard or the A to K keys.")) }
    }
    pub(super) fn end_rec(&mut self) {
        let Some(mut r) = self.rec.take() else { return }; self.a.send(Cmd::Metro(self.s.metro)); if !r.mic { let pos = self.a.shared.pos(); for (k, s) in std::mem::take(&mut r.held) { self.rec_note(k, s, pos, 0.8) } return }
        if let Some(q) = &mut self.a.rec { while let Ok(x) = q.pop() { r.buf.push(x) } } let sr = self.a.in_sr; let mut lat = (self.a.delay() + self.s.rec_ms / 1000.).max(0.); self.a.stop_input(); self.a.send(Cmd::Monitor(None)); let at = f64::from_bits(self.a.shared.rec_at.load(Relaxed)) as f32; let mut at = at; let secs = r.buf.len() as f32 / 2. / sr; if secs < lat + 0.2 || !at.is_finite() { self.say("Nothing was recorded."); return }
        // The first block comes in just after the beat, but because sound arrives late it already holds the beat itself.
        let d = (at - r.from as f32) * 15. / self.p.bpm; if d > 0. && d <= lat { lat -= d; at = r.from as f32 }
        let (l, rr) = settle_input(self.s.in_ch, &r.buf); let peak = l.iter().chain(&rr).fold(0f32, |a, x| a.max(x.abs())); let t = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs()); let n = self.p.samples.iter().filter(|s| s.name.starts_with("Take ")).count() + 1;
        let path = music_dir().join("Recordings").join(format!("take-{t}.wav")); let st: Vec<f32> = l.iter().zip(&rr).flat_map(|(a, b)| [*a, *b]).collect(); let kept = write_wav(&path, &st, sr as u32, Bits::B24);
        // If the disk is full the take still lands in the song, so it can be saved somewhere else.
        let id = self.p.id(); self.bank.insert(id, Arc::new(Sample::new(l, rr, sr))); self.p.samples.push(SampleRef { id, name: format!("Take {n}"), path: path.to_string_lossy().into(), color: None }); let ins = self.vocal_track(); let part = self.p.loop_on.then_some((self.p.loop_a, self.p.loop_b)); let l = passes(at, secs, lat, self.p.bpm, part); let best = best_pass(&l); let take = if l.len() > 1 { self.p.id() } else { 0 }; self.csel.clear(); let mut last = None;
        for (i, x) in l.iter().enumerate() { let from = last.map_or(r.track, |t| t + 1); let free = |a: &App, t: usize| !a.p.clips.iter().any(|c| c.track == t && c.start < x.start + x.len && x.start < c.start + c.len); let track = (from..PL_TRACKS).find(|t| free(self, *t)).unwrap_or(PL_TRACKS - 1); last = Some(track); let cid = self.p.id(); self.p.clips.push(Clip { id: cid, track, start: x.start, len: x.len, kind: ClipKind::Audio { smp: id, offset: x.offset, gain: 1., insert: ins, x: Default::default() }, mute: i != best, take, ..CLIP }); }
        if l.len() > 1 { self.edit = Edit::Takes; self.focus = Focus::Song } self.touch();
        self.say(match kept { Err(e) => format!("The take is in the song, but its file couldn't be written: {e}"), _ if peak < 0.0005 => "The recording is silent. Check the input in Settings, Recording.".into(), _ if peak > 0.995 => "Take added, but it was too loud and got clipped. Turn the gain down a little on the interface or microphone.".into(), _ if l.len() > 1 => format!("{} takes added. Drag across the best parts of each with the Takes tool.", l.len()), _ => format!("Take {n} added to the song") })
    }
    /// Opens the input without recording, for the meter in the settings.
    pub fn test_input(&mut self, on: bool) { if on == self.testing || self.rec.is_some() { return } if on { if let Err(e) = self.a.start_input(&self.s) { self.say(e); return } self.quiet = Instant::now(); let m = self.s.monitor; self.a.send(Cmd::Monitor(m.then_some(0))) } else { self.a.stop_input(); self.a.send(Cmd::Monitor(None)) } self.testing = on }
    /// The meter: a bar for each side, and a word about the level.
    pub(super) fn input_meter(&mut self, ui: &Ui, q: Rect) {
        let p = ui.painter(); let t = th(); let s = &self.a.shared; let v = [&s.in_peak, &s.in_peak2].map(|a| f32::from_bits(a.load(Relaxed))); let top = v[0].max(v[1]); if top > 0.002 { self.quiet = Instant::now() } let hold = ui.data_mut(|d| { let h = d.get_temp_mut_or::<f32>(Id2::new("mhold"), 0.); *h = top.max(*h - 0.012); *h });
        for (i, v) in v.iter().enumerate() { let b = Rect::from_min_size(pos2(q.left(), q.top() + 2. + i as f32 * 10.), vec2(q.width(), 7.)); p.rect_filled(b, 3, BG()); let k = ((20. * v.max(1e-5).log10() + 60.) / 60.).clamp(0., 1.); p.rect_filled(Rect::from_min_size(b.min, vec2(b.width() * k, 7.)), 3, if *v > 0.95 { t.a } else { t.b }); }
        let m = if self.quiet.elapsed().as_secs_f32() > 2.5 { "Nothing is coming in" } else if hold > 0.98 { "Too loud, turn the gain down" } else if hold > 0.12 { "Good level" } else { "Quiet, turn the gain up" }; text(p, pos2(q.left(), q.top() + 32.), Align2::LEFT_CENTER, m, f(12.5), INK()); ui.ctx().request_repaint_after(std::time::Duration::from_millis(33))
    }
}
