//! Checks GitHub for a newer version, downloads its installer and starts it.
use crate::{files::data_dir, net};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{path::{Path, PathBuf}, sync::atomic::AtomicU32};

pub const NOW: &str = env!("CARGO_PKG_VERSION");
pub const PAGE: &str = "https://brokenv0lt.github.io/groundloop/";
const REPO: &str = "https://github.com/BrokenV0lt/groundloop/releases/";
fn repo() -> String { #[cfg(feature = "testfeed")] if let Ok(u) = std::env::var("GL_FEED") { return u } REPO.into() }

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)] #[serde(default)] pub struct Release { pub version: String, pub date: String, pub notes: Vec<String>, pub url: String, pub sha256: String, pub size: u64 }
/// Every version so far, newest first. The release workflow uses the same file.
pub fn history() -> Vec<Release> { serde_json::from_str(include_str!("../history.json")).unwrap_or_default() }
fn parts(v: &str) -> Option<[u32; 3]> { let mut i = v.split('.').map(|x| if x.len() < 6 { x.parse().ok() } else { None }); let r = [i.next()??, i.next()??, i.next()??]; if i.next().is_some() { None } else { Some(r) } }
pub fn newer(a: &str, b: &str) -> bool { matches!((parts(a), parts(b)), (Some(a), Some(b)) if a > b) }

/// Reads the newest release. `Ok(None)` means this version is current.
pub fn check() -> Result<Option<Release>, String> { read(&net::get(&format!("{}latest/download/latest.json", repo()), 256 << 10, None)?) }
fn read(d: &[u8]) -> Result<Option<Release>, String> {
    let mut r: Release = serde_json::from_slice(d).map_err(|_| "The update information couldn't be read.".to_string())?; if !newer(&r.version, NOW) { return Ok(None) }
    if !r.url.starts_with(&format!("{}download/v{}/", repo(), r.version)) || r.sha256.len() != 64 || !r.sha256.bytes().all(|b| b.is_ascii_hexdigit()) || r.size == 0 || r.size > 300 << 20 { return Err("The update information looks wrong, so nothing was downloaded.".into()) } r.notes.truncate(40); for n in &mut r.notes { *n = n.chars().take(400).collect() } Ok(Some(r))
}
/// Downloads the installer and keeps it only if it is exactly the published file.
pub fn download(r: &Release, prog: &AtomicU32) -> Result<PathBuf, String> {
    let d = net::get(&r.url, r.size as usize, Some(prog))?; let h: String = Sha256::digest(&d).iter().map(|b| format!("{b:02x}")).collect(); if d.len() as u64 != r.size || !h.eq_ignore_ascii_case(&r.sha256) || !d.starts_with(b"MZ") { return Err("The download didn't match the published file, so it was thrown away. Try again.".into()) }
    let dir = data_dir().join("Update"); let _ = std::fs::remove_dir_all(&dir); std::fs::create_dir_all(&dir).map_err(|e| format!("Couldn't save the update: {e}"))?; let f = dir.join(format!("Groundloop-Setup-{}.exe", r.version)); std::fs::write(&f, d).map_err(|e| format!("Couldn't save the update: {e}"))?; Ok(f)
}
/// Starts the installer, which waits for this app to close, replaces it and opens it again.
pub fn install(f: &Path) -> Result<(), String> {
    let mut c = std::process::Command::new(f); #[cfg(windows)] { use std::os::windows::process::CommandExt; if let Some(d) = std::env::current_exe().ok().and_then(|e| e.parent().map(Path::to_path_buf)).filter(|d| d.join("Uninstall.exe").is_file()) { c.args(["/S", "/UPDATE"]); c.raw_arg(format!("/D={}", d.display())); } } c.spawn().map(|_| ()).map_err(|e| format!("Couldn't start the update: {e}"))
}
/// Clears installers left from earlier updates.
pub fn tidy() { let _ = std::fs::remove_dir_all(data_dir().join("Update")); }

#[cfg(test)] mod tests { use super::*;
    #[test] fn versions() { assert!(newer("3.1.0", "3.0.9") && newer("3.10.0", "3.9.0") && newer("4.0.0", "3.99.99")); for v in ["3.1", "3.1.0.1", "x", "", "3.1.0-beta", "9999999.0.0"] { assert!(!newer(v, "0.0.1"), "{v}") } assert!(!newer("3.0.0", "3.0.0")) }
    #[test] fn refuses_bad_feeds() {
        let good = Release { version: "99.0.0".into(), url: format!("{REPO}download/v99.0.0/Groundloop-Setup-99.0.0.exe"), sha256: "a".repeat(64), size: 10, ..Default::default() }; let t = |r: &Release| read(&serde_json::to_vec(r).unwrap()); assert!(t(&good).unwrap().is_some()); assert!(t(&Release { version: "0.1.0".into(), ..good.clone() }).unwrap().is_none());
        for bad in [Release { url: "https://evil.com/x.exe".into(), ..good.clone() }, Release { url: "https://github.com/evil/groundloop/releases/download/v99.0.0/x.exe".into(), ..good.clone() }, Release { sha256: "zz".into(), ..good.clone() }, Release { size: 0, ..good.clone() }, Release { size: 1 << 40, ..good.clone() }] { assert!(t(&bad).is_err(), "{bad:?}") } assert!(read(b"<html>").is_err()) }
    #[test] fn history_matches_this_version() { let h = history(); assert_eq!(h[0].version, NOW); assert!(h.windows(2).all(|w| newer(&w[0].version, &w[1].version)) && h.iter().all(|r| !r.notes.is_empty())) }
}
