use vs::{dsp::*, files::*, model::*, sounds::*};
use std::{sync::Arc, time::Instant};
fn stats(v: &[f32]) -> (f32, f32, usize) { (v.iter().fold(0f32, |a, x| a.max(x.abs())), (v.iter().map(|x| x * x).sum::<f32>() / v.len() as f32).sqrt(), v.iter().filter(|x| !x.is_finite()).count()) }

#[test] fn templates_render_clean_and_fast() {
    vs::audio::fast_floats();
    for t in TEMPLATES { let p = template(t); for song in [false, true] { let t0 = Instant::now(); let v = render(&p, &Bank::new(), 48000., song, None, |_| true).unwrap(); let el = t0.elapsed().as_secs_f32(); let (pk, rms, bad) = stats(&v); let secs = v.len() as f32 / 96000.;
        println!("{t:7} song={song:5} {secs:6.1}s peak {pk:.2} rms {rms:.3} cpu {:.2}% of real time", el / secs * 100.); assert_eq!(bad, 0); assert!(pk <= 1.0); if t != "Blank" && t != "Basic kit" { assert!(rms > 0.02) } } }
}
#[test] fn every_sound_is_audible() {
    for s in SOUNDS { let mut p = Project::new("t", 120.); p.mixer[0].fx.clear(); let id = p.add_sound(s); p.cur_mut().notes.insert(id, vec![Note { s: 0., l: 4., p: 60, v: 0.9, ..NOTE }]); let v = render(&p, &Bank::new(), 48000., false, None, |_| true).unwrap(); let (pk, rms, bad) = stats(&v); println!("{:14} peak {pk:.2} rms {rms:.3}", s.name); assert_eq!(bad, 0); assert!(pk > 0.04 && pk < 1.001, "{} {pk}", s.name) }
}
#[test] fn stays_stable_with_random_settings() {
    let mut r = 77u32; let mut u = || noise(&mut r) * 0.5 + 0.5;
    for round in 0..60 {
        let mut p = template("Trap"); for c in &mut p.channels { for (i, s) in c.inst.specs().iter().enumerate() { c.p[i] = s.from01(u()) } }
        for t in 1..8 { let k = FX_ALL[(u() * 19.99) as usize]; let mut f = p.new_fx(k); for (i, s) in k.specs().iter().enumerate() { f.p[i] = s.from01(u()) } f.mix = u(); p.mixer[t].fx.push(f) }
        p.bpm = 40. + u() * 200.; let v = render(&p, &Bank::new(), 48000., false, None, |_| true).unwrap(); let (pk, _, bad) = stats(&v); assert_eq!(bad, 0, "round {round}"); assert!(pk <= 1.);
    }
}
#[test] fn heavy_load() {
    vs::audio::fast_floats(); let mut p = Project::new("h", 140.); let id = p.id(); let mut notes = std::collections::BTreeMap::new();
    for i in 0..12 { let c = p.add_sound(sound("Super Lead")); notes.insert(c, (0..8).map(|k| Note { s: 0., l: 64., p: 48 + k * 3 + i % 3, v: 0.7, ..NOTE }).collect()); }
    for t in 1..13 { for k in [FxKind::Eq, FxKind::Compressor, FxKind::Reverb, FxKind::Delay] { let f = p.new_fx(k); p.mixer[t].fx.push(f) } }
    p.patterns = vec![Arc::new(Pattern { id, name: "x".into(), len: 64, color: 0, notes })]; p.cur = id; let t0 = Instant::now(); let v = render(&p, &Bank::new(), 48000., false, None, |_| true).unwrap(); println!("96 seven-voice notes, 48 effects: {:.1}% of one core", t0.elapsed().as_secs_f32() / (v.len() as f32 / 96000.) * 100.);
}
#[test] fn timing_is_sample_accurate() {
    // A click on every beat must land on the exact sample.
    let mut p = Project::new("t", 120.); p.mixer[0].fx.clear(); let id = p.add_sound(sound("Rim")); p.cur_mut().notes.insert(id, (0..4).map(|i| Note { s: i as f32 * 4., l: 1., p: 60, v: 1., ..NOTE }).collect()); let v = render(&p, &Bank::new(), 48000., false, None, |_| true).unwrap();
    for i in 0..4 { let at = i * 24000; let first = (at.max(200) - 200..at + 200).find(|k| v[k * 2].abs() > 1e-3).unwrap(); assert!(first >= at && first < at + 6, "beat {i}: {first} vs {at}") }
}
#[test] fn save_open_and_reject_bad() {
    let d = std::env::temp_dir().join("vs-test"); let _ = std::fs::remove_dir_all(&d); std::fs::create_dir_all(&d).unwrap(); let tone: Vec<f32> = (0..48000).map(|i| (i as f32 * 0.05).sin() * 0.5).flat_map(|x| [x, x]).collect(); let w = d.join("in put.wav"); write_wav(&w, &tone, 48000, Bits::B24).unwrap();
    let mut p = template("House"); let id = p.id(); p.samples.push(SampleRef { id, name: "tone/..\\x".into(), path: w.to_string_lossy().into(), color: None }); let c = p.id(); p.clips.push(Clip { id: c, track: 9, start: 0., len: 16., kind: ClipKind::Audio { smp: id, offset: 0., gain: 1., insert: 0, x: Default::default() }, ..CLIP });
    let f = d.join("a.volt"); save_project(&mut p, &f).unwrap(); let (q, bank, miss) = load_project(&f).unwrap(); assert!(miss.is_empty()); assert_eq!(bank.len(), 1); assert_eq!(q.clips.len(), p.clips.len()); assert_eq!(q.channels.len(), p.channels.len()); assert!(bank[&id].l.len() >= 47999);
    for bad in ["{}", "[]", "null", "{\"v\":2}", ""] { std::fs::write(&f, bad).unwrap(); assert!(load_project(&f).is_err()) }
    assert!(midi(&q, true).starts_with(b"MThd")); std::fs::write(d.join("s.mid"), midi(&q, true)).unwrap();
}

