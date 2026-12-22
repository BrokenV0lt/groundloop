//! Plays and records through an interface's own driver. Needs the pretend driver from testasio, registered as "Pretend Interface".
#![cfg(windows)]
use std::{sync::{atomic::Ordering::Relaxed, Arc}, time::Duration};
use vs::{audio::*, engine::*, files::*, model::*, sounds::*};
fn wait(ms: u64) { std::thread::sleep(Duration::from_millis(ms)) }
fn open(p: &Project, s: &Settings) -> Audio { Audio::start(s, |sr, sh| Engine::new(sr, Arc::new(p.clone()), sh)) }
#[test] fn plays_and_records_through_an_interface() {
    if !drivers().contains(&"Pretend Interface".to_string()) { println!("no pretend interface here, skipped"); return } println!("{:?}", drivers());
    let mut p = Project::new("t", 120.); p.mixer[0].fx.clear(); let id = p.add_sound(sound("Rim")); let t = p.channels[0].insert as usize; p.mixer[t].fx.clear(); p.cur_mut().notes.insert(id, vec![NOTE, Note { s: 8., ..NOTE }]); let s = Settings { driver: "Pretend Interface".into(), rate: 48000, in_ch: 1, ..Default::default() };
    for round in 0..3 {
        let mut a = open(&p, &s); assert!(a.interface(), "{:?} {:?}", a.error, a.note); assert_eq!((a.sr, a.frames, a.in_total), (48000., 256, 4)); assert_eq!(in_choices(a.in_total, &a.in_names)[1].0, "Input 1, Mic/Line"); assert!((a.delay() - 640. / 48000.).abs() < 1e-6);
        a.shared.rec_at.store(f64::NAN.to_bits(), Relaxed); a.start_input(&s).unwrap(); a.shared.arm.store(true, Relaxed); a.shared.playing.store(true, Relaxed); a.send(Cmd::Song(false)); a.send(Cmd::Play(0.)); let mut v = vec![]; for _ in 0..30 { wait(100); while let Ok(x) = a.rec.as_mut().unwrap().pop() { v.push(x) } }
        let at = f64::from_bits(a.shared.rec_at.load(Relaxed)); let l: Vec<f32> = v.iter().step_by(2).copied().collect(); let hit: Vec<usize> = { let mut o: Vec<usize> = vec![]; for (i, x) in l.iter().enumerate() { if x.abs() > 0.01 && o.last().is_none_or(|k| i - k > 5000) { o.push(i) } } o };
        // Where each hit lands in the song after the delay is taken off. They must sit exactly where they were played: steps 0, 8, 16...
        let steps: Vec<f64> = hit.iter().map(|h| at + (*h as f64 - a.delay() as f64 * 48000.) / 6000.).collect(); println!("round {round}: began at {at}, hits land on {steps:?}, late {}", a.shared.late.load(Relaxed)); assert!(hit.len() >= 3); for s in &steps { let e = (s / 8.).round() * 8. - s; assert!(e.abs() < 0.02, "off by {} ms", e * 125.) }
        // Input 2 is a tone at a quarter of full level, and automatic listens to both. Three and four are silent.
        let two = Settings { in_ch: 2, ..s.clone() }; a.start_input(&two).unwrap(); wait(400); let k = f32::from_bits(a.shared.in_peak.load(Relaxed)); println!("input 2 level {k}"); assert!((k - 0.25).abs() < 0.01); let st = Settings { in_ch: 103, ..s.clone() }; a.start_input(&st).unwrap(); wait(300); assert_eq!(a.shared.in_peak.load(Relaxed), 0); a.stop_input(); wait(50); a.stop_input();
        a.panel(); assert!(a.lost().is_some(), "changing the driver's settings asks for a restart"); assert!(a.lost().is_none()); a.silence(); assert!(!a.ok());
    }
    std::env::set_var("ASIO_BUSY", "1"); let a = open(&p, &s); println!("{:?}", a.note); assert!(!a.interface() && a.note.as_ref().is_some_and(|n| n.contains("in use") && n.contains("Windows audio"))); let gone = Settings { driver: "Unplugged".into(), ..s }; let a = open(&p, &gone); println!("{:?} {}", a.note, a.ok()); assert!(a.note.is_some());
}
