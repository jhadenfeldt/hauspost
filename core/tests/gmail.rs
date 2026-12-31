//! Gmail's own ways, on a stand-in for its servers. It answers as described in
//! https://developers.google.com/workspace/gmail/imap/imap-extensions

use hauspost_core::*;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use url::Url;

const ALL: &str = "[Gmail]/Alle Nachrichten";
const SENT: &str = "[Gmail]/Gesendet";
const SPAM: &str = "[Gmail]/Spam";
const DRAFTS: &str = "[Gmail]/Entw&APw-rfe";
const TRASH: &str = "[Gmail]/Papierkorb";
const PASSWORD: &str = "abcdefghijklmnop";

#[derive(Clone, Debug)]
struct Mail {
    folder: &'static str, // All Mail, Spam or Trash
    uid: u32,
    msgid: u64,
    thrid: u64,
    labels: Vec<String>,
    seen: bool,
    minute: u32,
    raw: String,
}

struct State {
    mail: Vec<Mail>,
    next_uid: u32,
    commands: Vec<String>,
    /// How many searches for a moved message fail before it can be found.
    slow: u32,
    refuse_smtp_login: bool,
    /// The one that works, and what was asked of the server for tokens.
    token: String,
    asked: Vec<String>,
    /// The user took the access back.
    revoked: bool,
    /// Accepts this many more messages and drops the connection without saying so.
    drop_after_data: u32,
}

#[derive(Clone)]
struct Gmail(Arc<Mutex<State>>, Url);

fn raw(subject: &str, more: &str) -> String {
    format!("From: Nora <nora@example.net>\r\nTo: me@gmail.com\r\nSubject: {subject}\r\nMessage-ID: <{subject}@example.net>\r\n{more}\r\nText of {subject}\r\n")
}

