//! VST3 hosting. The real host is Windows only; other systems get a stand-in so the rest of the app still builds and can be tested.
#[derive(Clone, Copy, Default)] pub struct PEvent { pub on: bool, pub pitch: u8, pub vel: f32, pub at: u32 }
#[derive(Clone, Debug, serde::Serialize, serde::Deserialize, PartialEq)] pub struct PlugInfo { pub path: String, pub cid: String, pub name: String, pub vendor: String, pub synth: bool }

#[cfg(windows)] pub use crate::vst_win::{scan_file, Host, PluginRt};
#[cfg(not(windows))] pub use stub::*;
#[cfg(not(windows))] mod stub {
    use super::*; use crate::dsp::FxCtx;
    pub struct PluginRt; impl PluginRt { pub fn process(&mut self, _l: &mut [f32], _r: &mut [f32], _e: &[PEvent], _c: &FxCtx) {} }
    pub struct Host; impl Host { pub fn load(_p: &str, _c: &str, _state: &str, _sr: f32) -> Result<(Host, Box<PluginRt>), String> { Err("Plugins need Windows.".into()) } pub fn state(&self) -> String { String::new() } pub fn open(&mut self, _title: &str) -> Result<(), String> { Ok(()) } pub fn idle(&mut self) {} pub fn is_open(&self) -> bool { false } }
    pub fn scan_file(_p: &str) -> Result<Vec<PlugInfo>, String> { Ok(vec![]) }
}
