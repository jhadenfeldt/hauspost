//! Yahoo's own ways, on a stand-in for its server. It shows only the newest messages of a folder
//! until it is told to use lasting numbers, and then answers in portions, as described in
//! https://senders.yahooinc.com/developer/documentation/

use hauspost_core::*;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;
use url::Url;

const LIMIT: usize = 5;

#[derive(Clone, Debug)]
struct Mail { folder: String, uid: u32, changed: usize, seen: bool, raw: String }

#[derive(Default)]
struct State { mail: Vec<Mail>, next_uid: u32, commands: Vec<String> }

#[derive(Clone)]
struct Yahoo(Arc<Mutex<State>>, Url);

fn raw(subject: &str) -> String {
    format!("From: Nora <nora@example.net>\r\nTo: me@yahoo.com\r\nSubject: {subject}\r\nMessage-ID: <{subject}@example.net>\r\n\r\nText of {subject}\r\n")
}

fn in_set(uid: u32, set: &str) -> bool {
    set.split(',').any(|run| {
        let (first, last) = run.split_once(':').unwrap_or((run, run));
        uid >= first.parse().unwrap() && uid <= last.parse().unwrap_or(u32::MAX)
    })
}

impl Yahoo {
    fn start() -> Self {
        let (imap, smtp) = (TcpListener::bind("127.0.0.1:0").unwrap(), TcpListener::bind("127.0.0.1:0").unwrap());
        let port = |l: &TcpListener| l.local_addr().unwrap().port();
        let url = format!("imap://127.0.0.1:{}/?smtp=smtp%3A%2F%2F127.0.0.1%3A{}", port(&imap), port(&smtp));
        let me = Yahoo(Arc::new(Mutex::new(State { next_uid: 100, ..State::default() })), Url::parse(&url).unwrap());
        for (listener, serve) in [(imap, Self::imap as fn(&Self, TcpStream) -> std::io::Result<()>), (smtp, Self::smtp)] {
            let me = me.clone();
            std::thread::spawn(move || for stream in listener.incoming() {
                let me = me.clone();
                std::thread::spawn(move || serve(&me, stream.unwrap()));
            });
        }
        me
    }
    fn state(&self) -> MutexGuard<'_, State> {
        self.0.lock().unwrap()
    }
    fn receive(&self, folder: &str, raw: String) {
        let mut s = self.state();
        let uid = s.next_uid;
        s.next_uid += 1;
        let changed = s.commands.len();
        s.mail.push(Mail { folder: folder.into(), uid, changed, seen: false, raw });
    }
    fn count(&self, folder: &str) -> usize {
        self.state().mail.iter().filter(|m| m.folder == folder).count()
    }

    fn imap(&self, stream: TcpStream) -> std::io::Result<()> {
        let mut out = stream.try_clone()?;
        let mut lines = BufReader::new(stream);
        let (mut folder, mut all) = (String::new(), false);
        write!(out, "* OK [CAPABILITY IMAP4rev1 AUTH=PLAIN SASL-IR] IMAP4rev1 imapgate ready\r\n")?;
        loop {
            let mut line = String::new();
            if lines.read_line(&mut line)? == 0 {
                return Ok(());
            }
            let (tag, command) = line.trim_end().split_once(' ').unwrap();
            let mut s = self.state();
            s.commands.push(command.into());
            let now = s.commands.len();
            let words: Vec<&str> = command.split(' ').collect();
            // Newest first. Without the other mode, the rest does not exist.
            let mut here: Vec<Mail> = s.mail.iter().filter(|m| m.folder == folder).cloned().collect();
            here.sort_by_key(|m| std::cmp::Reverse(m.uid));
            if !all {
                here.truncate(LIMIT);
            }
            // The end of an answer that may have been cut short.
            let end = |found: &[Mail]| match found.len() > LIMIT {
                true => format!("{tag} NO [MESSAGELIMIT {LIMIT} {}] completed with {LIMIT} partial results\r\n", found[LIMIT - 1].uid),
                false => format!("{tag} OK completed\r\n"),
            };
            match (words[0], *words.get(1).unwrap_or(&"")) {
                ("AUTHENTICATE", _) => write!(out, "{tag} OK [CAPABILITY IMAP4rev1 AUTH=PLAIN SASL-IR NAMESPACE ID ENABLE OBJECTID CONDSTORE QRESYNC UIDONLY PARTIAL MOVE UIDPLUS IDLE MESSAGELIMIT={LIMIT}] AUTHENTICATE completed\r\n")?,
                ("ENABLE", "UIDONLY") => { all = true; write!(out, "* ENABLED UIDONLY\r\n{tag} OK ENABLE completed\r\n")? }
                ("NOOP", _) => write!(out, "{tag} OK\r\n")?,
                ("LIST", _) => write!(out, "* LIST (\\Archive \\HasNoChildren) \"/\" \"Archive\"\r\n* LIST (\\Junk \\HasNoChildren) \"/\" \"Bulk\"\r\n* LIST (\\Drafts \\HasNoChildren) \"/\" \"Draft\"\r\n\
                    * LIST (\\HasNoChildren) \"/\" \"Inbox\"\r\n* LIST (\\Sent \\HasNoChildren) \"/\" \"Sent\"\r\n* LIST (\\Trash \\HasNoChildren) \"/\" \"Trash\"\r\n{tag} OK LIST completed\r\n")?,
                ("SELECT", _) => {
                    folder = command.split('"').nth(1).unwrap().into();
                    let count = s.mail.iter().filter(|m| m.folder == folder).count();
                    let changed = s.mail.iter().filter(|m| m.folder == folder).map(|m| m.changed).max().unwrap_or(1);
                    write!(out, "* {} EXISTS\r\n* 0 RECENT\r\n* OK [UIDVALIDITY 7] UIDs valid\r\n* OK [UIDNEXT {}] Predicted next UID\r\n* OK [HIGHESTMODSEQ {changed}]\r\n* OK [MAILBOXID (1)] Ok\r\n{tag} OK [READ-WRITE] SELECT completed\r\n",
                        if all { count } else { count.min(LIMIT) }, s.next_uid)?;
                }
                ("UID", "SEARCH") => {
                    let what = words[2..].join(" ");
                    let sets: Vec<&str> = words.windows(2).filter(|w| w[0] == "UID" && w[1] != "SEARCH").map(|w| w[1]).collect();
                    let id = what.split("Message-ID \"").nth(1).and_then(|r| r.split('"').next());
                    here.retain(|m| sets.iter().all(|set| in_set(m.uid, set)) && id.is_none_or(|id| m.raw.contains(id)));
                    let found: String = here.iter().take(LIMIT).map(|m| format!(" {}", m.uid)).collect();
                    write!(out, "* SEARCH{found}\r\n{}", end(&here))?;
                }
                ("UID", "FETCH") => {
                    here.retain(|m| in_set(m.uid, words[2]));
                    if let Some((_, then)) = command.split_once("CHANGEDSINCE ") {
                        let then: usize = then.trim_end_matches(')').parse().unwrap();
                        here.retain(|m| m.changed > then);
                    }
                    if let Some((_, range)) = command.split_once("(PARTIAL -") {
                        let (newest, oldest) = range.trim_end_matches(')').split_once(":-").unwrap();
                        let (newest, oldest): (usize, usize) = (newest.parse().unwrap(), oldest.parse().unwrap());
                        assert!(newest <= oldest && oldest - newest < 200);
                        here = here.into_iter().take(oldest).skip(newest - 1).take(LIMIT).collect(); // plenty for the test
                    }
                    for m in here.iter().take(LIMIT) {
                        let (head, text) = m.raw.split_once("\r\n\r\n").unwrap();
                        let mut answer = format!("* {} UIDFETCH (UID {} INTERNALDATE \"01-Jan-2026 {:02}:{:02}:00 +0000\" FLAGS ({})", m.uid, m.uid, m.uid / 60, m.uid % 60, if m.seen { "\\Seen" } else { "" });
                        if command.contains("BODYSTRUCTURE") {
                            answer += &format!(" BODYSTRUCTURE (\"TEXT\" \"PLAIN\" (\"CHARSET\" \"UTF-8\") NIL NIL \"7BIT\" {} 1 NIL NIL NIL)", text.len());
                        }
                        if let Some(at) = command.find("BODY.PEEK[HEADER.FIELDS (") {
                            let name = &command[at + 10..at + command[at..].find(']').unwrap()];
                            answer += &format!(" BODY[{name}] {{{}}}\r\n{head}\r\n\r\n", head.len() + 4);
                        }
                        if command.contains("BODY.PEEK[1]<0.") {
                            answer += &format!(" BODY[1]<0> {{{}}}\r\n{text}", text.len());
                        }
                        write!(out, "{answer})\r\n")?;
                    }
                    write!(out, "{}", end(&here))?;
                }
                ("UID", "STORE") => {
                    let on = words[3].starts_with('+');
                    for m in s.mail.iter_mut().filter(|m| m.folder == folder && in_set(m.uid, words[2])) {
                        m.changed = now;
                        if command.contains("\\Seen") { m.seen = on; }
                        if command.contains("\\Deleted") { m.raw.insert_str(0, "Deleted: yes\r\n"); }
                    }
                    write!(out, "{tag} OK STORE completed\r\n")?;
                }
                ("UID", "EXPUNGE") => {
                    s.mail.retain(|m| !(m.folder == folder && in_set(m.uid, words[2]) && m.raw.starts_with("Deleted: ")));
                    write!(out, "{tag} OK EXPUNGE completed\r\n")?;
                }
                ("UID", "MOVE") => {
                    let to = command.split('"').nth(1).unwrap().to_string();
                    let State { mail, next_uid, .. } = &mut *s;
                    let (mut old, mut new) = (vec![], vec![]);
                    for m in mail.iter_mut().filter(|m| m.folder == folder && in_set(m.uid, words[2])) {
                        old.push(m.uid.to_string());
                        new.push(next_uid.to_string());
                        (m.folder, m.uid, m.changed) = (to.clone(), *next_uid, now);
                        *next_uid += 1;
                    }
                    write!(out, "* OK [COPYUID 7 {} {}]\r\n* VANISHED {}\r\n{tag} OK MOVE completed\r\n", old.join(","), new.join(","), old.join(","))?;
                }
                ("APPEND", folder) => {
                    let size: usize = command.rsplit_once('{').unwrap().1.trim_end_matches('}').parse().unwrap();
                    drop(s);
                    write!(out, "+ go ahead\r\n")?;
                    let mut data = vec![0; size + 2];
                    lines.read_exact(&mut data)?;
                    self.receive(folder.trim_matches('"'), String::from_utf8(data).unwrap());
                    write!(out, "{tag} OK APPEND completed\r\n")?;
                }
                // Counting messages is not possible in this mode.
                ("FETCH", _) if all => write!(out, "{tag} NO [CANNOT] Message sequence numbers not supported in UIDONLY mode\r\n")?,
                ("NAMESPACE", _) => write!(out, "* NAMESPACE ((\"\" \"/\")) NIL NIL\r\n{tag} OK\r\n")?,
                _ => panic!("{command}"),
            }
        }
    }

    fn smtp(&self, stream: TcpStream) -> std::io::Result<()> {
        let mut out = stream.try_clone()?;
        let mut lines = BufReader::new(stream);
        write!(out, "220 smtp.mail.yahoo.com ESMTP ready\r\n")?;
        let mut line = String::new();
        while { line.clear(); lines.read_line(&mut line)? > 0 } {
            let answer = match line.split(' ').next().unwrap().trim_end() {
                "EHLO" => "250-smtp.mail.yahoo.com\r\n250-8BITMIME\r\n250 AUTH PLAIN LOGIN XOAUTH2 OAUTHBEARER",
                "AUTH" => "235 2.0.0 OK",
                "DATA" => {
                    write!(out, "354 OK Send data ending with <CRLF>.<CRLF>\r\n")?;
                    while { line.clear(); lines.read_line(&mut line)? > 0 && line != ".\r\n" } {}
                    "250 OK , completed"
                }
                "QUIT" => "221 Service Closing transmission",
                _ => "250 OK , completed",
            };
            write!(out, "{answer}\r\n")?;
        }
        Ok(())
    }
}