impl Gmail {
    fn start() -> Self {
        let imap = TcpListener::bind("127.0.0.1:0").unwrap();
        let smtp = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = |l: &TcpListener| l.local_addr().unwrap().port();
        let url = format!("imap://127.0.0.1:{}/?smtp=smtp%3A%2F%2F127.0.0.1%3A{}", port(&imap), port(&smtp));
        let state = State { mail: vec![], next_uid: 10, commands: vec![], slow: 0, refuse_smtp_login: false, token: String::new(), asked: vec![], revoked: false, drop_after_data: 0 };
        let me = Gmail(Arc::new(Mutex::new(state)), Url::parse(&url).unwrap());
        for (listener, serve) in [(imap, Self::imap as fn(&Self, TcpStream) -> std::io::Result<()>), (smtp, Self::smtp)] {
            let me = me.clone();
            std::thread::spawn(move || for stream in listener.incoming() {
                let me = me.clone();
                std::thread::spawn(move || serve(&me, stream.unwrap()));
            });
        }
        me
    }
    fn state(&self) -> std::sync::MutexGuard<'_, State> {
        self.0.lock().unwrap()
    }
    fn receive(&self, folder: &'static str, labels: &[&str], thrid: u64, minute: u32, raw: String) {
        let mut s = self.state();
        let uid = s.next_uid;
        s.next_uid += 1;
        let labels = labels.iter().map(|l| l.to_string()).collect();
        s.mail.push(Mail { folder, uid, msgid: 1_800_000_000_000_000_000 + u64::from(uid), thrid, labels, seen: false, minute, raw });
    }
    fn find(&self, subject: &str) -> Mail {
        self.state().mail.iter().find(|m| m.raw.contains(&format!("Subject: {subject}\r"))).unwrap().clone()
    }

    /// Google's server for tokens. Returns its address.
    fn tokens(&self, scope: &'static str) -> String {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let at = format!("http://127.0.0.1:{}/token", listener.local_addr().unwrap().port());
        let me = self.clone();
        std::thread::spawn(move || for stream in listener.incoming() {
            use base64::Engine as _;
            let mut stream = stream.unwrap();
            let mut lines = BufReader::new(stream.try_clone().unwrap());
            let mut size = 0;
            loop {
                let mut line = String::new();
                lines.read_line(&mut line).unwrap();
                if let Some(length) = line.to_lowercase().strip_prefix("content-length:") {
                    size = length.trim().parse().unwrap();
                }
                if line == "\r\n" {
                    break;
                }
            }
            let mut form = vec![0; size];
            lines.read_exact(&mut form).unwrap();
            let form = String::from_utf8(form).unwrap();
            let mut s = me.state();
            s.asked.push(form.clone());
            let (status, answer) = if s.revoked {
                ("400 Bad Request", r#"{"error":"invalid_grant","error_description":"Token has been expired or revoked."}"#.to_string())
            } else {
                s.token = format!("ya29.{}", s.asked.len());
                let id = base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(r#"{"email":"me@gmail.com","email_verified":true}"#);
                let first = if form.contains("authorization_code") { format!(r#","refresh_token":"1//lasting","id_token":"x.{id}.y""#) } else { String::new() };
                ("200 OK", format!(r#"{{"access_token":"{}","expires_in":3599,"token_type":"Bearer","scope":"{scope}"{first}}}"#, s.token))
            };
            write!(stream, "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{answer}", answer.len()).unwrap();
        });
        at
    }

    fn imap(&self, stream: TcpStream) -> std::io::Result<()> {
        let mut out = std::io::BufWriter::new(stream.try_clone()?);
        let mut lines = BufReader::new(stream);
        let mut folder = String::new();
        write!(out, "* OK Gimap ready for requests from 127.0.0.1\r\n")?;
        loop {
            out.flush()?;
            let mut line = String::new();
            if lines.read_line(&mut line)? == 0 {
                return Ok(());
            }
            // A search for text that is not ASCII, which comes on its own.
            if let Some((start, size)) = line.trim_end().strip_suffix('}').and_then(|l| l.rsplit_once('{')).filter(|_| line.contains(" SEARCH ")) {
                assert!(start.contains(" SEARCH CHARSET UTF-8 X-GM-RAW "), "{line}");
                write!(out, "+ go ahead\r\n")?;
                out.flush()?;
                let mut text = vec![0; size.parse::<usize>().unwrap() + 2];
                std::io::Read::read_exact(&mut lines, &mut text)?;
                line = format!("{}\"{}\"\r\n", start.replace("CHARSET UTF-8 ", ""), String::from_utf8(text).unwrap().trim_end());
            }
            let (tag, command) = line.trim_end().split_once(' ').unwrap();
            let mut s = self.state();
            s.commands.push(command.into());
            let words: Vec<&str> = command.split(' ').collect();
            // "[Gmail]/Spam" is the same mail everywhere, and the inbox is All Mail with a label.
            let shows = |m: &Mail, folder: &str| match folder {
                "INBOX" => m.folder == ALL && m.labels.iter().any(|l| l == "\\Inbox"),
                SENT => m.folder == ALL && m.labels.iter().any(|l| l == "\\Sent"),
                DRAFTS => m.folder == ALL && m.labels.iter().any(|l| l == "\\Draft"),
                _ => m.folder == folder,
            };
            match (words[0], *words.get(1).unwrap_or(&"")) {
                ("CAPABILITY", _) => write!(out, "* CAPABILITY IMAP4rev1 UNSELECT IDLE NAMESPACE QUOTA ID XLIST CHILDREN X-GM-EXT-1 XYZZY SASL-IR AUTH=XOAUTH2 AUTH=PLAIN AUTH=PLAIN-CLIENTTOKEN AUTH=OAUTHBEARER\r\n{tag} OK Thats all she wrote!\r\n")?,
                ("AUTHENTICATE", _) => {
                    use base64::Engine as _;
                    let login = base64::engine::general_purpose::STANDARD.encode(format!("\0me@gmail.com\0{PASSWORD}"));
                    if words[1] == "XOAUTH2" {
                        let bearer = base64::engine::general_purpose::STANDARD.encode(format!("user=me@gmail.com\x01auth=Bearer {}\x01\x01", s.token));
                        if s.token.is_empty() || words[2] != bearer {
                            write!(out, "+ eyJzdGF0dXMiOiI0MDAiLCJzY2hlbWVzIjoiQmVhcmVyIn0=\r\n")?;
                            out.flush()?;
                            let mut nothing = String::new();
                            lines.read_line(&mut nothing)?;
                            assert_eq!(nothing, "\r\n");
                            write!(out, "{tag} NO [AUTHENTICATIONFAILED] Invalid credentials (Failure)\r\n")?;
                            continue;
                        }
                    } else if words[2] != login {
                        write!(out, "* NO [WEBALERT https://accounts.google.com/x] Web login required.\r\n{tag} NO [ALERT] Application-specific password required: https://support.google.com/accounts/answer/185833 (Failure)\r\n")?;
                        continue;
                    }
                    write!(out, "* CAPABILITY IMAP4rev1 UNSELECT IDLE NAMESPACE QUOTA ID XLIST CHILDREN X-GM-EXT-1 UIDPLUS COMPRESS=DEFLATE ENABLE MOVE CONDSTORE ESEARCH UTF8=ACCEPT LIST-EXTENDED LIST-STATUS LITERAL- SPECIAL-USE APPENDLIMIT=35651584\r\n{tag} OK me@gmail.com authenticated (Success)\r\n")?;
                }
                ("NOOP", _) => write!(out, "{tag} OK Success\r\n")?,
                ("LIST", _) => write!(out, "* LIST (\\HasNoChildren) \"/\" \"INBOX\"\r\n* LIST (\\HasNoChildren) \"/\" \"Reisen & Meer\"\r\n* LIST (\\HasChildren \\Noselect) \"/\" \"[Gmail]\"\r\n\
                    * LIST (\\All \\HasNoChildren) \"/\" \"{ALL}\"\r\n* LIST (\\Drafts \\HasNoChildren) \"/\" \"[Gmail]/Entw&APw-rfe\"\r\n* LIST (\\HasNoChildren \\Sent) \"/\" \"{SENT}\"\r\n\
                    * LIST (\\HasNoChildren \\Junk) \"/\" \"{SPAM}\"\r\n* LIST (\\Flagged \\HasNoChildren) \"/\" \"[Gmail]/Markiert\"\r\n* LIST (\\HasNoChildren \\Trash) \"/\" \"{TRASH}\"\r\n{tag} OK Success\r\n")?,
                ("SELECT", _) => {
                    folder = command.split('"').nth(1).unwrap().into();
                    let count = s.mail.iter().filter(|m| shows(m, &folder)).count();
                    write!(out, "* FLAGS (\\Answered \\Flagged \\Draft \\Deleted \\Seen)\r\n* OK [PERMANENTFLAGS (\\Answered \\Flagged \\Draft \\Deleted \\Seen \\*)] Flags permitted.\r\n\
                        * OK [UIDVALIDITY 11] UIDs valid.\r\n* {count} EXISTS\r\n* 0 RECENT\r\n* OK [UIDNEXT {}] Predicted next UID.\r\n* OK [HIGHESTMODSEQ {}]\r\n{tag} OK [READ-WRITE] {folder} selected. (Success)\r\n", s.next_uid, s.commands.len())?;
                }
                ("UID", "SEARCH") => {
                    let what = words[2..].join(" ");
                    if what.starts_with("X-GM-MSGID") && s.slow > 0 {
                        s.slow -= 1;
                        write!(out, "* SEARCH\r\n{tag} OK SEARCH completed (Success)\r\n")?;
                        continue;
                    }
                    let uids: Vec<_> = s.mail.iter().filter(|m| shows(m, &folder)).filter(|m| match (words[2], *words.get(3).unwrap_or(&"")) {
                        ("X-GM-RAW", "\"in:inbox\"") => shows(m, "INBOX"),
                        ("X-GM-RAW", "\"in:sent\"") => shows(m, SENT),
                        ("X-GM-RAW", "\"-in:inbox") => !shows(m, "INBOX") && !shows(m, SENT),
                        ("X-GM-LABELS", _) => m.labels.iter().any(|l| *l == what["X-GM-LABELS ".len()..].trim_matches('"')),
                        ("X-GM-RAW", _) => what["X-GM-RAW ".len()..].trim_matches('"').split(' ').all(|w| m.raw.to_lowercase().contains(w)),
                        // The tab a message is in, written into it by the test.
                        ("UID", set) if what.contains("category:") => in_set(m.uid, set) && m.raw.lines().find_map(|l| l.strip_prefix("Tab: ")).is_some_and(|tab| what.contains(&format!("category:{tab}"))),
                        ("X-GM-MSGID", id) => m.msgid.to_string() == id,
                        ("X-GM-THRID", id) => m.thrid.to_string() == id,
                        ("UID", set) => in_set(m.uid, set),
                        ("UNDELETED", _) => true,
                        _ => panic!("{what}"),
                    }).map(|m| format!(" {}", m.uid)).collect();
                    write!(out, "* SEARCH{}\r\n{tag} OK SEARCH completed (Success)\r\n", uids.concat())?;
                }
                ("UID" | "FETCH", _) if command.contains("FETCH ") => {
                    let set = words[if words[0] == "UID" { 2 } else { 1 }];
                    let here: Vec<_> = s.mail.iter().filter(|m| shows(m, &folder)).collect();
                    for (n, m) in here.iter().enumerate().filter(|(n, m)| if words[0] == "UID" { in_set(m.uid, set) } else { n + 1 == here.len() || (set != "*" && in_set(*n as u32 + 1, set)) }) {
                        let labels: Vec<_> = m.labels.iter().filter(|l| !shows(m, "INBOX") || folder != "INBOX" || *l != "\\Inbox")
                            .map(|l| if l.contains(['\\', ' ']) { format!("\"{}\"", l.replace('\\', "\\\\")) } else { l.clone() }).collect();
                        let (head, text) = m.raw.split_once("\r\n\r\n").unwrap();
                        let mut answer = format!("* {} FETCH (X-GM-THRID {} X-GM-MSGID {} X-GM-LABELS ({}) UID {} INTERNALDATE \"01-Jan-2026 10:{:02}:00 +0000\" FLAGS ({})",
                            n + 1, m.thrid, m.msgid, labels.join(" "), m.uid, m.minute, if m.seen { "\\Seen" } else { "" });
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
                    write!(out, "{tag} OK Success\r\n")?;
                }
                ("UID", "STORE") => {
                    let set = words[2].to_string();
                    for m in s.mail.iter_mut().filter(|m| shows(m, &folder) && in_set(m.uid, &set)) {
                        match words[3..].join(" ").as_str() {
                            "+FLAGS.SILENT (\\Seen)" => m.seen = true,
                            "-FLAGS.SILENT (\\Seen)" => m.seen = false,
                            "+FLAGS.SILENT (\\Answered)" => m.labels.push("answered".into()), // easy to look for
                            "+X-GM-LABELS (\\Inbox)" => m.labels.push("\\Inbox".into()),
                            "-X-GM-LABELS (\\Inbox)" => m.labels.retain(|l| l != "\\Inbox"),
                            "+X-GM-LABELS (\"Reisen & Meer\")" => m.labels.push("Reisen & Meer".into()),
                            "-X-GM-LABELS (\"Reisen & Meer\")" => m.labels.retain(|l| l != "Reisen & Meer"),
                            "+FLAGS.SILENT (\\Deleted)" if folder == TRASH => m.labels.push("deleted".into()),
                            other => panic!("{other}"),
                        }
                    }
                    write!(out, "{tag} OK Success\r\n")?;
                }
                ("UID", "EXPUNGE") => {
                    s.mail.retain(|m| !(m.folder == folder && in_set(m.uid, words[2]) && m.labels.iter().any(|l| l == "deleted")));
                    write!(out, "{tag} OK Success\r\n")?;
                }
                ("APPEND", _) => {
                    assert!(command.starts_with(&format!("APPEND \"{DRAFTS}\" (\\Draft \\Seen) {{")), "{command}");
                    let size: usize = command.rsplit_once('{').unwrap().1.trim_end_matches('}').parse().unwrap();
                    drop(s);
                    write!(out, "+ go ahead\r\n")?;
                    out.flush()?;
                    let mut data = vec![0; size + 2];
                    lines.read_exact(&mut data)?;
                    self.receive(ALL, &["\\Draft"], 900, 40, String::from_utf8(data).unwrap());
                    let uid = self.state().mail.last().unwrap().uid;
                    write!(out, "{tag} OK [APPENDUID 11 {uid}] (Success)\r\n")?;
                }
                ("UID", "MOVE") => {
                    let set = words[2].to_string();
                    let to = command.split('"').nth(1).unwrap();
                    let State { mail, next_uid, .. } = &mut *s;
                    let (mut old, mut new) = (vec![], vec![]);
                    for m in mail.iter_mut().filter(|m| shows(m, &folder) && in_set(m.uid, &set)) {
                        old.push(m.uid.to_string());
                        new.push(next_uid.to_string());
                        m.folder = [TRASH, SPAM].into_iter().find(|f| *f == to).unwrap_or(ALL);
                        m.labels.retain(|l| l != "\\Inbox");
                        if to == "Reisen & Meer" && !m.labels.iter().any(|l| l == to) {
                            m.labels.push(to.into());
                        }
                        if to == "INBOX" {
                            m.labels.push("\\Inbox".into());
                        }
                        // The number in the inbox is another one than in All Mail.
                        m.uid = *next_uid + u32::from(to == "INBOX");
                        *next_uid += 2;
                    }
                    write!(out, "* OK [COPYUID 11 {} {}]\r\n{tag} OK (Success)\r\n", old.join(","), new.join(","))?;
                }
                _ => panic!("{command}"),
            }
        }
    }

    fn smtp(&self, stream: TcpStream) -> std::io::Result<()> {
        let mut out = stream.try_clone()?;
        let mut lines = BufReader::new(stream);
        write!(out, "220 smtp.gmail.com ESMTP - gsmtp\r\n")?;
        loop {
            let mut line = String::new();
            if lines.read_line(&mut line)? == 0 {
                return Ok(());
            }
            let answer = match line.split(' ').next().unwrap().trim_end() {
                "EHLO" => "250-smtp.gmail.com at your service\r\n250-SIZE 35882577\r\n250-8BITMIME\r\n250-AUTH LOGIN PLAIN XOAUTH2\r\n250 SMTPUTF8",
                "" => "535-5.7.8 Username and Password not accepted.\r\n535 5.7.8 https://support.google.com/mail/?p=BadCredentials - gsmtp",
                "AUTH" if line.contains("XOAUTH2") && {
                    use base64::Engine as _;
                    let sent = base64::engine::general_purpose::STANDARD.decode(line.trim_end().rsplit(' ').next().unwrap()).unwrap();
                    String::from_utf8(sent).unwrap() != format!("user=me@gmail.com\x01auth=Bearer {}\x01\x01", self.state().token)
                } => "334 eyJzdGF0dXMiOiI0MDAiLCJzY2hlbWVzIjoiQmVhcmVyIn0=",
                "AUTH" if self.state().refuse_smtp_login => "535-5.7.8 Username and Password not accepted.\r\n535 5.7.8 https://support.google.com/mail/?p=BadCredentials - gsmtp",
                "AUTH" => "235 2.7.0 Accepted",
                "DATA" => {
                    write!(out, "354 Go ahead\r\n")?;
                    let mut raw = Vec::new();
                    while !raw.ends_with(b"\r\n.\r\n") {
                        let mut byte = [0];
                        lines.read_exact(&mut byte)?;
                        raw.push(byte[0]);
                    }
                    raw.truncate(raw.len() - 3);
                    self.receive(ALL, &["\\Sent"], 500, 50, String::from_utf8(raw).unwrap());
                    let mut s = self.state();
                    if s.drop_after_data > 0 {
                        s.drop_after_data -= 1;
                        return Ok(());
                    }
                    "250 2.0.0 OK - gsmtp"
                }
                "QUIT" => "221 closing",
                _ => "250 2.1.0 OK",
            };
            write!(out, "{answer}\r\n")?;
        }
    }
}

fn in_set(uid: u32, set: &str) -> bool {
    set.split(',').any(|run| {
        let (first, last) = run.split_once(':').unwrap_or((run, run));
        uid >= first.parse().unwrap() && uid <= last.parse().unwrap_or(u32::MAX)
    })
}

fn start(gmail: &Gmail) -> (Engine, i64, ImapBackend) {
    let server = ImapBackend::connect(&gmail.1, "me@gmail.com", PASSWORD).unwrap();
    let engine = Engine::in_memory().unwrap();
    let account = engine.add_account(gmail.1.as_str(), "me@gmail.com", &server.accounts()[0]).unwrap();
    while engine.sync(account, &server).unwrap() {}
    (engine, account, server)
}

fn subjects(engine: &Engine) -> Vec<String> {
    engine.inbox(None, Section::New, 0, 99).unwrap().into_iter().map(|r| r.subject).collect()
}

fn thread(engine: &Engine, subject: &str) -> String {
    let rows = engine.inbox(None, Section::New, 0, 99).unwrap().into_iter().chain(spam(engine));
    rows.into_iter().find(|r| r.subject == subject).unwrap().thread
}

#[test]
fn a_normal_password_is_refused_and_sending_is_checked_too() {
    let gmail = Gmail::start();
    let sign_in = |password: &str| ImapBackend::connect(&gmail.1, "me@gmail.com", password);
    assert!(matches!(sign_in("secret").err(), Some(Error::AuthFailed)));
    assert_eq!(find_server("me@example.org", Some(gmail.1.as_str())).unwrap(), gmail.1); // typed in full
    let server = sign_in(PASSWORD).unwrap();
    server.check_sending().unwrap();
    gmail.state().refuse_smtp_login = true;
    assert!(matches!(server.check_sending(), Err(Error::AuthFailed)));
}

#[test]
fn archives_deletes_and_brings_back() {
    let gmail = Gmail::start();
    for (n, subject) in ["one", "two", "three"].into_iter().enumerate() {
        gmail.receive(ALL, &["\\Inbox", "\\Important", "Reisen & Meer"], 100 + n as u64, n as u32, raw(subject, ""));
    }
    gmail.receive(ALL, &["\\Important"], 103, 9, raw("archived before", ""));
    gmail.receive(SPAM, &[], 104, 9, raw("junk", "X-Spam-Status: Yes\r\n"));
    let (engine, a, server) = start(&gmail);
    assert_eq!(subjects(&engine), ["three", "two", "one"]);
    engine.load_folder(a, &Folder::Role(Role::Junk), None, &server).unwrap();
    assert_eq!(spam(&engine)[0].subject, "junk");

    let archived = engine.archive(a, &thread(&engine, "one")).unwrap();
    let deleted = engine.delete(a, &thread(&engine, "two"), None).unwrap();
    let marked = engine.mark_spam(a, &thread(&engine, "three"), None).unwrap();
    gmail.state().slow = 2; // the new place takes a moment
    engine.sync(a, &server).unwrap();
    assert!(!engine.has_unsent_actions(a).unwrap() && subjects(&engine).is_empty());
    let place = |subject: &str| { let m = gmail.find(subject); (m.folder, m.labels) };
    let labels = |l: &[&str]| l.iter().map(|l| l.to_string()).collect::<Vec<_>>();
    assert_eq!(place("one"), (ALL, labels(&["\\Important", "Reisen & Meer"])));
    assert_eq!((place("two").0, place("three").0), (TRASH, SPAM));
    assert_eq!(spam(&engine).len(), 2);

    for undo in [&archived, &deleted, &marked] {
        engine.undo(undo).unwrap();
    }
    engine.mark_not_spam(a, &thread(&engine, "junk")).unwrap();
    for _ in 0..2 {
        engine.sync(a, &server).unwrap();
        assert_eq!(subjects(&engine), ["junk", "three", "two", "one"]);
        assert!(spam(&engine).is_empty());
        assert!(!engine.has_unsent_actions(a).unwrap());
    }
    for subject in ["one", "two", "three", "junk"] {
        assert!(place(subject).0 == ALL && place(subject).1.contains(&"\\Inbox".to_string()), "{subject}");
    }
    // No mail was marked for deletion, or stored a second time.
    assert_eq!(gmail.state().mail.len(), 5);
    assert!(!gmail.state().commands.iter().any(|c| c.contains("EXPUNGE") || c.starts_with("CREATE") || c.starts_with("APPEND")));
}

#[test]
fn the_log_keeps_secrets() {
    let path = std::env::temp_dir().join(format!("hauspost-gmail-log-{}", std::process::id()));
    log::start(&path).unwrap();
    let gmail = Gmail::start();
    gmail.receive(ALL, &["\\Inbox", "Reisen & Meer"], 500, 1, raw("question", ""));
    let (engine, a, server) = start(&gmail);
    assert!(ImapBackend::connect(&gmail.1, "me@gmail.com", "wrongpassword").is_err());
    engine.load_conversation(a, "500", &server).unwrap();
    let mut reply = engine.reply(a, "500", false, |who, _| format!("{who}:")).unwrap();
    reply.body = "Yes".into();
    engine.send_later(&reply, Duration::ZERO).unwrap();
    engine.sync(a, &server).unwrap();
    let text = log::read();
    std::fs::remove_file(&path).unwrap();
    for expected in ["signed in, can APPENDLIMIT", "SELECT [Gmail]/Alle Nachrichten", "Application-specific password required", "smtp: send: ok", "message sent: ok", "sync of account 1 done"] {
        assert!(text.contains(expected), "{expected}\n{text}");
    }
    let login = |password: &str| { use base64::Engine as _; base64::engine::general_purpose::STANDARD.encode(format!("\0me@gmail.com\0{password}")) };
    for secret in ["me@gmail", "example.net", "nora", "Nora", "question", "Text of", "Yes", "Reisen", PASSWORD, "wrongpassword", &login(PASSWORD), &login("wrongpassword")] {
        assert!(!text.contains(secret), "{secret}\n{text}");
    }
}

#[test]
fn takes_over_the_tabs() {
    let gmail = Gmail::start();
    let shop = "List-Unsubscribe: <https://shop.example/u>\r\n";
    for (n, (subject, more)) in [
        ("person", "Tab: primary\r\n".into()),
        ("offer", "Tab: promotions\r\n".into()), // nothing else would tell
        ("network", "Tab: social\r\n".into()),
        ("list", format!("Tab: primary\r\n{shop}")),
        ("newsletter", shop.to_string()), // Google says nothing, so the headers decide
    ].into_iter().enumerate() {
        gmail.receive(ALL, &["\\Inbox"], 100 + n as u64, n as u32, raw(subject, &more).replace("nora@", &format!("{subject}@")));
    }
    gmail.receive(ALL, &["\\Inbox"], 200, 9, raw("late offer", "Tab: promotions\r\n").replace("nora@", "friend@"));
    let (engine, a, server) = start(&gmail);
    let group = |section| engine.inbox(None, section, 0, 9).unwrap().into_iter().map(|r| r.subject).collect::<Vec<_>>();
    assert_eq!(group(Section::New), ["list", "person"]);
    assert_eq!((group(Section::Updates), group(Section::Promotions)), (vec!["network".into()], vec!["late offer".into(), "newsletter".into(), "offer".into()]));
    // Whoever the user writes to counts as a person.
    gmail.receive(ALL, &["\\Sent"], 300, 10, "From: me@gmail.com\r\nTo: x@example.net\r\nCc: Friend <friend@example.net>\r\nSubject: hi\r\n\r\nx\r\n".into());
    engine.sync(a, &server).unwrap();
    assert_eq!(group(Section::New), ["late offer", "list", "person"]);
}

#[test]
fn follows_what_happens_elsewhere() {
    let gmail = Gmail::start();
    for (n, subject) in ["one", "two", "three", "four"].into_iter().enumerate() {
        gmail.receive(ALL, &["\\Inbox"], 100 + n as u64, n as u32, raw(subject, ""));
    }
    let (engine, a, server) = start(&gmail);
    gmail.receive(ALL, &["\\Inbox"], 100, 20, raw("answer", ""));
    gmail.receive(ALL, &[], 200, 21, raw("skips the inbox", ""));
    {
        let mut s = gmail.state();
        s.mail[1].labels.clear(); // archived
        s.mail[2].folder = TRASH;
        s.mail[2].uid = 99;
        s.mail[3].seen = true;
    }
    engine.sync(a, &server).unwrap();
    let rows = engine.inbox(None, Section::New, 0, 9).unwrap();
    assert_eq!(rows.iter().map(|r| (r.subject.as_str(), r.messages, r.preview.as_str())).collect::<Vec<_>>(), [("answer", 2, "Text of answer")]);
    assert_eq!(engine.inbox(None, Section::Seen, 0, 9).unwrap()[0].subject, "four");
    assert_eq!(engine.notices().unwrap().len(), 1);
    // Back into the inbox, and the conversation is complete.
    gmail.state().mail[1].labels = vec!["\\Inbox".into()];
    engine.sync(a, &server).unwrap();
    assert_eq!(subjects(&engine), ["answer", "two"]);
    engine.load_conversation(a, &rows[0].thread, &server).unwrap();
    let messages = engine.conversation(a, &rows[0].thread).unwrap();
    assert_eq!(messages.iter().map(|m| m.body.clone().unwrap().text.unwrap()).collect::<Vec<_>>(), ["Text of one\r\n", "Text of answer\r\n"]);
}

#[test]
fn sends_once_and_leaves_the_copy_to_gmail() {
    let gmail = Gmail::start();
    gmail.receive(ALL, &["\\Inbox"], 500, 1, raw("question", ""));
    gmail.receive(ALL, &["\\Sent"], 501, 2, "From: \"M. E.\" <me@gmail.com>\r\nSubject: old\r\n\r\nx\r\n".into());
    let (engine, a, server) = start(&gmail);
    engine.load_conversation(a, "500", &server).unwrap();
    let mut reply = engine.reply(a, "500", false, |who, _| format!("{who}:")).unwrap();
    reply.body = "Yes".into();
    gmail.state().drop_after_data = 1;
    engine.send_later(&reply, Duration::ZERO).unwrap();
    assert!(matches!(engine.send_waiting(a, &server), Err(Error::Offline(_))));
    assert_eq!(engine.drafts().unwrap().len(), 1);
    engine.send_waiting(a, &server).unwrap();
    assert!(engine.drafts().unwrap().is_empty());
    let sent: Vec<_> = gmail.state().mail.iter().filter(|m| m.raw.contains("Yes")).cloned().collect();
    assert_eq!(sent.len(), 1);
    assert!(sent[0].raw.contains("From: \"M. E.\" <me@gmail.com>") && sent[0].raw.contains("In-Reply-To: <question@example.net>"), "{}", sent[0].raw);
    engine.sync(a, &server).unwrap();
    assert_eq!(engine.conversation(a, "500").unwrap().len(), 2);
}

#[test]
fn many_changes_at_once_do_not_start_over() {
    let gmail = Gmail::start();
    for n in 0..2300u32 {
        gmail.receive(ALL, &["\\Inbox"], 1000 + u64::from(n), n % 60, raw(&format!("mail{n}"), ""));
    }
    let (engine, a, server) = start(&gmail);
    let undo = engine.mark_all_seen(None, Section::New).unwrap();
    assert_eq!(engine.new_count(None).unwrap(), 0);
    gmail.state().commands.clear();
    engine.sync(a, &server).unwrap();
    assert!(!engine.has_unsent_actions(a).unwrap() && gmail.state().mail.iter().all(|m| m.seen));
    engine.sync(a, &server).unwrap();
    assert_eq!(engine.new_count(None).unwrap(), 0);
    assert!(gmail.state().commands.iter().all(|c| !c.contains("BODY")), "nothing had to be read again");

    // The same from another device, and back again from here.
    gmail.state().mail.iter_mut().for_each(|m| m.seen = false);
    engine.sync(a, &server).unwrap();
    assert_eq!(engine.new_count(None).unwrap(), 2300);
    engine.mark_all_seen(None, Section::New).unwrap();
    engine.undo(&undo).unwrap();
    engine.sync(a, &server).unwrap();
    assert_eq!(engine.new_count(None).unwrap(), 2300);
    assert!(gmail.state().commands.iter().all(|c| !c.contains("BODY")));
}

#[test]
fn searches_all_mail_at_once() {
    let gmail = Gmail::start();
    gmail.receive(ALL, &["\\Inbox"], 1, 1, raw("Invoice", ""));
    let (engine, account, backend) = start(&gmail);
    gmail.receive(ALL, &[], 2, 2, raw("Old invoice", "X-Note: Grüße aus Köln\r\n"));
    gmail.receive(SPAM, &[], 3, 3, raw("Fake invoice", ""));
    let find = |words: &str| {
        let ids = engine.search_server(account, words, false, 50, &backend).unwrap();
        let found = engine.search(words, false, &std::collections::HashMap::from([(account, ids)]), &Default::default(), 50).unwrap();
        found.into_iter().map(|f| f.row.subject).collect::<Vec<_>>()
    };
    assert_eq!(find("Invoice"), ["Old invoice", "Invoice"]);
    assert_eq!(find("köln invoice"), ["Old invoice"]);
    assert!(find("nothing").is_empty());
    find("from:\"Nora Ü\" old");
    find("from:nora@example.net");
    let asked: Vec<_> = gmail.state().commands.iter().filter(|c| c.contains("from:")).cloned().collect();
    assert!(asked.len() == 2 && asked[0].contains("\"old from:(nora ü)\"") && asked[1].contains("\"from:(nora@example.net)\""), "{asked:?}");
}

#[test]
fn labels_are_folders() {
    let gmail = Gmail::start();
    let label = "Reisen & Meer";
    gmail.receive(ALL, &["\\Inbox"], 100, 1, raw("one", ""));
    gmail.receive(ALL, &["\\Inbox", label], 101, 2, raw("two", ""));
    gmail.receive(ALL, &[label], 102, 3, raw("three", ""));
    gmail.receive(ALL, &["\\Sent"], 103, 4, raw("four", ""));
    gmail.receive(ALL, &[], 104, 5, raw("five", ""));
    gmail.receive(TRASH, &[], 105, 6, raw("six", ""));
    let (engine, a, server) = start(&gmail);
    let folders = engine.folders().unwrap();
    assert_eq!(folders.iter().map(|f| f.name.as_str()).collect::<Vec<_>>(), [label]); // and nothing for stars
    let trip = Folder::Own { account: a, mailbox: folders[0].mailbox.clone() };
    let is = |folder: &Folder, expected: &[&str]| {
        engine.load_folder(a, folder, None, &server).unwrap();
        let rows: Vec<_> = engine.folder(folder, &[], &Default::default(), 99).unwrap().into_iter().map(|f| f.row.subject).collect();
        assert_eq!(rows, expected, "{folder:?}");
    };
    let role = Folder::Role;
    is(&trip, &["three", "two"]);
    is(&role(Role::Sent), &["four"]);
    is(&role(Role::Archive), &["five", "three"]);
    is(&role(Role::Trash), &["six"]);
    let sync = || while engine.sync(a, &server).unwrap() {};
    let labels = |subject: &str| gmail.find(subject).labels;

    let undo = engine.move_to(a, "100", None, &trip).unwrap();
    is(&trip, &["three", "two", "one"]); // before Gmail knows of it
    sync();
    assert_eq!((labels("one"), subjects(&engine)), (vec![label.to_string()], vec!["two".to_string()]));
    engine.undo(&undo).unwrap();
    sync();
    assert_eq!(labels("one"), ["\\Inbox"]);

    engine.move_to(a, "102", Some(&trip), &role(Role::Archive)).unwrap();
    engine.move_to(a, "104", Some(&role(Role::Archive)), &trip).unwrap();
    engine.move_to(a, "105", Some(&role(Role::Trash)), &trip).unwrap();
    sync();
    sync();
    assert_eq!((labels("three"), labels("five"), labels("six")), (vec![], vec![label.into()], vec![label.into()]));
    assert_eq!(gmail.find("six").folder, ALL);
    is(&trip, &["six", "five", "two"]);
    is(&role(Role::Archive), &["six", "five", "three"]);
    is(&role(Role::Trash), &[]);
}

/// What is stored of Junk.
fn spam(engine: &Engine) -> Vec<InboxRow> {
    engine.folder(&Folder::Role(Role::Junk), &[], &Default::default(), 999).unwrap().into_iter().map(|f| f.row).collect()
}

#[test]
fn drafts_are_kept_at_gmail_without_leaving_old_ones() {
    let gmail = Gmail::start();
    gmail.receive(ALL, &["\\Inbox"], 500, 1, raw("question", ""));
    gmail.receive(ALL, &["\\Draft"], 501, 2, "From: me@gmail.com\r\nTo: Nora <nora@example.net>\r\nBcc: eve@example.net\r\nSubject: web\r\nMessage-ID: <w@mail.gmail.com>\r\nIn-Reply-To: <question@example.net>\r\n\r\nFrom the web\r\n".into());
    let (engine, a, server) = start(&gmail);
    while engine.sync(a, &server).unwrap() {}
    let web = engine.drafts().unwrap().remove(0);
    assert_eq!((web.to.as_str(), web.bcc.as_str(), web.subject.as_str(), web.body.as_str()), ("Nora <nora@example.net>", "eve@example.net", "web", "From the web"));
    assert_eq!(subjects(&engine), ["question"]);

    let there = || -> Vec<String> { gmail.state().mail.iter().filter(|m| m.labels.iter().any(|l| l == "\\Draft")).map(|m| m.raw.split_once("\r\n\r\n").unwrap().1.trim().to_string()).collect() };
    engine.save_draft(&Draft { body: "Changed here".into(), ..web.clone() }).unwrap();
    engine.sync(a, &server).unwrap();
    assert_eq!(there(), ["Changed here"]); // not in the trash either
    assert!(gmail.state().mail.iter().any(|m| m.raw.contains("Changed here") && m.raw.contains("Bcc: eve@example.net") && m.raw.contains("In-Reply-To: <question@example.net>")));
    engine.sync(a, &server).unwrap();
    assert_eq!(engine.drafts().unwrap().len(), 1);
    engine.discard_draft(web.id).unwrap();
    engine.sync(a, &server).unwrap();
    assert_eq!((there().len(), engine.drafts().unwrap().len()), (0, 0));
}

const ALLOWED: &str = "openid https://mail.google.com/ https://www.googleapis.com/auth/userinfo.email";

fn in_the_browser(gmail: &Gmail, scope: &'static str) -> Result<oauth::Granted> {
    let mut started = oauth::start_google("id-1", "dev.example:/back", "typed@gmail.com").unwrap();
    started.tokens = gmail.tokens(scope);
    oauth::finish(&started, &format!("dev.example:/back?state={}&code=4%2F0Abc&scope=x", started.state))
}

#[test]
fn signs_in_on_googles_page() {
    let gmail = Gmail::start();
    gmail.receive(ALL, &["\\Inbox"], 1, 1, raw("Hello", ""));
    let granted = in_the_browser(&gmail, ALLOWED).unwrap();
    assert_eq!(granted.address, "me@gmail.com"); // chosen there, not the one that was typed
    let asked = gmail.state().asked.clone();
    assert!(asked[0].contains("code=4%2F0Abc") && asked[0].contains("code_verifier=") && asked[0].contains("client_id=id-1") && !asked[0].contains("secret"), "{asked:?}");

    // One token serves for reading and sending, for as long as it lasts.
    let server = ImapBackend::connect(&gmail.1, "me@gmail.com", &granted.secret).unwrap();
    server.check_sending().unwrap();
    assert_eq!(gmail.state().asked.len(), 2);
    assert!(gmail.state().asked[1].contains("grant_type=refresh_token") && gmail.state().asked[1].contains("1%2F%2Flasting"));

    // Google can end a token early. A new one takes its place, and nobody notices.
    gmail.state().token = "ya29.another".into();
    server.check_sending().unwrap();
    assert_eq!(gmail.state().asked.len(), 3);
    assert!(gmail.state().commands.iter().filter(|c| c.starts_with("AUTHENTICATE")).all(|c| c.starts_with("AUTHENTICATE XOAUTH2 ")));

    // Once the user takes the access back, it is over.
    {
        let mut s = gmail.state();
        (s.token, s.revoked) = ("ya29.gone".into(), true);
    }
    assert!(matches!(server.check_sending(), Err(Error::AuthFailed)));
    assert!(matches!(ImapBackend::connect(&gmail.1, "me@gmail.com", &granted.secret), Err(Error::AuthFailed)));
}

#[test]
fn needs_access_to_the_mail() {
    let gmail = Gmail::start();
    assert!(matches!(in_the_browser(&gmail, "openid https://www.googleapis.com/auth/userinfo.email"), Err(Error::NotAllowed)));
    // A refused token is no reason to try forever.
    let granted = in_the_browser(&gmail, ALLOWED).unwrap();
    let asked = gmail.state().asked.len();
    let other = ImapBackend::connect(&gmail.1, "someone.else@gmail.com", &granted.secret);
    assert!(matches!(other, Err(Error::AuthFailed)));
    assert_eq!(gmail.state().asked.len(), asked + 1);
}
