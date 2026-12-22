//! Colors and hand-drawn controls, following the Claude Design canvas.
use crate::{look::{palette, Pal}, model::*};
use egui::*;
use std::cell::Cell;

const fn h(x: u32) -> Color32 { Color32::from_rgb((x >> 16) as u8, (x >> 8) as u8, x as u8) }
pub const DARK: Color32 = h(0x0b0c10); pub const WHITE: Color32 = h(0xffffff);
/// What the interface draws with right now. Changes when the look settings change.
#[derive(Clone, Copy, PartialEq)] pub struct Skin { pub p: Pal, pub glow: bool, pub corners: u8, pub steps: u8, pub clips: u8, pub see: f32 }
const FIRST: Skin = Skin { p: Pal { a: 0xff2a4d, b: 0xff8a1f, bg: 0x07080b, p1: 0x101218, p2: 0x1b1e28, p3: 0x262a36, p4: 0x343a4a, ink: 0xf2f2f2, dim: 0xa3a8b8, card: 0x171a23, step: 0x252936, grid: 0x12141c, lit: 0x1b1f2a, line: 0x181a24, light: false }, glow: true, corners: 1, steps: 0, clips: 0, see: 0. };
thread_local! { static SKIN: Cell<Skin> = const { Cell::new(FIRST) }; }
pub fn skin() -> Skin { SKIN.with(|t| t.get()) }
#[derive(Clone, Copy)] pub struct Theme { pub a: Color32, pub b: Color32 }
pub fn th() -> Theme { let p = skin().p; Theme { a: h(p.a), b: h(p.b) } }
pub fn glow() -> bool { let s = skin(); s.glow && !s.p.light }
macro_rules! colors { ($($n:ident $f:ident),*) => { $(#[allow(non_snake_case)] #[inline] pub fn $n() -> Color32 { h(skin().p.$f) })* } }
colors!(BG bg, P1 p1, P2 p2, P3 p3, P4 p4, INK ink, DIM dim, CARD card, STEP step, GRID grid, LIT lit, LINE line);
#[allow(non_snake_case)] pub fn BARL() -> Color32 { mix(P4(), INK(), 0.25) }
pub fn over(c: Color32) -> Color32 { h(crate::look::over((c.r() as u32) << 16 | (c.g() as u32) << 8 | c.b() as u32)) }
/// Text and marks on the main color, and on the highlight.
#[allow(non_snake_case)] pub fn ON() -> Color32 { h(crate::look::over(skin().p.a)) }
#[allow(non_snake_case)] pub fn ONB() -> Color32 { h(crate::look::over(skin().p.b)) }
/// A sound's color: one of the built-in 24 or a custom one.
pub fn cc(c: u32) -> Color32 { let c = raw(c); let p = skin().p; h(if p.light && crate::look::contrast(c, p.p1) < 1.35 && crate::look::to_hsl(c).1 < 0.4 { crate::look::mix(c, 0x14161d, 0.28) } else { c }) }
pub fn raw(c: u32) -> u32 { if c >= 0x0100_0000 { c & 0xff_ffff } else { crate::look::COLORS[c as usize % 24] } }
pub fn c32(c: u32) -> Color32 { h(c) }
/// Large surfaces let the wallpaper through a little.
pub fn pane(c: Color32) -> Color32 { let s = skin().see; if s > 0. { Color32::from_rgba_unmultiplied(c.r(), c.g(), c.b(), ((1. - s) * 255.) as u8) } else { c } }
pub fn pane_(c: Color32) -> Color32 { pane(c) }
pub fn black(a: u8) -> Color32 { Color32::from_black_alpha(if skin().p.light { a / 3 } else { a }) }
pub fn rad_(n: u8) -> u8 { match skin().corners { 0 => n / 5, 1 => n, _ => ((n as u32 * 8 / 5) as u8).min(26) } }
/// Works out the palette again and restyles menus and text if anything changed.
pub fn apply(ctx: &Context, s: &crate::files::Settings, wall: bool) { let k = Skin { p: palette(&s.look, s.theme, ctx.input(|i| i.raw.system_theme).map(|t| t == egui::Theme::Dark)), glow: s.glow, corners: s.look.corners, steps: s.look.steps, clips: s.look.clips, see: if wall { s.look.see } else { 0. } }; if k != skin() || ctx.data(|d| d.get_temp::<bool>(egui::Id::new("styled"))).is_none() { SKIN.with(|t| t.set(k)); ctx.data_mut(|d| d.insert_temp(egui::Id::new("styled"), true)); style(ctx); ctx.send_viewport_cmd(ViewportCommand::SetTheme(if s.look.follow { SystemTheme::SystemDefault } else if k.p.light { SystemTheme::Light } else { SystemTheme::Dark })); } }
pub fn alpha(c: Color32, a: f32) -> Color32 { c.gamma_multiply(a) }
pub fn mix(a: Color32, b: Color32, t: f32) -> Color32 { let m = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t) as u8; Color32::from_rgb(m(a.r(), b.r()), m(a.g(), b.g()), m(a.b(), b.b())) }

pub fn fonts(ctx: &Context) {
    let mut f = FontDefinitions::empty(); let mut add = |n: &str, d: &'static [u8]| { f.font_data.insert(n.into(), std::sync::Arc::new(FontData::from_static(d))); };
    add("m", include_bytes!("../../assets/Inter_500Medium.ttf")); add("s", include_bytes!("../../assets/Inter_600SemiBold.ttf")); add("c", include_bytes!("../../assets/ChakraPetch_700Bold.ttf"));
    f.families.insert(FontFamily::Proportional, vec!["m".into()]); f.families.insert(FontFamily::Monospace, vec!["m".into()]); f.families.insert(FontFamily::Name("b".into()), vec!["s".into(), "m".into()]); f.families.insert(FontFamily::Name("d".into()), vec!["c".into(), "m".into()]); ctx.set_fonts(f);
}
fn style(ctx: &Context) {
    ctx.set_theme(if skin().p.light { egui::Theme::Light } else { egui::Theme::Dark }); ctx.all_styles_mut(|s| {
        s.interaction.selectable_labels = false; s.spacing.button_padding = vec2(12., 7.); s.spacing.item_spacing = vec2(6., 4.); s.spacing.interact_size.y = 30.; s.text_styles = [(TextStyle::Body, FontId::proportional(13.5)), (TextStyle::Button, FontId::proportional(13.5)), (TextStyle::Small, FontId::proportional(12.)), (TextStyle::Heading, FontId::new(24., FontFamily::Name("d".into()))), (TextStyle::Monospace, FontId::proportional(13.))].into();
        let v = &mut s.visuals; v.override_text_color = Some(INK()); v.panel_fill = BG(); v.window_fill = P2(); v.window_stroke = Stroke::new(1., P4()); v.extreme_bg_color = P2(); v.window_corner_radius = rad_(12).into(); v.menu_corner_radius = rad_(12).into(); v.selection.bg_fill = th().a; v.selection.stroke = Stroke::new(1., ON()); v.dark_mode = !skin().p.light; v.popup_shadow = Shadow { offset: [0, 10], blur: 34, spread: 0, color: black(200) }; v.window_shadow = v.popup_shadow;
        for w in [&mut v.widgets.inactive, &mut v.widgets.hovered, &mut v.widgets.active, &mut v.widgets.open, &mut v.widgets.noninteractive] { w.corner_radius = rad_(8).into(); w.bg_stroke = Stroke::NONE; w.expansion = 0. } v.widgets.inactive.weak_bg_fill = P2(); v.widgets.inactive.bg_fill = P4(); v.widgets.hovered.weak_bg_fill = P4(); v.widgets.hovered.bg_fill = P4(); v.widgets.active.weak_bg_fill = P4(); v.widgets.open.weak_bg_fill = P3(); v.widgets.noninteractive.bg_stroke = Stroke::new(1., P4());
    });
}
pub fn f(sz: f32) -> FontId { FontId::proportional(sz) } pub fn fb(sz: f32) -> FontId { FontId::new(sz, FontFamily::Name("b".into())) } pub fn fd(sz: f32) -> FontId { FontId::new(sz, FontFamily::Name("d".into())) }
pub fn text(p: &Painter, pos: Pos2, al: Align2, s: impl ToString, font: FontId, c: Color32) -> Rect { p.text(pos, al, s, font, c) }
/// Text cut with an ellipsis so it never runs past its box.
pub fn fit(p: &Painter, pos: Pos2, w: f32, s: &str, font: FontId, c: Color32) { let mut j = text::LayoutJob::simple_singleline(s.into(), font, c); j.wrap = text::TextWrapping::truncate_at_width(w.max(4.)); let g = p.layout_job(j); p.galley(pos - vec2(0., g.size().y / 2.), g, c); }
pub fn halo(p: &Painter, r: Rect, rad: u8, c: Color32, blur: u8) { if glow() { p.add(Shadow { offset: [0, 0], blur, spread: 0, color: c }.as_shape(r, rad)); } }
pub fn vgrad(p: &Painter, r: Rect, a: Color32, b: Color32) { let mut m = Mesh::default(); for (q, c) in [(r.left_top(), a), (r.right_top(), a), (r.right_bottom(), b), (r.left_bottom(), b)] { m.colored_vertex(q, c) } m.add_triangle(0, 1, 2); m.add_triangle(0, 2, 3); p.add(m); }

pub fn btn(ui: &Ui, r: Rect, id: impl std::hash::Hash + std::fmt::Debug, label: &str, on: bool) -> Response {
    let re = ui.interact(r, ui.id().with(("b", id)), Sense::click()); let c = if on { th().a } else if re.is_pointer_button_down_on() { P4() } else if re.hovered() { P3() } else { P2() }; let p = ui.painter();
    p.rect_filled(r, rad_(9), c); if re.has_focus() { p.rect_stroke(r, rad_(9), Stroke::new(2., th().b), StrokeKind::Inside); } let k = if on { ON() } else { INK() }; let w = r.width() - 12.; let g = p.layout_no_wrap(label.into(), f(13.), k); if g.size().x <= w { p.galley(r.center() - g.size() / 2., g, k); } else { fit(p, pos2(r.left() + 6., r.center().y), w, label, f(13.), k) }
    re.widget_info(|| WidgetInfo::selected(WidgetType::Button, true, on, label)); re.on_hover_cursor(CursorIcon::PointingHand)
}
/// A button with an arrow that opens a menu.
pub fn dropdown(ui: &Ui, r: Rect, id: impl std::hash::Hash + std::fmt::Debug, label: &str) -> Response {
    let re = ui.interact(r, ui.id().with(("d", id)), Sense::click()); let p = ui.painter(); p.rect_filled(r, rad_(9), if re.hovered() { P3() } else { P2() }); if re.has_focus() { p.rect_stroke(r, rad_(9), Stroke::new(2., th().b), StrokeKind::Inside); } fit(p, pos2(r.left() + 11., r.center().y), r.width() - 32., label, f(13.), INK());
    let c = pos2(r.right() - 14., r.center().y); p.line(vec![c + vec2(-4., -2.), c + vec2(0., 2.), c + vec2(4., -2.)], Stroke::new(1.6, DIM())); re.widget_info(|| WidgetInfo::labeled(WidgetType::ComboBox, true, label)); re
}
pub fn toggle(ui: &Ui, r: Rect, id: impl std::hash::Hash + std::fmt::Debug, label: &str, on: &mut bool) -> bool {
    let re = ui.interact(r, ui.id().with(("t", id)), Sense::click()); if re.clicked() { *on = !*on } let t = ui.ctx().animate_bool(re.id, *on); let p = ui.painter(); p.rect_filled(r, r.height() as u8 / 2, mix(P4(), th().a, t)); p.circle_filled(pos2(egui::lerp(r.left() + r.height() / 2.0..=r.right() - r.height() / 2., t), r.center().y), r.height() / 2. - 4., WHITE); if re.has_focus() { p.rect_stroke(r.expand(2.), rad_(18), Stroke::new(2., th().b), StrokeKind::Outside); } re.widget_info(|| WidgetInfo::selected(WidgetType::CheckBox, true, *on, label)); re.clicked()
}
pub fn arc(p: &Painter, c: Pos2, r: f32, a: f32, b: f32, s: Stroke) { let n = ((b - a).abs() * 9.) as usize + 2; p.line((0..=n).map(|i| { let t = a + (b - a) * i as f32 / n as f32; c + vec2(t.sin(), -t.cos()) * r }).collect(), s); }
pub enum KnobOut { None, Set(f32), Automate }
/// Knob with its name below. Drag up or down, scroll, double-click to reset; Shift is fine control.
pub fn knob(ui: &Ui, c: Pos2, rad: f32, id: impl std::hash::Hash + std::fmt::Debug, s: &Spec, v: f32, col: Color32, name: bool, auto: bool) -> KnobOut {
    let r = Rect::from_center_size(c + vec2(0., if name { 9. } else { 0. }), vec2((rad * 2. + 6.).max(if name { 62. } else { 0. }), rad * 2. + if name { 24. } else { 6. })); let re = ui.interact(r, ui.id().with(("k", id)), Sense::click_and_drag()); let mut out = KnobOut::None; let st = re.id.with("x"); let x0 = s.to01(v);
    if re.drag_started() { ui.data_mut(|d| d.insert_temp(st, x0)); }
    if re.dragged_by(PointerButton::Primary) { let fine = ui.input(|i| i.modifiers.shift); let d = re.drag_delta(); let x = (ui.data(|q| q.get_temp::<f32>(st)).unwrap_or(x0) + (d.x - d.y) / if fine { 1400. } else { 190. }).clamp(0., 1.); ui.data_mut(|q| q.insert_temp(st, x)); let n = s.from01(x); if n != v { out = KnobOut::Set(n) } ui.ctx().set_cursor_icon(CursorIcon::ResizeVertical); }
    if re.double_clicked() { out = KnobOut::Set(s.def) }
    if re.hovered() { let w = ui.input(|i| i.smooth_scroll_delta().y); if w != 0. && ui.input(|i| i.modifiers.ctrl) { out = KnobOut::Set(s.from01(x0 + w * 0.0008)) } }
    if re.has_focus() { let d = ui.input(|i| i.num_presses(Key::ArrowUp) as f32 - i.num_presses(Key::ArrowDown) as f32); if d != 0. { let st = if s.stepped() { 1. / (s.max - s.min) } else { 0.02 }; out = KnobOut::Set(s.from01(x0 + d * st)) } }
    re.context_menu(|ui| { ui.label(format!("{}: {}", s.name, s.show(v))); if ui.button("Reset").clicked() { out = KnobOut::Set(s.def); ui.close() } if auto && ui.button("Automate in the song").clicked() { out = KnobOut::Automate; ui.close() } });
    let hot = re.hovered() || re.dragged(); let p = ui.painter(); const A: f32 = 2.36; let w = (rad * 0.2).clamp(2.4, 4.); arc(p, c, rad, -A, A, Stroke::new(w, if hot { mix(P4(), INK(), 0.12) } else { P4() })); let from = if s.min < 0. { -A + 2. * A * s.to01(0.) } else { -A }; let a = -A + 2. * A * x0; if (a - from).abs() > 0.02 { arc(p, c, rad, from, a, Stroke::new(w, col)) }
    p.circle_filled(c, rad - w * 1.4, if hot { P3() } else { P2() }); let q = vec2(a.sin(), -a.cos()); p.line_segment([c + q * rad * 0.28, c + q * (rad - w * 1.6)], Stroke::new(2., INK()));
    if name { text(p, c + vec2(0., rad + 11.), Align2::CENTER_CENTER, if hot { s.show(v) } else { s.name.into() }, f(12.), if hot { INK() } else { DIM() }); } else if hot { re.clone().on_hover_text_at_pointer(format!("{} {}", s.name, s.show(v))); }
    re.widget_info(|| WidgetInfo::slider(true, v as f64, s.name)); out
}
pub const VOL: Spec = Spec { name: "Volume", min: 0., max: 1.25, def: 0.8, unit: Unit::Pct, log: false };
pub const PAN: Spec = Spec { name: "Pan", min: -1., max: 1., def: 0., unit: Unit::Pan, log: false };
pub const MIX: Spec = Spec { name: "Mix", min: 0., max: 1., def: 1., unit: Unit::Pct, log: false };
/// The app's mark: a loop broken by a bolt.
pub fn logo(p: &Painter, r: Rect, a: Color32, b: Color32) {
    use crate::icon::*; let k = r.width() / 256.; let c = r.min + vec2(RING.0, RING.1.mul_add(0., 128.)) * k; let q = |v: (f32, f32)| r.min + vec2(v.0, v.1) * k; let tau = std::f32::consts::TAU;
    for (x, y) in [(GAPS[0].1, GAPS[1].0), (GAPS[1].1, tau + GAPS[0].0)] { arc(p, c, RING.1 * k, x, y, Stroke::new(RING.2 * 2. * k, a)); }
    let v = BOLT; p.add(Shape::convex_polygon(vec![q(v[0]), q(v[1]), q(v[2]), q(v[5])], b, Stroke::NONE)); p.add(Shape::convex_polygon(vec![q(v[5]), q(v[2]), q(v[3]), q(v[4])], b, Stroke::NONE));
}
/// The 24 built-in colors, the user's own, and a picker for new ones. Returns the color that was picked.
pub fn swatches(ui: &mut Ui, cur: u32, mine: &mut Vec<u32>) -> Option<u32> {
    let mut out = None; ui.spacing_mut().item_spacing = vec2(5., 5.); let one = |ui: &mut Ui, c: u32, tip: String| { let tip = tip.as_str(); let (r, re) = ui.allocate_exact_size(vec2(26., 26.), Sense::click()); let re = re.on_hover_cursor(CursorIcon::PointingHand); ui.painter().rect_filled(r, rad_(7), cc(c)); if c == cur { ui.painter().rect_stroke(r, rad_(7), Stroke::new(2.5, INK()), StrokeKind::Inside); ui.painter().rect_stroke(r.shrink(2.5), rad_(5), Stroke::new(1.5, P1()), StrokeKind::Inside); } else if re.hovered() || re.has_focus() { ui.painter().rect_stroke(r, rad_(7), Stroke::new(2., INK()), StrokeKind::Inside); } re.widget_info(|| WidgetInfo::selected(WidgetType::RadioButton, true, c == cur, tip)); re };
    for row in 0..3 { ui.horizontal(|ui| for i in 0..8 { let c = row * 8 + i; if one(ui, c, format!("Color {}", c + 1)).clicked() { out = Some(c) } }); }
    if !mine.is_empty() { ui.horizontal_wrapped(|ui| { ui.set_max_width(250.); let mut del = None; for (i, c) in mine.iter().enumerate() { let re = one(ui, 0x0100_0000 | c, format!("My color {}", i + 1)).on_hover_text("Right-click to remove"); if re.clicked() { out = Some(0x0100_0000 | c) } if re.secondary_clicked() { del = Some(i) } } if let Some(i) = del { mine.remove(i); } }); }
    let id = ui.id().with("own"); let mut open = ui.data(|d| d.get_temp::<bool>(id)).unwrap_or(false); if ui.button(if open { "Hide the picker" } else { "Mix your own" }).clicked() { open = !open; ui.data_mut(|d| d.insert_temp(id, open)); }
    if open { let mut c = raw(cur); if picker(ui, &mut c) { out = Some(0x0100_0000 | c) } if cur >= 0x0100_0000 && !mine.contains(&(cur & 0xff_ffff)) && ui.button("Keep this color").clicked() { mine.insert(0, cur & 0xff_ffff); mine.truncate(8) } } out
}
/// A color picker: a square for strength and brightness, a bar for hue, and the color's code.
pub fn picker(ui: &mut Ui, c: &mut u32) -> bool {
    use crate::look::{hex, rgb}; let id = ui.id().with("hsv"); let old = *c; let [r, g, b] = rgb(*c); let (hi, lo) = (r.max(g).max(b), r.min(g).min(b)); let (h1, _, _) = crate::look::to_hsl(*c); let now = [h1, if hi > 0. { (hi - lo) / hi } else { 0. }, hi]; let to = |h: [f32; 3]| { let f = |n: f32| { let k = (n + h[0] * 6.) % 6.; h[2] - h[2] * h[1] * k.min(4. - k).clamp(0., 1.) }; hex([f(5.), f(3.), f(1.)]) };
    // Greys have no hue of their own, so the last one is remembered.
    let mut v = ui.data(|d| d.get_temp::<[f32; 3]>(id)).filter(|v| to(*v) == *c).unwrap_or(now); let p = ui.painter().clone(); let grab = |re: &Response| if re.dragged() || pressed(re) { re.interact_pointer_pos() } else { None };
    let (q, re) = ui.allocate_exact_size(vec2(236., 150.), Sense::click_and_drag()); if let Some(m) = grab(&re) { v[1] = ((m.x - q.left()) / q.width()).clamp(0., 1.); v[2] = 1. - ((m.y - q.top()) / q.height()).clamp(0., 1.) } let n = 16; let mut mesh = Mesh::default(); for y in 0..=n { for x in 0..=n { let (u, w) = (x as f32 / n as f32, y as f32 / n as f32); mesh.colored_vertex(q.min + vec2(u, w) * q.size(), c32(to([v[0], u, 1. - w]))) } } for y in 0..n { for x in 0..n { let i = (y * (n + 1) + x) as u32; let k = n as u32 + 1; mesh.add_triangle(i, i + 1, i + k); mesh.add_triangle(i + 1, i + k + 1, i + k) } } p.add(mesh);
    let at = q.min + vec2(v[1], 1. - v[2]) * q.size(); p.circle(at, 7., c32(to(v)), Stroke::new(2., WHITE)); p.circle_stroke(at, 8.5, Stroke::new(1., black(150))); re.widget_info(|| WidgetInfo::slider(true, v[2] as f64, "Strength and brightness"));
    let (q, re) = ui.allocate_exact_size(vec2(236., 18.), Sense::click_and_drag()); if let Some(m) = grab(&re) { v[0] = ((m.x - q.left()) / q.width()).clamp(0., 0.9999) } let mut mesh = Mesh::default(); for x in 0..=24 { let u = x as f32 / 24.; let c = c32(to([u * 0.9999, 1., 1.])); mesh.colored_vertex(pos2(q.left() + u * q.width(), q.top()), c); mesh.colored_vertex(pos2(q.left() + u * q.width(), q.bottom()), c); if x > 0 { let i = x * 2; mesh.add_triangle(i - 2, i - 1, i); mesh.add_triangle(i - 1, i + 1, i) } } p.add(mesh);
    let x = q.left() + v[0] * q.width(); p.rect(Rect::from_center_size(pos2(x, q.center().y), vec2(8., 22.)), 3, c32(to([v[0], 1., 1.])), Stroke::new(2., WHITE), StrokeKind::Inside); re.widget_info(|| WidgetInfo::slider(true, v[0] as f64, "Hue")); *c = to(v); ui.data_mut(|d| { d.insert_temp(id, v); });
    ui.horizontal(|ui| { let (r, _) = ui.allocate_exact_size(vec2(40., 28.), Sense::hover()); ui.painter().rect_filled(r, rad_(7), c32(*c)); let hid = id.with("hex"); let shown = format!("#{:06x}", *c); let mut s = ui.data(|d| d.get_temp::<String>(hid)).unwrap_or(shown.clone()); let re = ui.add(TextEdit::singleline(&mut s).desired_width(84.).char_limit(7).margin(Margin::symmetric(8, 6)).background_color(P3())); if re.has_focus() { if re.changed() { let h = s.trim_start_matches('#'); if h.len() == 6 { if let Ok(n) = u32::from_str_radix(h, 16) { *c = n } } } ui.data_mut(|d| { d.insert_temp(hid, s); }) } else { ui.data_mut(|d| { d.insert_temp(hid, shown); }) } });
    *c != old
}
/// A Color entry inside a menu, which stays open while colors are tried.
pub fn color_menu(ui: &mut Ui, cur: u32, mine: &mut Vec<u32>) -> Option<u32> { use containers::menu::{MenuConfig, SubMenuButton}; let mut o = None; SubMenuButton::new("Color").config(MenuConfig::new().close_behavior(PopupCloseBehavior::CloseOnClickOutside)).ui(ui, |ui| o = swatches(ui, cur, mine)); o }
pub fn wavef(p: &Painter, r: Rect, peaks: &[(f32, f32)], a: f32, b: f32, c: Color32) { let n = (r.width() / 1.5) as usize; if n == 0 || peaks.is_empty() { return } let clip = p.clip_rect(); let mut m = Mesh::default(); for i in 0..n { let x = r.left() + i as f32 * 1.5; if x < clip.left() - 2. || x > clip.right() { continue } let (s, e) = (a + (b - a) * i as f32 / n as f32, a + (b - a) * (i + 1) as f32 / n as f32); let (s, e) = (s as usize, (e as usize).max(s as usize + 1).min(peaks.len())); if s >= peaks.len() { break } let (lo, hi) = peaks[s..e].iter().fold((0f32, 0f32), |q, w| (q.0.min(w.0), q.1.max(w.1))); let h = r.height() / 2.; m.add_colored_rect(Rect::from_min_max(pos2(x, r.center().y - hi.min(1.) * h - 0.5), pos2(x + 1.2, r.center().y - lo.max(-1.) * h + 0.5)), c) } p.add(m); }

/// True while a press that began on this widget is held, and also for taps so quick that press and release land in one frame.
pub fn pressed(re: &Response) -> bool { re.is_pointer_button_down_on() || re.clicked() || re.secondary_clicked() }

/// The label that follows the pointer while something is dragged.
pub fn ghost(ctx: &Context, m: Pos2, n: &str) { let tp = ctx.layer_painter(LayerId::new(Order::Tooltip, egui::Id::new("dragging"))); let g = tp.layout_no_wrap(n.into(), fb(13.), ON()); let q = Rect::from_min_size(m + vec2(12., 6.), g.size() + vec2(20., 12.)); tp.rect_filled(q, rad_(8), th().a); tp.galley(q.min + vec2(10., 6.), g, ON()); }