fn subjects(engine: &Engine, section: Section) -> Vec<String> {
    engine.inbox(None, section, 0, 99).unwrap().into_iter().map(|r| r.subject).collect()
}

#[test]
fn shows_the_whole_mailbox_and_keeps_up_with_it() {
    let yahoo = Yahoo::start();
    let names: Vec<String> = (0..23).map(|n| format!("mail{n:02}")).collect();
    names.iter().for_each(|n| yahoo.receive("Inbox", raw(n)));
    yahoo.receive("Bulk", raw("junk"));
    let server = ImapBackend::connect(&yahoo.1, "me@yahoo.com", "abcdefghijklmnop").unwrap();
    let engine = Engine::in_memory().unwrap();
    let a = engine.add_account(yahoo.1.as_str(), "me@yahoo.com", &server.accounts()[0]).unwrap();
    let sync = || while engine.sync(a, &server).unwrap() {};
    sync();
    let newest_first: Vec<String> = names.iter().rev().cloned().collect();
    assert_eq!(subjects(&engine, Section::New), newest_first); // more than four portions
    assert_eq!(engine.conversation(a, &engine.inbox(None, Section::New, 22, 1).unwrap()[0].thread).unwrap().len(), 1);

    // The oldest and the newest are read here. Elsewhere, many are read and one is gone.
    let thread = |subject: &str| engine.inbox(None, Section::New, 0, 99).unwrap().into_iter().find(|r| r.subject == subject).unwrap().thread;
    engine.mark_seen(a, &thread("mail00"), true).unwrap();
    engine.archive(a, &thread("mail22")).unwrap();
    sync();
    assert!(yahoo.state().mail[0].seen);
    assert_eq!((yahoo.count("Archive"), yahoo.count("Inbox")), (1, 22));
    {
        let mut s = yahoo.state();
        let now = s.commands.len();
        s.mail.iter_mut().filter(|m| m.folder == "Inbox").take(15).for_each(|m| (m.seen, m.changed) = (true, now));
        s.mail.retain(|m| !m.raw.contains("mail20"));
    }
    (0..12).for_each(|n| yahoo.receive("Inbox", raw(&format!("late{n:02}"))));
    sync();
    let expected: Vec<String> = (0..12).rev().map(|n| format!("late{n:02}")).chain([21, 19, 18, 17, 16, 15].map(|n| format!("mail{n}"))).collect();
    assert_eq!(subjects(&engine, Section::New), expected);
    assert_eq!(subjects(&engine, Section::Seen), names[..15].iter().rev().cloned().collect::<Vec<_>>());

    // Spam goes to the folder that Yahoo learns from.
    engine.mark_spam(a, &thread("late00"), None).unwrap();
    sync();
    assert_eq!(yahoo.count("Bulk"), 2);
    let commands = yahoo.state().commands.clone();
    assert!(commands.iter().any(|c| c == "ENABLE UIDONLY") && !commands.iter().any(|c| c.starts_with("FETCH")), "{commands:?}");
}

