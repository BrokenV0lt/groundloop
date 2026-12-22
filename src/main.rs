#![cfg_attr(windows, windows_subsystem = "windows")]
use std::path::PathBuf;

fn main() {
    // Never load Windows libraries from the folder a song was opened from.
    #[cfg(windows)] unsafe { windows_sys::Win32::System::LibraryLoader::SetDllDirectoryW([0u16].as_ptr()); }
    let a: Vec<String> = std::env::args().collect();
    if a.get(1).is_some_and(|x| x == "--scan") { if let Some(f) = a.get(2) { if let Ok(l) = vs::vst::scan_file(f) { println!("VSCAN {}", serde_json::to_string(&l).unwrap_or_default()) } } let _ = std::io::Write::flush(&mut std::io::stdout()); vs::ui::quit(); std::process::exit(0) }
    if a.get(1).is_some_and(|x| x == "--write-icon") { let _ = std::fs::write(a.get(2).map(String::as_str).unwrap_or("app.ico"), vs::icon::ico(&vs::icon::PRESETS[0].1)); return }
    let file = a.get(1).map(PathBuf::from).filter(|p| p.is_file());
    std::panic::set_hook(Box::new(|i| { let _ = std::fs::write(vs::files::data_dir().join("crash.txt"), format!("Groundloop {}\n{i}\n", env!("CARGO_PKG_VERSION"))); }));
    let s = vs::files::Settings::load(); let ic = s.look.icon_with(&vs::look::palette(&s.look, s.theme, None));
    let o = eframe::NativeOptions { viewport: egui::ViewportBuilder::default().with_title("Groundloop").with_inner_size([1440., 900.]).with_min_inner_size([980., 620.]).with_icon(egui::IconData { rgba: vs::icon::render(64, &ic), width: 64, height: 64 }), centered: true, multisampling: 0, ..Default::default() };
    if let Err(e) = eframe::run_native("Groundloop", o, Box::new(|cc| Ok(Box::new(vs::ui::App::new(cc, file))))) { let m = format!("Groundloop couldn't open its window: {e}\n\nUpdating your graphics driver usually fixes this."); let _ = std::fs::write(vs::files::data_dir().join("crash.txt"), &m); rfd::MessageDialog::new().set_title("Groundloop").set_description(m).set_level(rfd::MessageLevel::Error).show(); }
}
