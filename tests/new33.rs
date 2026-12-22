//! Checks for what 3.3.0 added to the engine: slides, slip and mute, sends, plugin timing, stretching, MP3 and crash recovery.
use std::{collections::HashMap, sync::Arc};
use vs::{engine::*, files::*, model::*, sounds::*, stretch::*, synth::Sample};
fn go(p: &Project, b: &Bank, song: bool) -> Vec<f32> { render(p, b, 48000., song, None, |_| true).unwrap() }
fn left(v: &[f32]) -> Vec<f32> { v.chunks(2).map(|c| c[0]).collect() }
fn rms(v: &[f32]) -> f32 { (v.iter().map(|x| x * x).sum::<f32>() / v.len().max(1) as f32).sqrt() }
/// The pitch of a clean tone, from how often it crosses zero.
fn hz(v: &[f32], sr: f32) -> f32 { let c: Vec<f32> = v.windows(2).enumerate().filter(|(_, w)| w[0] < 0. && w[1] >= 0.).map(|(i, w)| i as f32 - w[0] / (w[1] - w[0])).collect(); (c.len() - 1) as f32 * sr / (c[c.len() - 1] - c[0]) }
fn first(v: &[f32], t: f32) -> usize { v.iter().position(|x| x.abs() > t).unwrap() }
fn bare(bpm: f32) -> Project { let mut p = Project::new("t", bpm); p.mixer[0].fx.clear(); p }
fn tone(f: f32, secs: f32, sr: f32) -> Sample { let v: Vec<f32> = (0..(secs * sr) as usize).map(|i| (i as f32 * f * std::f32::consts::TAU / sr).sin() * 0.5).collect(); Sample::new(v.clone(), v, sr) }
fn clicks(bpm: f32, beats: usize, sr: f32) -> Sample { let n = (60. / bpm * beats as f32 * sr) as usize; let mut v = vec![0f32; n]; let mut g = 5u32; for b in 0..beats { let at = (b as f32 * 60. / bpm * sr) as usize; for i in 0..1500.min(n - at) { v[at + i] = vs::dsp::noise(&mut g) * (-(i as f32) / 260.).exp() * if b % 2 == 0 { 0.9 } else { 0.6 } } } Sample::new(v.clone(), v, sr) }