#[test]
fn sends_once_and_keeps_a_copy() {
    let yahoo = Yahoo::start();
    yahoo.receive("Inbox", raw("question"));
    yahoo.receive("Sent", raw("old").replace("Nora <nora@example.net>", "\"M. E.\" <me@yahoo.com>"));
    let server = ImapBackend::connect(&yahoo.1, "me@yahoo.com", "abcdefghijklmnop").unwrap();
    let engine = Engine::in_memory().unwrap();
    let a = engine.add_account(yahoo.1.as_str(), "me@yahoo.com", &server.accounts()[0]).unwrap();
    while engine.sync(a, &server).unwrap() {}
    let thread = engine.inbox(None, Section::New, 0, 1).unwrap()[0].thread.clone();
    engine.load_conversation(a, &thread, &server).unwrap();
    let mut reply = engine.reply(a, &thread, false, |who, _| format!("{who}:")).unwrap();
    reply.body = "Yes".into();
    engine.send_later(&reply, Duration::ZERO).unwrap();
    engine.send_waiting(a, &server).unwrap();
    while engine.sync(a, &server).unwrap() {}
    let sent: Vec<_> = yahoo.state().mail.iter().filter(|m| m.folder == "Sent" && m.raw.contains("Subject: Re: question")).cloned().collect();
    assert_eq!(sent.len(), 1);
    assert!(sent[0].raw.contains("From: \"M. E.\" <me@yahoo.com>"), "{}", sent[0].raw);
}

