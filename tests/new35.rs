//! Checks for what 3.5.0 added: the Jam grid, recording takes, live input and effect chains.
use std::{collections::HashMap, sync::{atomic::Ordering::Relaxed, Arc}};
use vs::{audio::*, engine::*, files::*, model::*, session::*, sounds::*, synth::Sample};
const SR: f32 = 48000.;
/// Runs the engine for a while in uneven blocks and returns the left side.
fn run(e: &mut Engine, steps: f64) -> Vec<f32> { let n = (steps * 6000.).round() as usize; let mut o = vec![]; let mut k = 0; while o.len() < n { let b = [480, 512, 333, 1000][k % 4].min(n - o.len()); k += 1; let mut v = vec![0f32; b * 2]; e.process(&mut v); o.extend(v.chunks(2).map(|c| c[0])) } o }
fn hits(v: &[f32]) -> Vec<usize> { let mut o: Vec<usize> = vec![]; for (i, x) in v.iter().enumerate() { if x.abs() > 0.01 && o.last().is_none_or(|l| i - l > 3000) { o.push(i) } } o }
fn click(sr: f32, secs: f32) -> Sample { let mut v = vec![0f32; (secs * sr) as usize]; for i in 0..200 { v[i] = 0.8 * (1. - i as f32 / 200.) } Sample::new(v.clone(), v, sr) }
/// Two one-bar patterns with a rim hit on beat 1, and on beat 3, plus a one-beat loop. 120 BPM, so a step is 6000 samples.
fn grid() -> (Project, Id) { let mut p = Project::new("t", 120.); p.mixer[0].fx.clear(); let id = p.add_sound(sound("Rim")); let t = p.channels[0].insert as usize; p.mixer[t].fx.clear(); let a = p.cur; p.cur_mut().len = 16; p.cur_mut().notes.insert(id, vec![NOTE]); let b = p.id(); p.patterns.push(Arc::new(Pattern { id: b, name: "b".into(), len: 16, color: 0, notes: [(id, vec![Note { s: 8., ..NOTE }])].into() })); let s = p.id(); p.samples.push(SampleRef { id: s, name: "s".into(), path: "s".into(), color: None });
    p.jam = vec![Cell { col: 0, row: 0, kind: ClipKind::Pattern(a) }, Cell { col: 0, row: 1, kind: ClipKind::Pattern(b) }, Cell { col: 1, row: 0, kind: ClipKind::Audio { smp: s, offset: 0., gain: 1., insert: 0, x: Default::default() } }]; (p, s) }
