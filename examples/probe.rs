
// Runs real plugins listed in PLUGS (separated by |) through the host. Skipped when PLUGS is not set.
#[cfg(windows)] use vs::{model::*, vst::*};
#[cfg(windows)] fn main() {
    let Ok(l) = std::env::var("PLUGS") else { return };
    for path in l.split('|') { for g in scan_file(path).unwrap() {
        let t0 = std::time::Instant::now(); let (mut h, mut rt) = Host::load(path, &g.cid, "", 48000.).unwrap(); let load = t0.elapsed().as_millis(); let lv = [0f32; INSERTS]; let mut pk = [0f32; 3]; let mut ph = 0f32; let t0 = std::time::Instant::now();
        for b in 0..2250 { let mut l = [0f32; 64]; let mut r = [0f32; 64]; if !g.synth { for i in 0..64 { ph += 220. / 48000.; l[i] = (ph * 6.283).sin() * 0.3; r[i] = l[i] } } let ev: Vec<PEvent> = match b { 10 => vec![PEvent { on: true, pitch: 60, vel: 0.8, at: 5 }, PEvent { on: true, pitch: 67, vel: 0.8, at: 9 }], 750 => vec![PEvent { on: false, pitch: 60, vel: 0., at: 0 }, PEvent { on: false, pitch: 67, vel: 0., at: 0 }], _ => vec![] };
            let cx = vs::dsp::FxCtx { sr: 48000., sps: 6000., playing: true, pos: b as f64 * 64. / 6000., levels: &lv }; rt.process(&mut l, &mut r, &ev, &cx); let k = if b < 10 { 0 } else if b < 750 { 1 } else if b > 2100 { 2 } else { continue }; for x in l.iter().chain(&r) { assert!(x.is_finite()); pk[k] = pk[k].max(x.abs()) } }
        let cpu = t0.elapsed().as_secs_f32() / 3. * 100.; let st = h.state(); let w = h.open(&g.name); println!("{} | load {load} ms | before {:.3} playing {:.3} after {:.3} | cpu {cpu:.1}% | state {} chars | window {w:?}", g.name, pk[0], pk[1], pk[2], st.len());
        pump(900); if let Ok(d) = std::env::var("PLUGWAIT") { pump(d.parse().unwrap_or(0)) } drop(h); drop(rt); let (h2, rt2) = Host::load(path, &g.cid, &st, 48000.).unwrap(); println!("   reload with state: same size {}", h2.state().len().abs_diff(st.len()) < 400); drop(rt2); drop(h2); if g.synth { assert!(pk[1] > 0.01) }
    } }
}
#[cfg(windows)] fn pump(ms: u64) { use windows_sys::Win32::UI::WindowsAndMessaging::*; let t = std::time::Instant::now(); unsafe { let mut m: MSG = std::mem::zeroed(); while t.elapsed().as_millis() < ms as u128 { while PeekMessageW(&mut m, std::ptr::null_mut(), 0, 0, PM_REMOVE) != 0 { TranslateMessage(&m); DispatchMessageW(&m); } std::thread::sleep(std::time::Duration::from_millis(5)) } } }
#[cfg(not(windows))] fn main() {}