/// This server does not say which number a draft got.
#[test]
fn drafts_are_kept_at_yahoo() {
    let yahoo = Yahoo::start();
    yahoo.receive("Inbox", raw("question"));
    let server = ImapBackend::connect(&yahoo.1, "me@yahoo.com", "abcdefghijklmnop").unwrap();
    let engine = Engine::in_memory().unwrap();
    let a = engine.add_account(yahoo.1.as_str(), "me@yahoo.com", &server.accounts()[0]).unwrap();
    while engine.sync(a, &server).unwrap() {}
    let d = Draft { subject: "Plan".into(), ..engine.new_draft(Some(a)).unwrap() };
    engine.close_draft(d.id);
    for body in ["One", "Two"] {
        engine.save_draft(&Draft { body: body.into(), ..d.clone() }).unwrap();
        engine.sync(a, &server).unwrap();
        engine.sync(a, &server).unwrap();
        let there: Vec<_> = yahoo.state().mail.iter().filter(|m| m.folder == "Draft").map(|m| m.raw.trim_end().ends_with(body)).collect();
        assert_eq!((there, engine.drafts().unwrap().len()), (vec![true], 1));
    }
    engine.discard_draft(d.id).unwrap();
    engine.sync(a, &server).unwrap();
    assert_eq!(yahoo.count("Draft"), 0);
}