fn engine(p: &Project) -> Engine { let mut e = Engine::new(SR, Arc::new(p.clone()), Shared::new()); e.apply(Cmd::Jam(true)); e }
#[test] fn clips_start_on_the_bar_and_repeat() {
    let (p, _) = grid(); let mut e = engine(&p); e.apply(Cmd::Launch(0, Some(0), 16.)); e.apply(Cmd::Play(0.)); let v = run(&mut e, 20.); let h = hits(&v); println!("{h:?}"); assert_eq!(h.len(), 2); assert!(h[0] < 20 && h[1] as i64 - 96000 - (h[0] as i64) < 3);
    // Asked for in the middle of bar 2, the second clip has to wait for bar 3, and the first has to stop there.
    e.apply(Cmd::Launch(0, Some(1), 16.)); assert_eq!(e.sh.jam(0).1, Some(Some(1))); let v = run(&mut e, 28.); let h = hits(&v); println!("{h:?}"); assert_eq!(h.len(), 1); assert!((h[0] as i64 - 20 * 6000).abs() < 40, "bar 3 starts 12 steps on, and its hit is 8 later"); assert_eq!(e.sh.jam(0).0, Some(1)); assert_eq!(e.sh.jam(0).2, 32.);
    e.apply(Cmd::Launch(0, None, 16.)); let v = run(&mut e, 40.); assert!(hits(&v).is_empty(), "{:?}", hits(&v)); assert_eq!(e.sh.jam(0).0, None);
}
#[test] fn loops_repeat_on_the_beat_to_the_sample() {
    let (p, s) = grid(); let mut e = engine(&p); e.apply(Cmd::Sample(s, Arc::new(click(SR, 0.49)))); e.apply(Cmd::Launch(1, Some(0), 16.)); e.apply(Cmd::Play(0.)); let v = run(&mut e, 32.); let h = hits(&v); println!("{h:?}"); assert_eq!(h.len(), 8, "0.49 seconds is a one-beat loop"); for (i, x) in h.iter().enumerate() { assert!((*x as i64 - i as i64 * 24000).abs() < 20, "{i} {x}") }
}
#[test] fn a_jam_written_down_sounds_the_same() {
    let (mut p, s) = grid(); let smp = Arc::new(click(SR, 0.49)); let mut e = engine(&p); e.apply(Cmd::Sample(s, smp.clone())); e.apply(Cmd::Launch(0, Some(0), 16.)); e.apply(Cmd::Play(0.)); let mut a = run(&mut e, 10.); e.apply(Cmd::Launch(1, Some(0), 4.)); a.extend(run(&mut e, 10.)); e.apply(Cmd::Launch(0, Some(1), 16.)); a.extend(run(&mut e, 28.));
    let c = p.cell(0, 0).unwrap(); let d = p.cell(0, 1).unwrap(); let l = p.cell(1, 0).unwrap(); let secs = |_: Id| 0.49; jam_clips(&mut p, 0, c, 0., 0., 32., 0., &secs); jam_clips(&mut p, 0, d, 32., 32., 48., 0., &secs); jam_clips(&mut p, 1, l, 12., 12., 48., 0., &secs); println!("{:?}", p.clips);
    let mut bank = Bank::new(); bank.insert(s, smp); let b: Vec<f32> = render(&p, &bank, SR, true, None, |_| true).unwrap().chunks(2).map(|c| c[0]).collect(); let worst = a.iter().zip(&b).fold(0f32, |m, (x, y)| m.max((x - y).abs())); println!("worst {worst}"); assert!(worst < 0.02);
}
#[test] fn the_grid_fills_from_the_song_and_survives_saving() {
    let (mut p, _) = grid(); let (a, b) = (p.patterns[0].id, p.patterns[1].id); p.jam.clear(); for (i, k) in [a, b, a].iter().enumerate() { let id = p.id(); p.clips.push(Clip { id, track: 0, start: i as f32 * 64., len: 64., kind: ClipKind::Pattern(*k), ..CLIP }) } let id = p.id(); p.clips.push(Clip { id, track: 1, start: 64., len: 128., kind: ClipKind::Pattern(b), ..CLIP }); p.markers = vec![(0., "Intro".into()), (64., "Hook".into()), (128., "Outro".into())];
    assert_eq!(jam_fill(&mut p), 3); assert_eq!(p.scenes, ["Intro", "Hook", "Outro"]); assert_eq!(p.cell(0, 1), Some(ClipKind::Pattern(b))); assert_eq!(p.cell(1, 0), None);
    let q: Project = serde_json::from_str(&serde_json::to_string(&p).unwrap()).unwrap(); let q = q.sanitize().unwrap(); assert_eq!(q.jam, p.jam); assert_eq!(q.scenes, p.scenes);
    let mut bad = p.clone(); bad.jam.push(Cell { col: 200, row: 3, kind: ClipKind::Pattern(a) }); bad.jam.push(Cell { col: 3, row: 3, kind: ClipKind::Pattern(999_999) }); bad.jam.push(Cell { col: 0, row: 0, kind: ClipKind::Pattern(b) }); assert_eq!(bad.sanitize().unwrap().jam, p.jam);
}
#[test] fn repeats_become_takes_and_the_best_parts_are_kept() {
    // 120 BPM: a step is 0.125 s. Loop over bars 2 and 3, start on bar 2, sing for two and a half passes.
    let l = passes(16., 0.05 + 80. * 0.125, 0.05, 120., Some((16., 48.))); println!("{l:?}"); assert_eq!(l.len(), 3); assert!((l[0].offset - 0.05).abs() < 1e-5 && l[0].start == 16. && l[0].len == 32.); assert!((l[1].offset - 4.05).abs() < 1e-4 && l[1].start == 16. && l[1].len == 32.); assert!((l[2].len - 16.).abs() < 0.01); assert_eq!(best_pass(&l), 1); assert_eq!(passes(4., 2., 0., 120., None).len(), 1); assert_eq!(passes(4., 2., 0., 120., Some((0., 64.))).len(), 1);
    let mut p = Project::new("t", 120.); for (i, x) in l.iter().enumerate() { let id = p.id(); p.clips.push(Clip { id, track: i, start: x.start, len: x.len, kind: ClipKind::Audio { smp: 5, offset: x.offset, gain: 1., insert: 0, x: Default::default() }, mute: i != 1, take: 77, ..CLIP }) }
    let heard = |p: &Project, s: f32| { let v: Vec<usize> = p.clips.iter().filter(|c| !c.mute && s >= c.start && s < c.start + c.len).map(|c| c.track).collect(); v };
    assert!(pick_take(&mut p, 77, 0, 20., 28.)); for (s, t) in [(17., 1), (24., 0), (30., 1), (47., 1)] { assert_eq!(heard(&p, s), [t], "at {s}") }
    // Every piece still points at the right moment of the file.
    for c in &p.clips { if let ClipKind::Audio { offset, .. } = c.kind { let w = l[c.track]; assert!((offset - (w.offset + (c.start - 16.) * 0.125)).abs() < 1e-3) } }
    assert!(pick_take(&mut p, 77, 2, 30., 100.)); assert_eq!(heard(&p, 31.), [2]); assert_eq!(heard(&p, 40.), [1], "take 3 ends at bar 3, so take 2 carries on"); assert!(pick_take(&mut p, 77, 1, 0., 100.)); for s in [17., 24., 31., 40.] { assert_eq!(heard(&p, s), [1]) } assert_eq!(p.clips.len(), 3, "pieces join up again"); let tot: HashMap<usize, f32> = p.clips.iter().map(|c| (c.track, c.len)).collect(); assert_eq!(tot[&0], 32.);
}
#[test] fn live_input_goes_through_the_track_you_choose() {
    let mut p = Project::new("t", 120.); p.mixer[0].fx.clear(); p.mixer[0].vol = 0.8; p.mixer[3].vol = 0.8; let mut e = Engine::new(SR, Arc::new(p.clone()), Shared::new()); let x: Vec<f32> = (0..960).flat_map(|i| [(i as f32 * 0.1).sin() * 0.5; 2]).collect(); let peak = |v: &[f32]| v.iter().fold(0f32, |a, b| a.max(b.abs()));
    let mut o = vec![0f32; 1920]; e.feed(&x); e.process(&mut o); assert_eq!(peak(&o), 0.); e.apply(Cmd::Monitor(Some(3))); for _ in 0..20 { e.feed(&x); e.process(&mut o) } let a = peak(&o); println!("{a}"); assert!((a - 0.5).abs() < 0.2); assert!(f32::from_bits(e.sh.peaks[3][0].load(Relaxed)) > 0.05); e.process(&mut o); let mut o = vec![0f32; 1920]; e.process(&mut o); assert!(peak(&o) < 1e-4, "nothing is left over once the input stops");
    p.mixer[3].mute = true; e.apply(Cmd::Project(Arc::new(p))); for _ in 0..20 { e.feed(&x); e.process(&mut o) } assert!(peak(&o) < 1e-3);
}
#[test] fn inputs_are_chosen_and_cleaned_up() {
    assert_eq!(pair(0, 1), (0, 0, true)); assert_eq!(pair(0, 4), (0, 1, true)); assert_eq!(pair(2, 4), (1, 1, false)); assert_eq!(pair(9, 2), (1, 1, false)); assert_eq!(pair(103, 4), (2, 3, false)); assert_eq!(pair(255, 0), (0, 0, false));
    let c = in_choices(4, &["Mic/Line".into()]); println!("{c:?}"); assert_eq!(c.iter().map(|x| x.1).collect::<Vec<_>>(), [0, 1, 2, 3, 4, 101, 103]); assert_eq!(c[1].0, "Input 1, Mic/Line");
    // A microphone in socket 1 only: it must come out at full level on both sides.
    let lr: Vec<f32> = (0..4800).flat_map(|i| [(i as f32 * 0.05).sin() * 0.6, 0.0001]).collect(); let (l, r) = settle_input(0, &lr); assert_eq!(l, r); assert!(l.iter().fold(0f32, |a, b| a.max(*b)) > 0.59); let (_, r) = settle_input(101, &lr); assert!(r[7] == 0.0001); let st: Vec<f32> = (0..4800).flat_map(|i| [(i as f32 * 0.05).sin() * 0.6, (i as f32 * 0.07).sin() * 0.5]).collect(); let (l, r) = settle_input(0, &st); assert_ne!(l, r);
}
#[test] fn chains_build_save_and_load() {
    let d = std::env::temp_dir().join(format!("gl-chains-{}", std::process::id())); std::env::set_var("VS_DATA", &d); let mut p = Project::new("t", 120.);
    for c in &vs::chains::READY { let f = c.build(&mut p); assert!(f.len() > 1, "{}", c.name); let mut q = p.clone(); q.mixer[0].fx.clear(); q.mixer[0].vol = 0.8; q.mixer[4].fx = f; let noise: Vec<f32> = { let mut g = 3u32; (0..96000).map(|i| if i % 24000 < 12000 { vs::dsp::noise(&mut g) * 0.3 } else { 0. }).collect() }; let s = q.id(); q.samples.push(SampleRef { id: s, name: "n".into(), path: "n".into(), color: None }); let id = q.id(); q.clips.push(Clip { id, len: 16., kind: ClipKind::Audio { smp: s, offset: 0., gain: 1., insert: 4, x: Default::default() }, ..CLIP }); let mut b = Bank::new(); b.insert(s, Arc::new(Sample::new(noise.clone(), noise, SR))); let v = render(&q, &b, SR, true, None, |_| true).unwrap(); let pk = v.iter().fold(0f32, |a, x| a.max(x.abs())); let rms = (v[..96000].iter().map(|x| x * x).sum::<f32>() / 96000.).sqrt(); println!("{:24} peak {pk:.2} level {rms:.3}", c.name); assert!(v.iter().all(|x| x.is_finite()) && rms > 0.02 && pk < 2.5, "{}", c.name) }
    let mut f = vs::chains::READY[0].build(&mut p); f[1].p[3] = f32::NAN; f[2].p[0] = -9999.; vs::chains::save("My / voice", &f).unwrap(); let m = vs::chains::mine(); println!("{m:?}"); assert_eq!(m.len(), 1); let g = vs::chains::load(&m[0], &mut p).unwrap_or_default(); println!("{}", g.len()); if !g.is_empty() { assert!(g.iter().all(|x| x.p.iter().all(|v| v.is_finite()))); assert_eq!(g[2].p[0], -60.); assert!(g.iter().all(|x| f.iter().all(|y| y.id != x.id))) } f[1].p[3] = 0.; vs::chains::save("Two", &f).unwrap(); assert_eq!(vs::chains::load("Two", &mut p).unwrap().len(), f.len()); std::fs::write(d.join("chains/Bad.json"), "{").unwrap(); assert!(vs::chains::load("Bad", &mut p).is_err()); vs::chains::delete("Two"); assert_eq!(vs::chains::mine().len(), 2); let _ = std::fs::remove_dir_all(d);
}