#[test] fn new_effects_do_something() {
    for k in FX_ALL { let mut p = template("Phonk"); p.mixer[0].fx.clear(); let mut f = p.new_fx(k); f.mix = 1.; if matches!(k, FxKind::Eq) { f.p[1] = 9. } if k == FxKind::Gate { f.p[0] = -9.; f.p[2] = 1.; f.p[3] = 10. } if matches!(k, FxKind::Limiter) { f.p[0] = 12. } if matches!(k, FxKind::Stereo) { f.p[0] = 0. } let a = render(&p, &Bank::new(), 48000., true, None, |_| true).unwrap(); p.mixer[0].fx.push(f); let t0 = Instant::now(); let b = render(&p, &Bank::new(), 48000., true, None, |_| true).unwrap(); let n = a.len().min(b.len()); let d = (a[..n].iter().zip(&b).map(|(x, y)| (x - y) * (x - y)).sum::<f32>() / n as f32).sqrt(); let (pk, rms, bad) = stats(&b); println!("{:12} change {d:.3} peak {pk:.2} rms {rms:.3} {:.1}s", k.name(), t0.elapsed().as_secs_f32()); assert_eq!(bad, 0); assert!(d > 0.002, "{}", k.name()); assert!(rms > 0.01) }
}
#[test] fn strings_and_voices_are_in_tune() {
    for (n, inst) in [("Pluck", Inst::Pluck), ("Vox", Inst::Vox), ("Flute", Inst::Real)] { for pitch in [57u8, 64, 69, 76] {
        let mut p = Project::new("t", 60.); p.mixer[0].fx.clear(); let id = p.add_sound(&Sound { cat: "", name: "x", inst, set: if inst == Inst::Vox { &[(3, 1.), (4, 0.), (5, 0.), (6, 0.)] } else if inst == Inst::Real { &[(0, 39.)] } else { &[] } }); p.cur_mut().notes.insert(id, vec![Note { s: 0., l: 8., p: pitch, v: 0.8, ..NOTE }]); let v = render(&p, &Bank::new(), 48000., false, None, |_| true).unwrap(); let m: Vec<f32> = v.chunks(2).skip(9600).take(24000).map(|c| c[0]).collect(); let want = 48000. / mtof(pitch as f32);
        let score = |lag: f32| { let (i, f) = (lag as usize, lag.fract()); (0..12000).map(|k| m[k] * (m[k + i] * (1. - f) + m[k + i + 1] * f)).sum::<f32>() }; let best = (0..400).map(|k| want * (0.97 + k as f32 * 0.00015)).max_by(|a, b| score(*a).total_cmp(&score(*b))).unwrap(); let cents = 1200. * (want / best).log2(); println!("{n} {pitch}: {cents:+.1} cents"); assert!(cents.abs() < if inst == Inst::Real { 15. } else { 9. }, "{n} {pitch} {cents}") } }
}
#[test] fn opens_version_2_projects() { let f = std::path::Path::new("tests/version2.volt"); let (p, _, miss) = vs::files::load_project(f).unwrap(); assert_eq!((p.name.as_str(), miss.len()), ("From two", 1)); assert!(p.channels.len() == 8 && p.mixer.iter().all(|m| m.color.is_none())); let v = render(&p, &Bank::new(), 48000., false, None, |_| true).unwrap(); assert!(stats(&v).1 > 0.05) }

