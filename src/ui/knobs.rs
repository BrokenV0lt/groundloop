//! Automating a plugin's knobs: pick one from a searchable list, or just move it in the plugin's window.
use super::*;
impl App {
    /// The button that adds a plugin knob to the song.
    pub fn knob_button(&mut self, ui: &mut Ui, r: Rect, id: Id) {
        let Some(h) = self.hosts.get(&id) else { return }; let last = h.last_moved().and_then(|p| h.params().iter().find(|x| x.0 == p).cloned()); let label = last.as_ref().map_or("Automate a knob".to_string(), |l| format!("Automate {}", l.1)); let re = dropdown(ui, r, ("pauto", id), ""); { let p = ui.painter(); p.rect_filled(r, rad_(9), if re.hovered() { P4() } else { P3() }); fit(p, pos2(r.left() + 12., r.center().y), r.width() - 34., &label, f(13.), INK()); let c = pos2(r.right() - 14., r.center().y); p.line(vec![c + vec2(-4., -2.), c + vec2(0., 2.), c + vec2(4., -2.)], Stroke::new(1.6, DIM())); } let re = re.on_hover_text("Makes a knob in this plugin move during the song. Move a knob in the plugin's window and it shows up here."); let mut pick = None;
        Popup::menu(&re).close_behavior(PopupCloseBehavior::CloseOnClickOutside).show(|ui| { ui.set_width(270.); let h = &self.hosts[&id]; let all = h.params(); if let Some((p, n)) = &last { ui.label(RichText::new("The knob you moved last").color(DIM())); if ui.button(n).clicked() { pick = Some(*p) } ui.separator(); }
            if all.is_empty() { ui.label("This plugin doesn't offer any knobs to automate."); return } let k = ui.id().with(("kq", id)); let mut q: String = ui.data(|d| d.get_temp(k)).unwrap_or_default(); ui.add(TextEdit::singleline(&mut q).hint_text(format!("Search {} knobs", all.len())).desired_width(250.).margin(Margin::symmetric(8, 6))); ui.data_mut(|d| d.insert_temp(k, q.clone())); let q = q.to_lowercase();
            ScrollArea::vertical().max_height(290.).min_scrolled_height(290.).auto_shrink([false, false]).show(ui, |ui| { let mut n = 0; for (p, name) in all.iter().filter(|x| q.is_empty() || x.1.to_lowercase().contains(&q)) { n += 1; if n > 300 { ui.label(RichText::new("Type to see more").color(DIM())); break } if ui.add(Button::new(name).truncate()).clicked() { pick = Some(*p) } } if n == 0 { ui.label(RichText::new("No knob matches that").color(DIM())); } }); if pick.is_some() { ui.close() } });
        if let Some(p) = pick { let h = &self.hosts[&id]; let v = h.value(p) as f32; let n = h.params().iter().find(|x| x.0 == p).map(|x| x.1.clone()).unwrap_or_default(); let who = self.p.target_spec(Target::PlugParam(id, p)).map(|x| x.1).unwrap_or_default(); self.add_auto(Target::PlugParam(id, p), format!("{who} {n}").chars().take(60).collect(), v) }
    }
    /// Keeps the knobs in plugin windows moving along with the song.
    pub(super) fn follow_knobs(&mut self) {
        if !self.song || !self.playing() || self.hosts.is_empty() { return } let pos = self.a.shared.pos() as f32;
        for c in &self.p.clips { let ClipKind::Auto(a) = c.kind else { continue }; if c.mute || self.p.track_mute[c.track] || pos < c.start || pos >= c.start + c.len { continue } if let Some(a) = self.p.autos.iter().find(|x| x.id == a) { if let Target::PlugParam(id, p) = a.target { if let Some(h) = self.hosts.get(&id) { h.follow(p, a.at(pos - c.start + c.off) as f64) } } } }
    }
}
