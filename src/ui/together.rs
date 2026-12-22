//! Songs shared between computers: the projects folder, and what to ask when two computers meet.
use super::*; use crate::share;
#[derive(Clone)] pub enum Ask { Elsewhere(PathBuf, String), Newer(PathBuf), Clash(PathBuf), Copy(PathBuf, PathBuf, usize) }
impl App {
    pub fn projects(&self) -> PathBuf { let p = PathBuf::from(&self.s.projects); if !self.s.projects.is_empty() && p.is_dir() { p } else { music_dir().join("Projects") } }
    /// Notes which song is open and what its file looked like, so changes from elsewhere can be noticed.
    pub(super) fn claim(&mut self) { let f = self.path.clone().filter(|f| share::shared(f, &self.s.projects)); self.disk = f.as_ref().and_then(|f| share::print(f)); self.disk_seen = self.disk; self.also = None; match f { Some(f) if self.claim.as_ref().is_some_and(|c| c.song == f) => { if let Some(c) = &self.claim { c.touch() } } Some(f) => self.claim = share::Claim::new(&f), None => self.claim = None } }
    /// True if another computer changed the file since it was opened or saved here.
    pub(super) fn clashes(&self, f: &Path) -> bool { self.path.as_deref() == Some(f) && self.disk.is_some() && share::print(f).is_some_and(|p| Some(p) != self.disk) }
    /// Every few seconds, looks for changes to the open song made on another computer.
    pub(super) fn watch(&mut self) {
        if self.claim.is_none() || self.watching || self.watch_at.elapsed().as_secs() < 5 { return } let Some(f) = self.path.clone() else { return }; self.watching = true; self.watch_at = Instant::now(); if self.claim_at.elapsed().as_secs() > 240 { self.claim_at = Instant::now(); if let Some(c) = &self.claim { c.touch() } }
        let (tx, ctx) = (self.bg.0.clone(), self.ctx.clone()); std::thread::spawn(move || { let (p, o) = (share::print(&f), share::others(&f)); let _ = tx.send(Bg::Shared(f, p, o)); ctx.request_repaint() });
    }
    pub(super) fn watched(&mut self, f: PathBuf, p: Option<u64>, o: Vec<(String, u64)>) {
        self.watching = false; if self.path.as_ref() != Some(&f) { return }
        if p.is_some() && p != self.disk && p != self.disk_seen { self.disk_seen = p; if self.dirty { self.say("Another computer saved this song too. When you save, you can choose which version to keep.") } else if self.ask_.is_none() { self.ask_ = Some(Ask::Newer(f)) } return }
        let who = o.iter().filter(|x| x.1 < 900).map(|x| x.0.clone()).next(); if who.is_some() && who != self.also { self.say(format!("This song is open on {} too. Save on one computer at a time.", who.clone().unwrap_or_default())) } self.also = who
    }
    pub fn use_folder(&mut self, f: Option<PathBuf>) {
        let old = self.projects(); if let Some(f) = &f { if let Err(e) = std::fs::create_dir_all(f) { self.say(format!("Couldn't use that folder: {e}")); return } } self.s.projects = f.map(|f| f.to_string_lossy().to_string()).unwrap_or_default(); self.s.save(); self.songs = None; let new = self.projects(); self.claim(); if new == old { return }
        let n = share::songs(&old).iter().filter(|s| !new.join(s.file_name().unwrap_or_default()).exists()).count(); if n > 0 { self.ask_ = Some(Ask::Copy(old, new, n)) } else { self.say("Songs will open and save there from now on") }
    }
    /// The songs in the projects folder, looked up again now and then.
    pub fn my_songs(&mut self) -> Vec<PathBuf> { if self.songs.as_ref().is_none_or(|s| s.0.elapsed().as_secs() > 4) { let mut l = share::songs(&self.projects()); l.truncate(25); self.songs = Some((Instant::now(), l)) } self.songs.as_ref().map(|s| s.1.clone()).unwrap_or_default() }
    pub(super) fn ask_dialog(&mut self, ctx: &Context) {
        let Some(a) = self.ask_.clone() else { return }; let name = |f: &Path| f.file_stem().unwrap_or_default().to_string_lossy().chars().take(40).collect::<String>();
        let (t, d, b): (&str, String, &[&str]) = match &a { Ask::Elsewhere(f, w) => ("Open on another computer", format!("{} looks like it's still open on {w}. Save and close it there first, and give your cloud app a moment to sync, or one computer's changes could be lost.", name(f)), &["Open anyway", "Cancel"]),
            Ask::Newer(f) => ("There's a newer version", format!("{} was saved on another computer. You have no unsaved changes here.", name(f)), &["Load the newer one", "Not now"]),
            Ask::Clash(f) => ("Changed on another computer", format!("{} was saved on another computer after you opened it here. Keeping both is the safe choice.", name(f)), &["Keep both", "Replace theirs", "Cancel"]), Ask::Copy(_, to, n) => ("Copy your songs too?", format!("You have {n} song{} in the old folder. Copy {} with the samples to {}? The originals stay where they are.", if *n == 1 { "" } else { "s" }, if *n == 1 { "it" } else { "them" }, to.to_string_lossy()), &["Copy them", "No thanks"]) };
        let mut hit = None; let m = Modal::new(Id2::new("together")).show(ctx, |ui| { ui.set_width(380.); ui.label(RichText::new(t).font(fd(20.))); ui.add_space(4.); ui.label(RichText::new(d).color(DIM())); ui.add_space(10.); ui.horizontal(|ui| for (i, n) in b.iter().enumerate() { if ui.button(*n).clicked() { hit = Some(i) } }) }); if hit.is_none() && m.should_close() { hit = Some(b.len() - 1) } let Some(i) = hit else { return }; self.ask_ = None;
        match (a, i) { (Ask::Elsewhere(f, _), 0) => self.open_file(&f), (Ask::Newer(f), 0) => self.open_file(&f), (Ask::Clash(f), 1) => { self.disk = None; self.save_to(f) }
            (Ask::Clash(f), 0) => { let n = name(&f); let me = share::pc(); let q = (0..100).map(|k| f.with_file_name(if k == 0 { format!("{n} ({me}).volt") } else { format!("{n} ({me} {}).volt", k + 1) })).find(|q| !q.exists()); if let Some(q) = q { self.save_to(q.clone()); if !self.dirty { self.say(format!("Saved here as {}. The other version is untouched.", name(&q))) } } }
            (Ask::Copy(a, b, _), 0) => { if self.busy.is_some() { self.say("Wait for the current job to finish, then choose the folder again."); return } self.busy = Some("Copying songs"); self.prog.store(0, Relaxed); let (tx, ctx) = (self.bg.0.clone(), self.ctx.clone()); std::thread::spawn(move || { let r = share::copy_songs(&a, &b).map(|n| format!("{n} song{} copied. Your cloud app will sync them.", if n == 1 { "" } else { "s" })); let _ = tx.send(Bg::Export(r)); ctx.request_repaint() }); } _ => {} }
    }
}
