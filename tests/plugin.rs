#![cfg(windows)]
use vs::{files::*, model::*, vst::*};
#[test] fn hosts_a_vst3() {
    let path = std::env::var("TESTPLUG").unwrap(); let l = scan_file(&path).unwrap(); assert_eq!(l.len(), 1); assert!(l[0].synth); println!("{:?}", l[0]); allow(&l);
    let mk = |state: String| { let mut p = Project::new("t", 120.); p.mixer[0].fx.clear(); let id = p.id(); let mut c = template_channel(id); c.plugin = Some(PluginRef { path: path.clone(), cid: l[0].cid.clone(), name: l[0].name.clone(), state: state.into() }); p.channels.push(c); p.cur_mut().notes.insert(id, vec![Note { s: 0., l: 8., p: 69, v: 0.9 }]); render(&p, &Bank::new(), 48000., false, None, |_| true).unwrap() };
    let pk = |v: &[f32]| v.iter().fold(0f32, |a, x| a.max(x.abs())); let a = mk(String::new()); let full = pk(&a); assert!(full > 0.5); let z = a.chunks(2).take(48000).collect::<Vec<_>>().windows(2).filter(|w| w[0][0] < 0. && w[1][0] >= 0.).count(); println!("peak {full}, cycles in the first second {z}"); assert!((438..=441).contains(&z)); assert!(a[96200..].iter().all(|x| x.abs() < 1e-4), "note must stop");
    let (mut h, mut rt) = Host::load(&path, &l[0].cid, "", 48000.).unwrap(); h.open("Test").unwrap(); assert!(h.is_open()); let (mut x, mut y) = ([0f32; 64], [0f32; 64]); let lv = [0f32; INSERTS]; let cx = vs::dsp::FxCtx { sr: 48000., sps: 6000., playing: true, pos: 0., levels: &lv }; rt.process(&mut x, &mut y, &[], &cx); assert!(h.take_dirty()); let st = h.state(); drop(h); drop(rt); println!("saved state {st}");
    let b = mk(st); let q = pk(&b); println!("after turning the knob in the window: {q}"); assert!((q / full - 0.25).abs() < 0.02);
}
fn template_channel(id: Id) -> Channel { Channel { id, name: "p".into(), color: 0, inst: Inst::Plugin, p: [0.; PN], sample: None, vol: 0.8, pan: 0., mute: false, solo: false, insert: 0, plugin: None } }