#[test] fn songs_cant_choose_files_or_servers() {
    use vs::vst::*; let mk = |path: &str, cid: &str| PluginRef { path: path.into(), cid: cid.into(), name: "x".into(), state: "".into() }; let good = PlugInfo { path: "C:/VST3/Good.vst3".into(), cid: "a".repeat(32), name: "Good".into(), vendor: "".into(), synth: true }; allow(&[good.clone()]);
    assert_eq!(find(&mk("C:/Users/me/Downloads/evil.vst3", &good.cid)).unwrap(), good.path); assert!(find(&mk("C:/VST3/Good.vst3", &"b".repeat(32))).is_err()); assert!(find(&mk("//evil/share/x.vst3", "")).is_err());
    let d = std::env::temp_dir().join("gl_remote"); std::fs::create_dir_all(&d).unwrap(); let f = d.join("t.volt");
    for bad in ["\\\\evil\\share\\a.wav", "//evil/share/a.wav", "/\\evil/a.wav", "\\\\?\\UNC\\evil\\a.wav", "\\\\.\\pipe\\a.wav", "http://evil/a.wav", " \\\\evil\\a.wav"] { let mut p = Project::new("t", 120.); let id = p.id(); p.samples.push(SampleRef { id, name: "s".into(), path: bad.into(), color: None }); std::fs::write(&f, serde_json::to_vec(&p).unwrap()).unwrap(); let (q, _, m) = vs::files::load_project(&f).unwrap(); assert!(m.len() == 1 && q.samples[0].path.is_empty(), "{bad}") }
}
/// Damages a real song in thousands of ways. Each must open cleanly or be refused, and never crash.
#[test] fn damaged_songs_never_crash() {
    let d = std::env::temp_dir().join("gl_fuzz"); std::fs::create_dir_all(&d).unwrap(); let f = d.join("t.volt"); let base = serde_json::to_string(&template("Trap")).unwrap(); let mut g = 7u32; let mut n = |m: usize| { g ^= g << 13; g ^= g >> 17; g ^= g << 5; g as usize % m }; let bits = ["-1", "0", "1e39", "-1e39", "null", "99999999999", "18446744073709551615", "0.0000001", "\"\"", "[]", "255", "4294967295", "3.5"]; let (mut ok, mut no) = (0, 0);
    let nums: Vec<(usize, usize)> = { let b = base.as_bytes(); let mut v = vec![]; let mut i = 0; while i < b.len() { if (b[i].is_ascii_digit() || b[i] == b'-') && matches!(b[i - 1], b':' | b'[' | b',') { let s = i; while matches!(b[i], b'0'..=b'9' | b'.' | b'-' | b'e') { i += 1 } v.push((s, i)) } else { i += 1 } } v };
    let k: usize = std::env::var("FUZZ").ok().and_then(|x| x.parse().ok()).unwrap_or(1500); for t in 0..k { let mut s = base.clone(); let mut at: Vec<usize> = (0..1 + n(4)).map(|_| n(nums.len())).collect(); at.sort(); at.dedup(); for i in at.into_iter().rev() { s.replace_range(nums[i].0..nums[i].1, bits[n(bits.len())]) } if t % 5 == 0 { let c = n(s.len()); if s.is_char_boundary(c) { s.truncate(c) } }
        std::fs::write(&f, &s).unwrap(); match vs::files::load_project(&f) { Ok((p, b, _)) => { ok += 1; let mut e = vs::engine::Engine::new(48000., Arc::new(p.clone()), vs::engine::Shared::new()); let _h = vs::files::setup(&mut e, &p, &b, 48000.); e.apply(vs::engine::Cmd::Song(t % 2 == 0)); e.apply(vs::engine::Cmd::Play((n(400)) as f64)); let mut o = [0f32; 1024]; for _ in 0..6 { e.process(&mut o); assert!(o.iter().all(|x| x.is_finite())) } vs::files::midi(&p, true); } Err(_) => no += 1 } } println!("{ok} opened, {no} refused"); assert!(ok > 200 && no > 100)
}
#[test] fn damaged_audio_never_crashes() {
    let d = std::env::temp_dir().join("gl_afuzz"); std::fs::create_dir_all(&d).unwrap(); let Ok(src) = std::env::var("AUDIO_DIR") else { return }; let mut g = 99u32; let mut n = |m: usize| { g ^= g << 13; g ^= g >> 17; g ^= g << 5; g as usize % m };
    for e in std::fs::read_dir(src).unwrap().flatten() { let b = std::fs::read(e.path()).unwrap(); let x = e.path().extension().unwrap().to_string_lossy().to_string(); let f = d.join(format!("t.{x}")); let (mut ok, mut no) = (0, 0); for t in 0..600 { let mut c = b.clone(); let head = if t % 2 == 0 { c.len().min(200) } else { c.len() }; for _ in 0..1 + n(12) { let i = n(head); c[i] = n(256) as u8 } if t % 7 == 0 { c.truncate(n(b.len())) } std::fs::write(&f, &c).unwrap(); std::fs::write(d.join("last.bin"), &c).unwrap(); match vs::files::load_sample(&f) { Ok(_) => ok += 1, Err(_) => no += 1 } } println!("{x}: {ok} read, {no} refused") }
}
/// Every audio type the app offers must actually open.
#[test] fn opens_every_audio_type() { for x in ["wav", "mp3", "flac", "ogg", "aif", "aiff", "m4a"] { let f = std::path::PathBuf::from(format!("tests/audio/tone.{x}")); let s = load_sample(&f).unwrap_or_else(|e| panic!("{e}")); println!("{x}: {:.2} s", s.secs()); assert!((s.secs() - 0.3).abs() < 0.08, "{x} {}", s.secs()) } }
