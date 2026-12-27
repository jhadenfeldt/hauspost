//! A record of what the app did, for finding faults. It stays on the device until the user shares
//! it, so it names mail servers but holds no passwords, addresses, or anything from a message.

use crate::{Error, Result};
use std::fs::{self, File, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, Once, PoisonError};

/// With more than this, the older half goes.
const MOST: u64 = 600_000;

struct Log {
    path: PathBuf,
    file: File,
    size: u64,
}

static LOG: Mutex<Option<Log>> = Mutex::new(None);

fn log() -> MutexGuard<'static, Option<Log>> {
    LOG.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Writes a line, once [`start`] was called.
macro_rules! note {
    ($($text:tt)*) => { $crate::log::write(&format!($($text)*)) };
}
pub(crate) use note;

/// Everything from now on is added to this file.
pub fn start(path: &Path) -> std::io::Result<()> {
    *log() = Some(open(path)?);
    static PANICS: Once = Once::new();
    PANICS.call_once(|| {
        let before = std::panic::take_hook();
        std::panic::set_hook(Box::new(move |info| {
            // Without its message, which could quote mail.
            if let Some(place) = info.location() {
                note!("fault at {place}");
            }
            before(info);
        }));
    });
    Ok(())
}

fn open(path: &Path) -> std::io::Result<Log> {
    let file = OpenOptions::new().create(true).append(true).open(path)?;
    Ok(Log { path: path.into(), size: file.metadata()?.len(), file })
}

/// Adds a line with the time. A log that cannot be written must not stop anything.
pub fn write(text: &str) {
    let line = format!("{} {}\n", jiff::Zoned::now().strftime("%m-%d %H:%M:%S%.3f"), without_addresses(text.trim_end()));
    let mut log = log();
    let Some(l) = log.as_mut() else { return };
    if l.file.write_all(line.as_bytes()).is_ok() {
        l.size += line.len() as u64;
    }
    if l.size > MOST {
        let old = fs::read(&l.path).unwrap_or_default();
        let half = &old[old.len() / 2..];
        let start = half.iter().position(|b| *b == b'\n').map_or(0, |at| at + 1);
        if fs::write(&l.path, &half[start..]).is_ok()
            && let Ok(shorter) = open(&l.path)
        {
            *l = shorter;
        }
    }
}

pub fn read() -> String {
    let path = log().as_ref().map(|l| l.path.clone());
    match path.map(fs::read) {
        Some(Ok(text)) => String::from_utf8_lossy(&text).into_owned(),
        Some(Err(e)) => format!("The log cannot be read: {}", e.kind()),
        None => "The log could not be started.".into(),
    }
}

pub fn clear() {
    if let Some(l) = log().as_mut()
        && l.file.set_len(0).is_ok()
    {
        l.size = 0;
    }
}

/// Servers like to put addresses in their answers, and the ids of messages look the same.
fn without_addresses(text: &str) -> String {
    let ends = |c: char| c.is_whitespace() || "<>()[]{}\"',;=&?".contains(c);
    text.split_inclusive(ends)
        .map(|word| {
            let bare = word.trim_end_matches(ends);
            if bare.contains('@') || bare.contains("%40") { format!("…@…{}", &word[bare.len()..]) } else { word.to_string() }
        })
        .collect()
}

/// An IMAP command without what is private in it: the sign-in, names of folders, and searches.
pub(crate) fn imap(command: &str) -> String {
    if command.starts_with("LOGIN") || command.starts_with("AUTHENTICATE") {
        return command.split(' ').next().unwrap_or_default().into();
    }
    let mut shown = String::new();
    let mut rest = command;
    while let Some(start) = rest.find('"') {
        let quoted = &rest[start + 1..];
        let mut escaped = false;
        let end = quoted.find(|c| {
            let ends = c == '"' && !escaped;
            escaped = c == '\\' && !escaped;
            ends
        });
        let end = end.unwrap_or(quoted.len());
        let known = |name: &&str| *name == "INBOX" || name.is_empty() || name.starts_with("[Gmail]") || crate::imap::GOOGLE_GROUPS.iter().any(|(search, _)| search == name) || *name == "in:inbox";
        shown += &rest[..start];
        shown += Some(&quoted[..end]).filter(known).unwrap_or("…");
        rest = quoted.get(end + 1..).unwrap_or_default();
    }
    shown += rest;
    // The same long list each time.
    if let Some(start) = shown.find("HEADER.FIELDS (").map(|at| at + 14)
        && let Some(length) = shown[start..].find(']')
    {
        shown.replace_range(start..start + length, "…");
    }
    shown.chars().take(300).collect()
}

/// How something went, in a few words.
pub(crate) fn went<T>(result: &Result<T>) -> String {
    match result {
        Ok(_) => "ok".into(),
        Err(Error::ServerNotFound(_)) => "no server found".into(),
        Err(e) => format!("failed: {e}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hides_what_is_private() {
        assert_eq!(without_addresses("me@gmail.com authenticated (Success)"), "…@… authenticated (Success)");
        assert_eq!(without_addresses("no <a.b@c.d>, x?login=a%40b.c&y=1"), "no <…@…>, x?login=…@…&y=1");
        assert_eq!(imap("AUTHENTICATE PLAIN c2VjcmV0"), "AUTHENTICATE");
        assert_eq!(imap("LOGIN \"a\" \"b\""), "LOGIN");
        assert_eq!(imap("SELECT \"INBOX\""), "SELECT INBOX");
        assert_eq!(imap("FETCH 1 (BODY.PEEK[HEADER.FIELDS (TO CC)])"), "FETCH 1 (BODY.PEEK[HEADER.FIELDS …])");
        assert_eq!(imap("UID MOVE 1:2 \"Se \\\"x\\\" cret\" X"), "UID MOVE 1:2 … X");
        assert_eq!(imap("SELECT \"[Gmail]/Alle Nachrichten\""), "SELECT [Gmail]/Alle Nachrichten");
    }

    #[test]
    fn keeps_the_newer_half() {
        let path = std::env::temp_dir().join(format!("hauspost-log-{}", std::process::id()));
        let _ = fs::remove_file(&path);
        start(&path).unwrap();
        for n in 0..7000 {
            note!("line {n} {}", "x".repeat(100));
        }
        let text = read();
        assert!(text.len() < MOST as usize && text.contains("line 6999 ") && !text.contains("line 0 "));
        clear();
        note!("after");
        assert!(read().ends_with("after\n") && read().lines().count() < 5); // other tests may write too
        *log() = None;
        fs::remove_file(&path).unwrap();
    }
}
