fn main() {
    println!("cargo:rerun-if-changed=assets/app.rc"); println!("cargo:rerun-if-changed=assets/app.ico");
    if std::env::var("CARGO_CFG_WINDOWS").is_ok() {
        let out = std::env::var("OUT_DIR").unwrap(); let o = format!("{out}/app.o");
        let ok = std::process::Command::new("x86_64-w64-mingw32-windres").args(["-I", "assets", "assets/app.rc", "-O", "coff", "-o", &o]).status().is_ok_and(|s| s.success());
        if ok { println!("cargo:rustc-link-arg-bins={o}") }
    }
}
