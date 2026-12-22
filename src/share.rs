//! Working on the same songs from more than one computer, through a folder that a cloud app keeps in sync.
//! While a song is open, a small file beside it says which computer has it. Each computer writes only its own, so they never collide.
use std::{fs, path::{Path, PathBuf}, sync::OnceLock, time::{SystemTime, UNIX_EPOCH}};

pub fn pc() -> String { let n = std::env::var("COMPUTERNAME").or_else(|_| std::env::var("HOSTNAME")).unwrap_or_default(); let n: String = n.chars().filter(|c| c.is_ascii_alphanumeric() || "-_".contains(*c)).take(40).collect(); if n.is_empty() { "This-PC".into() } else { n } }
/// Cloud folders found on this computer, with the name of each.
pub fn clouds() -> &'static [(String, PathBuf)] {
    static C: OnceLock<Vec<(String, PathBuf)>> = OnceLock::new(); C.get_or_init(|| { let mut o: Vec<(String, PathBuf)> = vec![]; let mut add = |n: &str, p: PathBuf| if p.is_dir() && !o.iter().any(|x| x.1 == p) { o.push((n.into(), p)) };
        for k in ["OneDrive", "OneDriveConsumer", "OneDriveCommercial"] { if let Some(p) = std::env::var_os(k) { add("OneDrive", p.into()) } }
        if let Some(h) = std::env::var_os("USERPROFILE").or(std::env::var_os("HOME")).map(PathBuf::from) { for (n, d) in [("OneDrive", "OneDrive"), ("Dropbox", "Dropbox"), ("Google Drive", "Google Drive"), ("Google Drive", "My Drive"), ("iCloud Drive", "iCloudDrive")] { add(n, h.join(d)) } }
        #[cfg(windows)] for l in 'D'..='Z' { add("Google Drive", PathBuf::from(format!("{l}:\\My Drive"))) } o })
}
/// True for songs kept where another computer can reach them.
pub fn shared(f: &Path, projects: &str) -> bool { (!projects.is_empty() && f.starts_with(projects)) || clouds().iter().any(|c| f.starts_with(&c.1)) }
/// Identifies what's in a file, to tell whether another computer changed it.
pub fn print(f: &Path) -> Option<u64> { use std::hash::{Hash, Hasher}; if fs::metadata(f).ok()?.len() > 64 << 20 { return None } let d = fs::read(f).ok()?; let mut h = std::collections::hash_map::DefaultHasher::new(); d.hash(&mut h); Some(h.finish()) }
fn now() -> u64 { SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs()) }

/// Says that this computer has a song open, until it is dropped.
pub struct Claim { pub song: PathBuf, file: PathBuf }
impl Claim {
    pub fn new(song: &Path) -> Option<Self> { let n = song.file_name()?.to_string_lossy().to_string(); let c = Claim { song: song.into(), file: song.with_file_name(format!("{n}.{}.open", pc())) }; c.touch(); Some(c) }
    pub fn touch(&self) { let _ = fs::write(&self.file, now().to_string()); }
}
impl Drop for Claim { fn drop(&mut self) { let _ = fs::remove_file(&self.file); } }
/// Other computers that have this song open, with the seconds since each was last seen.
pub fn others(song: &Path) -> Vec<(String, u64)> { others_than(song, &pc()) }
pub fn others_than(song: &Path, me: &str) -> Vec<(String, u64)> {
    let (Some(n), Some(d)) = (song.file_name().map(|n| format!("{}.", n.to_string_lossy())), song.parent()) else { return vec![] }; let Ok(r) = fs::read_dir(d) else { return vec![] };
    r.flatten().filter_map(|e| { let f = e.file_name().to_string_lossy().to_string(); let who = f.strip_prefix(&n)?.strip_suffix(".open")?.to_string(); if who.is_empty() || who.len() > 40 || who == me || !who.chars().all(|c| c.is_ascii_alphanumeric() || "-_".contains(c)) { return None } let t: u64 = if e.metadata().ok()?.len() > 32 { 0 } else { fs::read_to_string(e.path()).ok()?.trim().parse().unwrap_or(0) }; Some((who, now().saturating_sub(t))) }).collect()
}
/// "5 minutes ago"
pub fn ago(s: u64) -> String { let n = |k: u64, w: &str| format!("{k} {w}{} ago", if k == 1 { "" } else { "s" }); match s { 0..=119 => "just now".into(), s if s < 7200 => n(s / 60, "minute"), s if s < 172_800 => n(s / 3600, "hour"), s if s < 86400 * 400 => n(s / 86400, "day"), _ => "a while ago".into() } }
/// The songs in a folder, newest first.
pub fn songs(d: &Path) -> Vec<PathBuf> { let mut v: Vec<(SystemTime, PathBuf)> = fs::read_dir(d).map(|r| r.flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|x| x.eq_ignore_ascii_case("volt"))).filter_map(|p| Some((fs::metadata(&p).ok()?.modified().ok()?, p))).collect()).unwrap_or_default(); v.sort(); v.reverse(); v.into_iter().map(|x| x.1).collect() }
/// Copies every song and its samples folder into another folder. Anything already there is left alone. Returns how many songs were copied.
pub fn copy_songs(from: &Path, to: &Path) -> Result<usize, String> {
    fn tree(a: &Path, b: &Path, k: u32) -> std::io::Result<()> { if k > 6 { return Ok(()) } fs::create_dir_all(b)?; for e in fs::read_dir(a)?.flatten() { let (p, q) = (e.path(), b.join(e.file_name())); if p.is_dir() { tree(&p, &q, k + 1)? } else if !q.exists() { fs::copy(&p, &q)?; } } Ok(()) }
    let mut n = 0; for s in songs(from) { let name = s.file_name().unwrap_or_default().to_owned(); let q = to.join(&name); if q.exists() { continue } let e = |x: std::io::Error| format!("Couldn't copy {}: {x}", name.to_string_lossy()); let sub = format!("{} samples", s.file_stem().unwrap_or_default().to_string_lossy()); if from.join(&sub).is_dir() { tree(&from.join(&sub), &to.join(&sub), 0).map_err(e)? } fs::copy(&s, &q).map_err(e)?; n += 1 } Ok(n)
}
