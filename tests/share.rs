//! Songs shared between computers.
use vs::{files::*, model::*, share::*, sounds::*};
#[test] fn two_computers_and_one_folder() {
    let d = std::env::temp_dir().join("gl_share"); let _ = std::fs::remove_dir_all(&d); let (a, b) = (d.join("old"), d.join("cloud/Groundloop")); std::fs::create_dir_all(&a).unwrap(); std::fs::create_dir_all(&b).unwrap(); let dir = b.to_string_lossy().to_string();
    // a song with a sample moves with its samples folder and opens there
    let w = d.join("tone.wav"); write_wav(&w, &vec![0.3; 20000], 48000, Bits::B24).unwrap(); let mut p = template("House"); let id = p.id(); p.samples.push(SampleRef { id, name: "tone".into(), path: w.to_string_lossy().into(), color: None }); save_project(&mut p, &a.join("One.volt")).unwrap(); save_project(&mut template("Trap"), &a.join("Two.volt")).unwrap(); std::fs::write(b.join("Two.volt"), "theirs").unwrap();
    assert_eq!(copy_songs(&a, &b).unwrap(), 1); assert_eq!(std::fs::read_to_string(b.join("Two.volt")).unwrap(), "theirs", "never replaces a song"); std::fs::remove_dir_all(&a).unwrap(); std::fs::remove_file(&w).unwrap(); let one = b.join("One.volt"); let (_, bank, miss) = load_project(&one).unwrap(); assert!(miss.is_empty() && bank.len() == 1); assert_eq!(songs(&b).len(), 2);
    assert!(shared(&one, &dir) && !shared(&d.join("x.volt"), &dir));
    // who has it open
    assert!(others(&one).is_empty()); let c = Claim::new(&one).unwrap(); assert!(others(&one).is_empty(), "not myself"); assert_eq!(others_than(&one, "LAPTOP")[0].0, pc()); assert!(others_than(&one, "LAPTOP")[0].1 < 5); drop(c); assert!(others_than(&one, "LAPTOP").is_empty());
    std::fs::write(b.join("One.volt.LAPTOP-7.open"), "5").unwrap(); std::fs::write(b.join("One.volt.<b>.open".replace(['<', '>'], "!")), "5").unwrap(); std::fs::write(b.join("One.volt.HUGE.open"), vec![b'9'; 5000]).unwrap(); let mut o: Vec<String> = others(&one).into_iter().map(|x| x.0).collect(); o.sort(); assert_eq!(o, ["HUGE", "LAPTOP-7"]); assert_eq!(songs(&b).len(), 2);
    let x = print(&one).unwrap(); assert_eq!(print(&one), Some(x)); std::fs::write(&one, "changed").unwrap(); assert_ne!(print(&one), Some(x)); assert_eq!(ago(65), "just now"); assert_eq!(ago(3600), "60 minutes ago"); assert_eq!(ago(90000 * 2), "2 days ago");
}