#[test] fn slide_notes_bend_the_808() {
    let mut p = bare(120.); let id = p.add_sound(sound("808 Sub")); let i = p.channels[0].insert as usize; p.mixer[i].fx.clear(); p.channels[0].p[1] = 4.;
    p.cur_mut().notes.insert(id, vec![Note { s: 0., l: 16., p: 60, v: 0.9, ..NOTE }, Note { s: 4., l: 2., p: 67, slide: true, ..NOTE }]); let v = left(&go(&p, &Bank::new(), false));
    let (a, b) = (hz(&v[12000..22000], 48000.), hz(&v[40000..56000], 48000.)); println!("{a} {b}"); assert!((b / a - 1.498).abs() < 0.01); let loud = |x: usize| rms(&v[x..x + 4000]); assert!(loud(36000) < loud(14000), "a slide must not start a new hit");
}
#[test] fn pan_slip_and_mute() {
    let mut p = bare(120.); let id = p.add_sound(sound("Rim")); let i = p.channels[0].insert as usize; p.mixer[i].fx.clear(); p.cur_mut().notes.insert(id, vec![Note { s: 0., pan: -1., ..NOTE }]); let v = go(&p, &Bank::new(), false); let (l, r) = (rms(&left(&v)), rms(&v.iter().skip(1).step_by(2).copied().collect::<Vec<_>>())); assert!(l > 0.001 && r < 1e-6);
    let pid = p.cur; p.cur_mut().notes.insert(id, vec![Note { s: 0., ..NOTE }, Note { s: 6., ..NOTE }]);
    p.clips = vec![Clip { id: 90, len: 8., kind: ClipKind::Pattern(pid), off: 4., ..CLIP }]; let at = first(&left(&go(&p, &Bank::new(), true)), 1e-3); assert!((12000..12010).contains(&at), "slipped by 4, so the hit on 6 lands on 2: {at}");
    p.clips.push(Clip { id: 91, start: 16., kind: ClipKind::Pattern(pid), mute: true, ..CLIP }); let v = left(&go(&p, &Bank::new(), true)); assert!(rms(&v[96000..]) < 1e-5);
}
#[test] fn sends_copy_to_a_bus() {
    let mut p = bare(120.); let id = p.add_sound(sound("Rim")); let t = p.channels[0].insert as usize; p.mixer[t].fx.clear(); p.cur_mut().notes.insert(id, vec![NOTE]); let a = rms(&go(&p, &Bank::new(), false)[..24000]);
    p.mixer[9].vol = 0.8; p.mixer[t].sends = vec![(9, 1.)]; let b = rms(&go(&p, &Bank::new(), false)[..24000]); println!("{}", b / a); let g = 0.64f32 * 1.5625; assert!((b / a - (1. + g)).abs() < 0.02); p.mixer[t].sends = vec![(9, 0.)]; assert!((rms(&go(&p, &Bank::new(), false)[..24000]) / a - 1.).abs() < 0.001);
}
#[test] fn everything_reaches_the_master_together() {
    // Two identical clicks, one through three limiters that each run late. Played together they must line up to the sample.
    let mut p = bare(120.); let a = p.add_sound(sound("Rim")); let b = p.add_sound(sound("Rim")); let (ta, tb) = (p.channels[0].insert as usize, p.channels[1].insert as usize); for t in [ta, tb] { p.mixer[t].fx.clear() } for id in [a, b] { p.cur_mut().notes.insert(id, vec![Note { s: 4., v: 0.3, ..NOTE }]); }
    let one = { let mut q = p.clone(); q.channels[1].mute = true; left(&go(&q, &Bank::new(), false)) }; for _ in 0..3 { let mut f = p.new_fx(FxKind::Limiter); f.p[1] = 0.; p.mixer[tb].fx.push(f) }
    let both = left(&go(&p, &Bank::new(), false)); let n = 40000; let e = rms(&(0..n).map(|i| both[i] - one[i] * 2.).collect::<Vec<_>>()); println!("left over {e} of {}", rms(&one[..n])); assert!(e < rms(&one[..n]) * 0.02); assert_eq!(first(&both, 1e-3), first(&one, 5e-4));
    // The plan itself, with made-up plugin delays and a send.
    let mut f = p.new_fx(FxKind::Plugin); let fid = f.id; f.on = true; p.mixer[ta].fx.push(f.clone()); p.mixer[ta].sends = vec![(12, 0.5)]; let lat = HashMap::from([(fid, 1000usize)]); let q = plan(&p, 48000., |i| lat.get(&i).copied().unwrap_or(0));
    assert_eq!(q.at[12], 1000); assert_eq!(q.sends[ta][0], 0); assert_eq!(q.total, 1000); assert_eq!(q.out[tb], 1000 - 3 * 72); assert_eq!(q.out[ta], 0); p.mixer[ta].fx[0].on = false; assert_eq!(plan(&p, 48000., |i| lat.get(&i).copied().unwrap_or(0)).total, 216);
    // A half-mixed limiter must not sound hollow: dry and wet arrive together.
    let mut p = bare(120.); let id = p.add_sound(sound("Rim")); let t = p.channels[0].insert as usize; p.mixer[t].fx.clear(); p.cur_mut().notes.insert(id, vec![Note { v: 0.3, ..NOTE }]); let a = left(&go(&p, &Bank::new(), false)); let mut f = p.new_fx(FxKind::Limiter); f.p[1] = 0.; f.mix = 0.5; p.mixer[t].fx.push(f); let b = left(&go(&p, &Bank::new(), false)); let e = rms(&(0..20000).map(|i| a[i] - b[i]).collect::<Vec<_>>()); assert!(e < rms(&a[..20000]) * 0.02, "{e}");
}
#[test] fn loops_follow_the_tempo_and_keep_their_pitch() {
    for (r, st) in [(1.25f32, 0f32), (0.7, 0.), (1., 5.), (1.4, -3.)] { let s = tone(440., 3., 44100.); let t0 = std::time::Instant::now(); let o = stretch(&s, r, st); let f = hz(&o.l[20000..60000], 44100.); let want = 440. * (st / 12.).exp2(); println!("x{r} {st:+} st: {} samples, {f:.1} Hz, wanted {want:.1}, {:.2}s", o.l.len(), t0.elapsed().as_secs_f32()); assert_eq!(o.l.len(), (s.l.len() as f32 * r).round() as usize); assert!((f / want - 1.).abs() < 0.004); let q = rms(&o.l[5000..o.l.len() - 5000]); assert!((q / 0.3535 - 1.).abs() < 0.15, "level {q}") }
    // Hits must land on the beat after stretching from 140 to 100.
    let s = clicks(140., 16, 44100.); let o = stretch(&s, 1.4, 0.); for b in 0..16 { let at = (b as f32 * 0.6 * 44100.) as usize; let w = &o.l[at.saturating_sub(1800)..(at + 1800).min(o.l.len())]; let base = at.saturating_sub(1800); let pk = w.iter().fold(0f32, |a, x| a.max(x.abs())); let f = base + w.iter().position(|x| x.abs() > pk * 0.5).unwrap(); let ms = (f as f32 - at as f32) / 44.1; if b % 5 == 0 { println!("beat {b}: {ms:+.1} ms") } assert!(ms.abs() < 14., "beat {b} {ms}") }
    // In a song: a fitted clip at another tempo fills the same number of steps.
    let mut p = bare(100.); p.samples.push(SampleRef { id: 900, name: "x".into(), path: "x.wav".into(), color: None }); p.next = 1000; let x = ClipFx { fit: 140., ..Default::default() }; p.clips = vec![Clip { id: 5, len: 64., kind: ClipKind::Audio { smp: 900, offset: 0., gain: 1., insert: 0, x }, ..CLIP }]; let b: Bank = HashMap::from([(900, Arc::new(s))]); assert_eq!(fits(&p).len(), 1); let v = left(&go(&p, &b, true)); let last = (15. * 0.6 * 48000.) as usize; assert!(rms(&v[last - 200..last + 2000]) > 0.02);
    p.bpm = 140.; assert!(fits(&p).is_empty()); assert!(stretch(&tone(300., 0.02, 44100.), 1.5, 0.).l.len() > 800);
}
#[test] fn finds_a_loops_tempo() {
    for (n, w) in [("Dark Loop 140bpm", Some(140.)), ("keys_92_Am", Some(92.)), ("BPM 128 Drop", Some(128.)), ("Kick 01", None), ("Pad C3", None), ("guitar 87.5 BPM", Some(87.5)), ("Loop 140 85", None), ("808 long", None)] { assert_eq!(bpm_in_name(n), w, "{n}") }
    for b in [80., 92., 100., 128., 140., 174.] { for beats in [8, 16, 32] { let g = guess_bpm("loop", &clicks(b, beats, 44100.)); println!("{b} x{beats}: {g:?}"); let g = g.unwrap(); assert!([1., 2., 0.5].iter().any(|k| (g / b / k - 1.).abs() < 0.01), "{b} {g}") } } let g = guess_bpm("x 140bpm", &clicks(139.6, 16, 44100.)).unwrap(); assert!((g - 139.6).abs() < 0.05);
}
#[test] fn mp3_opens_again() {
    let d = std::env::temp_dir().join("gl_mp3"); std::fs::create_dir_all(&d).unwrap(); let v: Vec<f32> = tone(440., 4., 44100.).l.iter().flat_map(|x| [*x, *x * 0.5]).collect();
    for (k, sr) in [(128, 44100), (192, 48000), (256, 44100), (320, 48000)] { let f = d.join(format!("{k}.mp3")); write_mp3(&f, &v, sr, k, "Tëst song").unwrap(); let n = std::fs::metadata(&f).unwrap().len(); let s = load_sample(&f).unwrap(); println!("{k}: {n} bytes {:.2}s {:.1} Hz", s.secs(), hz(&s.l[20000..90000], s.sr)); assert!((n as f32 * 8. / 1000. / (v.len() as f32 / 2. / sr as f32) / k as f32 - 1.).abs() < 0.08); assert!((hz(&s.l[20000..90000], s.sr) / (440. * sr as f32 / 44100.) - 1.).abs() < 0.002); assert!((rms(&s.l[20000..90000]) / rms(&s.r[20000..90000]) - 2.).abs() < 0.02) }
}
#[test] fn finds_a_song_left_by_a_crash() {
    let d = std::env::temp_dir().join("gl_rescue"); let _ = std::fs::remove_dir_all(&d); std::env::set_var("VS_DATA", &d); let r = Rescue::new(); let mut p = template("House"); p.name = "Almost lost".into(); Rescue::write(&r.file(), &Rescued { path: Some("C:/x.volt".into()), project: p }).unwrap(); assert!(Rescue::found().is_none(), "never takes its own song");
    // A copy that died: its lock is no longer held. One that is still open: its lock is.
    let x = d.join("Rescue"); std::fs::copy(r.file(), x.join("777.volt")).unwrap(); std::fs::write(x.join("777.lock"), "").unwrap(); std::fs::copy(r.file(), x.join("888.volt")).unwrap(); let live = std::fs::File::create(x.join("888.lock")).unwrap(); live.try_lock().unwrap();
    let (f, _) = Rescue::found().unwrap(); let q = rescued(&f).unwrap(); assert_eq!(q.project.sanitize().unwrap().name, "Almost lost"); assert!(q.path.is_some()); assert!(x.join("888.volt").exists() && !x.join("777.volt").exists()); assert!(Rescue::found().is_some(), "still offered until the user answers"); std::fs::remove_file(f).unwrap(); assert!(Rescue::found().is_none()); drop(r); assert_eq!(std::fs::read_dir(&x).unwrap().count(), 2);
}
#[test] fn isolating_two_sounds_silences_the_rest() {
    let base = template("Trap"); let go2 = |f: &dyn Fn(usize, &mut Channel)| { let mut p = base.clone(); p.mixer[0].fx.clear(); for (i, c) in p.channels.iter_mut().enumerate() { f(i, c) } go(&p, &Bank::new(), false) };
    let iso = go2(&|i, c| c.solo = i == 0 || i == 2); let rest = go2(&|i, c| c.mute = i != 0 && i != 2); let all = go2(&|_, _| ()); let n = iso.len().min(rest.len()); let e = rms(&(0..n).map(|i| iso[i] - rest[i]).collect::<Vec<_>>()); println!("diff {e} iso {} rest {} all {}", rms(&iso), rms(&rest), rms(&all)); assert!(e < 1e-6 && rms(&iso) > 0.01); let m = all.len().min(iso.len()); assert!(rms(&(0..m).map(|i| all[i] - iso[i]).collect::<Vec<_>>()) > 1e-3, "the others must be gone");
}
