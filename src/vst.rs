//! VST3 hosting. The real host is Windows only; other systems get a stand-in so the rest of the app still builds and can be tested.
#[derive(Clone, Copy, Default)] pub struct PEvent { pub on: bool, pub pitch: u8, pub vel: f32, pub at: u32 }
#[derive(Clone, Debug, serde::Serialize, serde::Deserialize, PartialEq)] pub struct PlugInfo { pub path: String, pub cid: String, pub name: String, pub vendor: String, pub synth: bool }

/// The plugins found on this PC. A song only names the plugins it uses: it can never choose which file gets loaded.
static FOUND: std::sync::RwLock<Vec<PlugInfo>> = std::sync::RwLock::new(Vec::new());
pub fn allow(l: &[PlugInfo]) { if let Ok(mut f) = FOUND.write() { *f = l.to_vec() } }
/// Finds a song's plugin on this PC by its id. The file location stored in the song only breaks ties.
pub fn find(r: &crate::model::PluginRef) -> Result<String, String> { let f = FOUND.read().map_err(|_| "The plugin list isn't available.")?; let same = |p: &&PlugInfo| p.cid.eq_ignore_ascii_case(&r.cid); f.iter().find(|p| same(p) && p.path == r.path).or_else(|| f.iter().find(same)).map(|p| p.path.clone()).ok_or_else(|| "it isn't installed on this PC. If you just added it, press Look for plugins in Settings, Plugins.".into()) }
pub fn load(r: &crate::model::PluginRef, sr: f32) -> Result<(Host, Box<PluginRt>), String> { Host::load(&find(r)?, &r.cid, &r.state, sr) }

#[cfg(windows)] pub use crate::vst_win::{scan_file, Host, PluginRt};
#[cfg(not(windows))] pub use stub::*;
#[cfg(not(windows))] mod stub {
    use super::*; use crate::dsp::FxCtx;
    pub struct PluginRt; impl PluginRt { pub fn set_param(&mut self, _id: u32, _v: f64) {} pub fn latency(&self) -> usize { 0 } pub fn process(&mut self, _l: &mut [f32], _r: &mut [f32], _e: &[PEvent], _c: &FxCtx) {} }
    pub struct Host; impl Host { pub fn load(_p: &str, _c: &str, _state: &str, _sr: f32) -> Result<(Host, Box<PluginRt>), String> { Err("Plugins need Windows.".into()) } pub fn latency(&self) -> usize { 0 } pub fn state(&self) -> String { String::new() } pub fn open(&mut self, _title: &str) -> Result<(), String> { Ok(()) } pub fn idle(&mut self) {} pub fn is_open(&self) -> bool { false } pub fn params(&self) -> &[(u32, String)] { &[] } pub fn value(&self, _id: u32) -> f64 { 0.5 } pub fn show(&self, _id: u32, _v: f64) -> Option<String> { None } pub fn follow(&self, _id: u32, _v: f64) {} pub fn last_moved(&self) -> Option<u32> { None } }
    pub fn scan_file(_p: &str) -> Result<Vec<PlugInfo>, String> { Ok(vec![]) }
}
