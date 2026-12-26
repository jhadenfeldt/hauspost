//! Measures the priority model on this computer: `cargo run --release --example priority FOLDER`.

use hauspost_core::priority::{Mail, Priority};
use std::time::Instant;

fn memory() -> String {
    let status = std::fs::read_to_string("/proc/self/status").unwrap_or_default();
    status.lines().filter(|l| l.starts_with("VmRSS") || l.starts_with("VmHWM")).map(|l| l.replace('\t', " ")).collect::<Vec<_>>().join(", ")
}

fn main() {
    let folder = std::env::args().nth(1).expect("the folder of the model");
    println!("before: {}", memory());
    let start = Instant::now();
    let mut priority = Priority::open(folder.as_ref()).unwrap();
    println!("opened in {:?}, {}", start.elapsed(), memory());
    let preview = "Hi, ich habe den Entwurf angehängt. Sag mir bitte bis Freitag, ob das so passt, dann schicke ich ihn am Montag weiter an die anderen. ".repeat(2);
    let mail: Vec<Mail> = (0..20)
        .map(|n| Mail { account: 1, thread: String::new(), sender: "Nora Lindqvist".into(), subject: format!("Entwurf {n}"), preview: preview.clone(), known: false })
        .collect();
    let start = Instant::now();
    priority.sort(&mail).unwrap();
    println!("{:?} for each message, {}", start.elapsed() / 20, memory());
}
