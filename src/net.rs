//! Downloads over HTTPS from GitHub, and nowhere else.
use std::sync::atomic::{AtomicU32, Ordering::Relaxed};

pub const HOSTS: [&str; 3] = ["github.com", "objects.githubusercontent.com", "release-assets.githubusercontent.com"];
/// Splits an address into host, port and path, refusing anything that isn't HTTPS on one of GitHub's own hosts.
fn split(url: &str) -> Result<(bool, String, u16, String), String> {
    #[cfg(feature = "testfeed")] if let Some(r) = url.strip_prefix("http://127.0.0.1:") { let (p, q) = r.split_once('/').ok_or("bad address")?; return Ok((false, "127.0.0.1".into(), p.parse().map_err(|_| "bad port")?, format!("/{q}"))) }
    let r = url.strip_prefix("https://").ok_or("The update address isn't secure.")?; let (h, p) = r.split_once('/').ok_or("The update address is incomplete.")?; if !HOSTS.contains(&h) || p.chars().any(|c| c.is_control() || c.is_whitespace()) { return Err("The update address isn't on GitHub.".into()) } Ok((true, h.into(), 443, format!("/{p}")))
}
/// Downloads a file of at most `max` bytes. `prog` goes from 0 to 100.
pub fn get(url: &str, max: usize, prog: Option<&AtomicU32>) -> Result<Vec<u8>, String> {
    let mut url = url.to_string(); for _ in 0..6 { let (tls, h, port, path) = split(&url)?; match fetch(tls, &h, port, &path, max, prog)? { Got::Body(b) => return Ok(b), Got::Moved(to) => url = if to.starts_with('/') { format!("{}://{h}{}{to}", if tls { "https" } else { "http" }, if tls { String::new() } else { format!(":{port}") }) } else { to } } } Err("The update address moved too many times.".into())
}
enum Got { Body(Vec<u8>), Moved(String) }

#[cfg(windows)] fn fetch(tls: bool, host: &str, port: u16, path: &str, max: usize, prog: Option<&AtomicU32>) -> Result<Got, String> {
    use std::ptr::{null, null_mut}; use windows_sys::Win32::Networking::WinHttp::*; struct H(*mut std::ffi::c_void); impl Drop for H { fn drop(&mut self) { if !self.0.is_null() { unsafe { WinHttpCloseHandle(self.0); } } } }
    let w = |s: &str| s.encode_utf16().chain([0]).collect::<Vec<u16>>(); let off = || "Couldn't reach GitHub. Check your internet connection.".to_string(); let ok = |x: i32| if x == 0 { Err(off()) } else { Ok(()) };
    unsafe {
        let s = H(WinHttpOpen(w(concat!("Groundloop/", env!("CARGO_PKG_VERSION"))).as_ptr(), WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, null(), null(), 0)); if s.0.is_null() { return Err(off()) } WinHttpSetTimeouts(s.0, 10_000, 10_000, 20_000, 30_000); let c = H(WinHttpConnect(s.0, w(host).as_ptr(), port, 0)); if c.0.is_null() { return Err(off()) }
        let r = H(WinHttpOpenRequest(c.0, w("GET").as_ptr(), w(path).as_ptr(), null(), null(), null(), if tls { WINHTTP_FLAG_SECURE } else { 0 })); if r.0.is_null() { return Err(off()) } let never = WINHTTP_OPTION_REDIRECT_POLICY_NEVER; WinHttpSetOption(r.0, WINHTTP_OPTION_REDIRECT_POLICY, &never as *const u32 as *const _, 4);
        ok(WinHttpSendRequest(r.0, null(), 0, null(), 0, 0, 0))?; ok(WinHttpReceiveResponse(r.0, null_mut()))?;
        let mut code = 0u32; let mut n = 4u32; ok(WinHttpQueryHeaders(r.0, WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER, null(), &mut code as *mut u32 as *mut _, &mut n, null_mut()))?;
        if matches!(code, 301 | 302 | 303 | 307 | 308) { let mut b = vec![0u16; 8192]; let mut n = 16384u32; ok(WinHttpQueryHeaders(r.0, WINHTTP_QUERY_LOCATION, null(), b.as_mut_ptr() as *mut _, &mut n, null_mut()))?; return Ok(Got::Moved(String::from_utf16_lossy(&b[..n as usize / 2]))) } if code != 200 { return Err(if code == 404 { "No update has been published yet.".into() } else { format!("GitHub answered with error {code}. Try again later.") }) }
        let mut len = 0u32; let mut n = 4u32; WinHttpQueryHeaders(r.0, WINHTTP_QUERY_CONTENT_LENGTH | WINHTTP_QUERY_FLAG_NUMBER, null(), &mut len as *mut u32 as *mut _, &mut n, null_mut()); let mut o: Vec<u8> = Vec::with_capacity((len as usize).min(max)); let mut b = vec![0u8; 65536];
        loop { let mut got = 0u32; ok(WinHttpReadData(r.0, b.as_mut_ptr() as *mut _, b.len() as u32, &mut got))?; if got == 0 { break } o.extend_from_slice(&b[..got as usize]); if o.len() > max { return Err("The download is bigger than it should be.".into()) } if let (Some(p), true) = (prog, len > 0) { p.store((o.len() as u64 * 100 / len as u64).min(100) as u32, Relaxed) } }
        if len > 0 && o.len() != len as usize { return Err("The download was cut off. Try again.".into()) } Ok(Got::Body(o))
    }
}
/// Only for building and testing on other systems.
#[cfg(not(windows))] fn fetch(tls: bool, host: &str, port: u16, path: &str, max: usize, prog: Option<&AtomicU32>) -> Result<Got, String> {
    let o = std::process::Command::new("curl").args(["-sf", "--max-time", "60", "-w", "%{stderr}%{http_code} %{redirect_url}", &format!("{}://{host}:{port}{path}", if tls { "https" } else { "http" })]).output().map_err(|e| e.to_string())?; let e = String::from_utf8_lossy(&o.stderr).to_string(); let (code, to) = e.split_once(' ').unwrap_or(("0", "")); if code.starts_with('3') { return Ok(Got::Moved(to.replace(":443/", "/"))) } if code == "404" { return Err("No update has been published yet.".into()) } if code != "200" { return Err("Couldn't reach GitHub. Check your internet connection.".into()) } if o.stdout.len() > max { return Err("The download is bigger than it should be.".into()) } if let Some(p) = prog { p.store(100, Relaxed) } Ok(Got::Body(o.stdout))
}
#[cfg(test)] mod tests { #[test] fn only_github() { for u in ["http://github.com/a", "https://github.com.evil.com/a", "https://evil.com/github.com/", "https://user@github.com/a", "https://github.com:8443/a", "file:///c:/x", "https://github.com/a b", "https://raw.githubusercontent.com/x/y"] { assert!(super::split(u).is_err(), "{u}") } assert!(super::split("https://github.com/BrokenV0lt/groundloop/releases/latest/download/latest.json").is_ok()) } }
