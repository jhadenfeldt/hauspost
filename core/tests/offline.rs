//! The engine against a scripted server, for things a real one will not do on demand.

use hauspost_core::*;
use std::collections::HashMap;
use std::sync::Mutex;
use std::time::Duration;

#[derive(Default)]
struct Fake {
    mail: Mutex<Vec<Email>>,
    /// Ids to report as changed. `None` means the sync position expired.
    changed: Mutex<Option<Vec<String>>>,
    offline: Mutex<bool>,
    refuse: Mutex<bool>,
    no_new_mailboxes: bool,
    /// Gives a message another id when it moves, like IMAP.
    new_ids: bool,
    page_size: Option<usize>,
    envelope: Envelope,
    /// What is in the Sent mailbox. `None` when there is no such mailbox.
    written: Mutex<Option<Vec<Written>>>,
    sent: Mutex<Vec<(Outgoing, bool)>>,
    /// Changes do not say what happens to the mail here.
    unwatched: bool,
    /// Folders of the user: id, name and parent.
    folders: Vec<(&'static str, &'static str, Option<&'static str>)>,
    answer: Mutex<Option<Outcome>>,
    /// Sends, but the connection drops before the answer.
    drop_answer: Mutex<bool>,
    /// What is in the Drafts mailbox. `None` when there is no such mailbox.
    drafts: Mutex<Option<Vec<StoredDraft>>>,
    drafts_stored: Mutex<usize>,
    /// The layout of each message.
    html: Option<String>,
    /// Calendar files, by message.
    calendars: Mutex<HashMap<String, String>>,
}

fn mail(n: i64, seen: bool) -> Email {
    Email {
        id: format!("e{n}"),
        thread: format!("t{n}"),
        mailboxes: vec!["in".into()],
        from_name: format!("Sender {n}"),
        from_address: "sender@example.org".into(),
        to: vec![],
        subject: format!("Subject {n}"),
        preview: String::new(),
        received_at: n,
        seen,
        flagged: false,
        has_attachment: false,
        possible_spam: false,
        category: Category::Primary,
    }
}

impl Fake {
    fn with(mail: Vec<Email>) -> Self {
        Fake { mail: Mutex::new(mail), changed: Mutex::new(Some(vec![])), ..Default::default() }
    }
    fn check(&self) -> Result<()> {
        if *self.offline.lock().unwrap() { Err(Error::Offline("test".into())) } else { Ok(()) }
    }
    fn get(&self, id: &str) -> Email {
        self.mail.lock().unwrap().iter().find(|e| e.id == id).unwrap().clone()
    }
}

impl Backend for Fake {
    fn mailboxes(&self, _: &str) -> Result<Vec<Mailbox>> {
        self.check()?;
        let m = |id: &str, role: &str| Mailbox { id: id.into(), name: role.into(), parent: None, role: Some(role.into()) };
        let mut all = vec![m("in", "inbox"), m("bin", "trash"), m("junk", "junk")];
        all.extend(self.written.lock().unwrap().is_some().then(|| m("sent", "sent")));
        all.extend(self.drafts.lock().unwrap().is_some().then(|| m("arch", "drafts")));
        all.extend(self.folders.iter().map(|(id, name, parent)| Mailbox { id: id.to_string(), name: name.to_string(), parent: parent.map(Into::into), role: None }));
        Ok(all)
    }
    fn create_mailbox(&self, _: &str, _: &str, role: Role) -> Result<String> {
        if role == Role::Drafts && !self.no_new_mailboxes {
            self.drafts.lock().unwrap().get_or_insert_default();
        }
        if self.no_new_mailboxes { Err(Error::Protocol("forbidden".into())) } else { Ok("arch".into()) }
    }
    fn page(&self, _: &str, mailbox: &str, until: Option<i64>, limit: usize) -> Result<Page> {
        self.check()?;
        let mut emails: Vec<_> = self.mail.lock().unwrap().iter()
            .filter(|e| e.mailboxes.iter().any(|m| m == mailbox) && until.is_none_or(|u| e.received_at <= u))
            .cloned().collect();
        emails.sort_by_key(|e| -e.received_at);
        emails.truncate(self.page_size.unwrap_or(limit));
        Ok(Page { cursor: "1".into(), emails })
    }
    fn changes(&self, account: &str, _: &str, _: &[Known], _: Option<i64>) -> Result<Change> {
        self.check()?;
        let ids = self.changed.lock().unwrap().clone().ok_or(Error::CursorExpired)?;
        Ok(Change { cursor: "2".into(), changed: self.emails(account, &ids)?, flags: vec![], removed: vec![] })
    }
    fn conversation(&self, _: &str, thread: &str, _: &[String]) -> Result<Vec<(Email, Body)>> {
        self.check()?;
        let mail = self.mail.lock().unwrap();
        let body = |e: &Email| Body { text: Some(format!("Text of {}", e.id)), html: self.html.clone(), envelope: self.envelope.clone() };
        Ok(mail.iter().filter(|e| e.thread == thread).map(|e| (e.clone(), body(e))).collect())
    }
    fn attachment(&self, _: &str, email: &str, attachment: &Attachment) -> Result<Vec<u8>> {
        if attachment.kind == "text/calendar" {
            let found = self.calendars.lock().unwrap().get(email).cloned();
            return found.map(String::into_bytes).ok_or_else(|| Error::Offline("lost".into()));
        }
        self.check()?;
        Ok(format!("{} of {email}", attachment.place).into_bytes())
    }
    fn emails(&self, _: &str, ids: &[String]) -> Result<Vec<Email>> {
        Ok(self.mail.lock().unwrap().iter().filter(|e| ids.contains(&e.id)).cloned().collect())
    }
    fn search(&self, _: &str, query: &Query, attached: bool, skip: &[String], limit: usize, _: &dyn Fn() -> bool) -> Result<Vec<Email>> {
        self.check()?;
        // It also knows the text of each, "Text of" and the id.
        let fits = |e: &&Email| query.from.iter().all(|w| format!("{} {}", e.from_name, e.from_address).to_lowercase().contains(w)) && query.words.iter().all(|w| format!("{} text of {}", e.subject, e.id).to_lowercase().contains(w));
        let mail = self.mail.lock().unwrap();
        Ok(mail.iter().filter(|e| e.mailboxes.iter().any(|m| !skip.contains(m)) && (!attached || e.has_attachment)).filter(fits).take(limit).cloned().collect())
    }
    fn unwatched(&self, _: &str, ids: &[String]) -> Result<Vec<String>> {
        Ok(ids.iter().filter(|_| self.unwatched).cloned().collect())
    }
    fn written(&self, _: &str, _: &str, limit: u32) -> Result<Vec<Written>> {
        self.check()?;
        Ok(self.written.lock().unwrap().iter().flatten().take(limit as usize).cloned().collect())
    }
    fn update(&self, _: &str, updates: &[(String, EmailUpdate)]) -> Result<Vec<Outcome>> {
        self.check()?;
        let refuse = *self.refuse.lock().unwrap();
        let mut mail = self.mail.lock().unwrap();
        Ok(updates.iter().map(|(id, update)| {
            let Some(e) = mail.iter_mut().find(|e| e.id.trim_end_matches('+') == id.trim_end_matches('+')) else { return Outcome::Rejected("notFound".into()) };
            match update {
                _ if refuse => return Outcome::Rejected("forbidden".into()),
                EmailUpdate::Seen(on) => e.seen = *on,
                EmailUpdate::Flagged(on) => e.flagged = *on,
                EmailUpdate::Mailboxes(to) if to.iter().any(|m| m.contains(':')) => return Outcome::Rejected("invalid".into()),
                EmailUpdate::Mailboxes(to) => e.mailboxes = to.clone(),
                EmailUpdate::Move { add, remove } => {
                    assert!(add.iter().chain(remove).all(|m| !m.contains(':')), "{update:?}");
                    e.mailboxes.retain(|m| !remove.contains(m));
                    e.mailboxes.extend(add.clone());
                }
                EmailUpdate::Spam { spam, to } => { e.mailboxes = to.clone(); e.possible_spam = *spam }
            }
            if self.new_ids && matches!(update, EmailUpdate::Mailboxes(_) | EmailUpdate::Move { .. } | EmailUpdate::Spam { .. }) {
                e.id.push('+');
                return Outcome::Moved(e.id.clone());
            }
            Outcome::Done
        }).collect())
    }
    fn identities(&self, account: &str) -> Result<Vec<Identity>> {
        self.check()?;
        let i = |id: &str, email: &str| Identity { id: id.into(), name: "Alex".into(), email: email.into() };
        Ok(match account {
            "team" => vec![i("1", "team@example.org")],
            _ => vec![i("1", "alias@example.org"), i("2", "team@example.org"), i("3", "User@example.org")],
        })
    }
    fn send(&self, _: &str, mail: &Outgoing, drafts: &str, sent: &str, retry: bool) -> Result<Outcome> {
        self.check()?;
        assert_eq!((drafts, sent), ("arch", "arch")); // this server has neither, so both are created
        self.sent.lock().unwrap().push((mail.clone(), retry));
        if std::mem::take(&mut *self.drop_answer.lock().unwrap()) {
            return Err(Error::Offline("lost".into()));
        }
        Ok(self.answer.lock().unwrap().clone().unwrap_or(Outcome::Done))
    }
    fn draft_ids(&self, _: &str, _: &str) -> Result<Vec<String>> {
        self.check()?;
        Ok(self.drafts.lock().unwrap().iter().flatten().rev().map(|d| d.id.clone()).collect())
    }
    fn read_drafts(&self, _: &str, ids: &[String]) -> Result<Vec<StoredDraft>> {
        self.check()?;
        Ok(self.drafts.lock().unwrap().iter().flatten().filter(|d| ids.contains(&d.id)).cloned().collect())
    }
    fn store_draft(&self, _: &str, mail: &Outgoing, _: &str) -> Result<String> {
        self.check()?;
        if *self.refuse.lock().unwrap() {
            return Err(Error::Protocol("forbidden".into()));
        }
        let mut count = self.drafts_stored.lock().unwrap();
        *count += 1;
        let d = StoredDraft {
            id: format!("d{count}"), message_id: mail.message_id.clone(), from: mail.from.clone(), to: mail.to.clone(), cc: mail.cc.clone(), bcc: mail.bcc.clone(),
            subject: mail.subject.clone(), text: Some(mail.text.clone()), html: mail.html.clone(), saved_at: 1_000, ..Default::default()
        };
        self.drafts.lock().unwrap().as_mut().unwrap().push(d.clone());
        if std::mem::take(&mut *self.drop_answer.lock().unwrap()) { Err(Error::Offline("lost".into())) } else { Ok(d.id) }
    }
    fn remove_drafts(&self, _: &str, ids: &[String]) -> Result<()> {
        self.check()?;
        self.drafts.lock().unwrap().as_mut().unwrap().retain(|d| !ids.contains(&d.id));
        Ok(())
    }
}

fn add(engine: &Engine, name: &str) -> i64 {
    let remote = RemoteAccount { id: name.into(), name: name.into(), personal: true, read_only: false };
    engine.add_account("https://example.org/jmap/session", "user@example.org", &remote).unwrap()
}

fn sync_all(engine: &Engine, account: i64, server: &Fake) {
    for _ in 0..100 {
        if !engine.sync(account, server).unwrap() {
            return;
        }
    }
    panic!("loading never finished");
}

fn threads(engine: &Engine, account: Option<i64>, section: Section) -> Vec<String> {
    engine.inbox(account, section, 0, 1000).unwrap().into_iter().map(|r| r.thread).collect()
}

#[test]
fn actions_offline_survive_a_sync_and_reach_the_server() {
    let engine = Engine::in_memory().unwrap();
    let server = Fake::with(vec![mail(1, false), mail(2, false), mail(3, true)]);
    let a = add(&engine, "a");
    sync_all(&engine, a, &server);
    assert_eq!(threads(&engine, None, Section::New), ["t2", "t1"]);
    assert_eq!(threads(&engine, None, Section::Seen), ["t3"]);

    *server.offline.lock().unwrap() = true;
    engine.mark_seen(a, "t1", true).unwrap();
    engine.archive(a, "t2").unwrap();
    assert!(matches!(engine.sync(a, &server), Err(Error::Offline(_))));
    assert_eq!(engine.new_count(None).unwrap(), 0);
    assert_eq!(threads(&engine, None, Section::Seen), ["t3", "t1"]);
    assert!(engine.has_unsent_actions(a).unwrap());

    *server.offline.lock().unwrap() = false;
    sync_all(&engine, a, &server);
    assert!(!engine.has_unsent_actions(a).unwrap());
    assert!(server.get("e1").seen);
    assert_eq!(server.get("e2").mailboxes, ["arch"]);
}

#[test]
fn undo_restores_the_message() {
    let engine = Engine::in_memory().unwrap();
    let server = Fake::with(vec![mail(1, false)]);
    let a = add(&engine, "a");
    sync_all(&engine, a, &server);
    let undo = engine.delete(a, "t1", None).unwrap();
    assert!(threads(&engine, None, Section::New).is_empty());
    sync_all(&engine, a, &server);
    assert_eq!(server.get("e1").mailboxes, ["bin"]);
    engine.undo(&undo).unwrap();
    assert_eq!(threads(&engine, None, Section::New), ["t1"]);
    sync_all(&engine, a, &server);
    assert_eq!(server.get("e1").mailboxes, ["in"]);
}

#[test]
fn a_message_that_gets_a_new_id_stays_the_same_message() {
    let engine = Engine::in_memory().unwrap();
    let envelope = Envelope { message_id: vec!["1@x".into()], ..Default::default() };
    let server = Fake { new_ids: true, envelope, ..Fake::with(vec![mail(1, false)]) };
    let a = add(&engine, "a");
    sync_all(&engine, a, &server);
    engine.load_conversation(a, "t1", &server).unwrap();
    let reply = engine.reply(a, "t1", false, intro).unwrap();

    let archived = engine.archive(a, "t1").unwrap();
    engine.sync(a, &server).unwrap();
    assert_eq!((server.get("e1+").mailboxes, threads(&engine, None, Section::New).len()), (vec!["arch".to_string()], 0));
    engine.undo(&archived).unwrap();
    engine.sync(a, &server).unwrap();
    assert_eq!(server.get("e1++").mailboxes, ["in"]);
    engine.undo(&archived).unwrap(); // twice does no harm
    // Two moves in one go, and the text is still there without asking the server.
    let spam = engine.mark_spam(a, "t1", None).unwrap();
    engine.sync(a, &server).unwrap();
    engine.undo(&spam).unwrap();
    engine.sync(a, &server).unwrap();
    let messages = engine.conversation(a, "t1").unwrap();
    assert_eq!((messages.len(), messages[0].id.as_str()), (1, server.mail.lock().unwrap()[0].id.as_str()));
    assert!(messages[0].body.is_some());
    assert!(!engine.has_unsent_actions(a).unwrap());

    // An answer begun before still belongs to the message.
    engine.send_later(&reply, Duration::ZERO).unwrap();
    engine.send_waiting(a, &server).unwrap();
    assert_eq!(server.sent.lock().unwrap()[0].0.answers.as_ref(), Some(&messages[0].id));
}

#[test]
fn a_refused_action_shows_the_truth_again() {
    let engine = Engine::in_memory().unwrap();
    let server = Fake::with(vec![mail(1, false)]);
    let a = add(&engine, "a");
    sync_all(&engine, a, &server);
    *server.refuse.lock().unwrap() = true;
    engine.mark_seen(a, "t1", true).unwrap();
    engine.delete(a, "t1", None).unwrap();
    sync_all(&engine, a, &server);
    assert_eq!(threads(&engine, None, Section::New), ["t1"]);
    assert!(!engine.has_unsent_actions(a).unwrap());
}

#[test]
fn archiving_where_no_archive_can_be_made_does_not_block_syncing() {
    let engine = Engine::in_memory().unwrap();
    let server = Fake { no_new_mailboxes: true, ..Fake::with(vec![mail(1, false)]) };
    let a = add(&engine, "a");
    sync_all(&engine, a, &server);
    engine.archive(a, "t1").unwrap();
    sync_all(&engine, a, &server);
    assert_eq!(threads(&engine, None, Section::New), ["t1"]);
}

#[test]
fn an_expired_position_starts_over() {
    let engine = Engine::in_memory().unwrap();
    let server = Fake::with(vec![mail(1, false), mail(2, false)]);
    let a = add(&engine, "a");
    sync_all(&engine, a, &server);
    server.mail.lock().unwrap().remove(0);
    *server.changed.lock().unwrap() = None;
    engine.sync(a, &server).unwrap();
    assert_eq!(threads(&engine, None, Section::New), ["t2"]);
}

#[test]
fn loads_everything_despite_short_pages_and_equal_times() {
    let mut mails: Vec<_> = (0..130).map(|n| Email { received_at: 500, ..mail(n, true) }).collect();
    mails.extend((1000..1100).map(|n| mail(n, true)));
    let engine = Engine::in_memory().unwrap();
    let a = add(&engine, "a");
    sync_all(&engine, a, &Fake::with(mails));
    assert_eq!(threads(&engine, None, Section::Seen).len(), 230);

    let b = add(&engine, "b");
    let short = Fake { page_size: Some(7), ..Fake::with((0..50).map(|n| mail(n, true)).collect()) };
    sync_all(&engine, b, &short);
    assert_eq!(threads(&engine, Some(b), Section::Seen).len(), 50);
}

#[test]
fn unified_inbox_has_no_gaps_while_loading() {
    let engine = Engine::in_memory().unwrap();
    let (busy, quiet) = (add(&engine, "busy"), add(&engine, "quiet"));
    sync_all(&engine, quiet, &Fake::with(vec![mail(5, true), mail(1000, true)]));
    let server = Fake::with((100..400).map(|n| mail(n, true)).collect());
    assert!(engine.sync(busy, &server).unwrap());
    let shown = threads(&engine, None, Section::Seen);
    assert_eq!((shown[0].as_str(), shown.len()), ("t1000", 101)); // t5 waits
    sync_all(&engine, busy, &server);
    assert_eq!(threads(&engine, None, Section::Seen).last().unwrap(), "t5");

    engine.update_account(busy, "Busy", 2, false).unwrap();
    assert_eq!(threads(&engine, None, Section::Seen), ["t1000", "t5"]);
    engine.remove_account(busy).unwrap();
    assert_eq!(engine.accounts().unwrap().len(), 1);
}

#[test]
fn a_conversation_is_one_row() {
    let engine = Engine::in_memory().unwrap();
    let a = add(&engine, "a");
    let older = Email { thread: "t2".into(), has_attachment: true, ..mail(1, false) };
    let server = Fake::with(vec![older, mail(2, true)]);
    sync_all(&engine, a, &server);
    let rows = engine.inbox(None, Section::New, 0, 10).unwrap();
    assert_eq!((rows.len(), rows[0].messages, rows[0].has_attachment), (1, 2, true));
    assert_eq!(rows[0].subject, "Subject 2");
    engine.mark_seen(a, "t2", true).unwrap();
    assert_eq!(engine.new_count(Some(a)).unwrap(), 0);
    engine.mark_seen(a, "t2", false).unwrap();
    engine.mark_all_seen(None, Section::New).unwrap();
    assert_eq!(engine.new_count(None).unwrap(), 0);
}

#[test]
fn marking_all_as_read_can_be_undone() {
    let engine = Engine::in_memory().unwrap();
    let (a, b) = (add(&engine, "a"), add(&engine, "b"));
    let read_before = Email { thread: "t2".into(), ..mail(1, true) };
    let server = Fake::with(vec![read_before, mail(2, false), mail(3, false)]);
    sync_all(&engine, a, &server);
    let other = Fake::with(vec![mail(4, false)]);
    sync_all(&engine, b, &other);
    let undo = engine.mark_all_seen(None, Section::New).unwrap();
    assert_eq!(engine.new_count(None).unwrap(), 0);
    // The servers know already when it is undone.
    sync_all(&engine, a, &server);
    sync_all(&engine, b, &other);
    engine.undo(&undo).unwrap();
    assert_eq!(engine.new_count(None).unwrap(), 3);
    sync_all(&engine, a, &server);
    let seen: Vec<_> = server.mail.lock().unwrap().iter().map(|m| m.seen).collect();
    assert_eq!(seen, [true, false, false]); // what was read before stays read
}

#[test]
fn a_conversation_can_be_read_offline_even_after_it_changes() {
    let engine = Engine::in_memory().unwrap();
    let a = add(&engine, "a");
    let reply = Email { thread: "t2".into(), mailboxes: vec!["sent".into()], ..mail(3, true) };
    let server = Fake::with(vec![mail(2, false), reply]);
    sync_all(&engine, a, &server);
    assert_eq!(engine.conversation(a, "t2").unwrap()[0].body, None);
    engine.load_conversation(a, "t2", &server).unwrap();

    server.mail.lock().unwrap()[0].flagged = true;
    *server.changed.lock().unwrap() = Some(vec!["e2".into()]);
    sync_all(&engine, a, &server);
    *server.offline.lock().unwrap() = true;
    let messages = engine.conversation(a, "t2").unwrap();
    assert_eq!(messages.iter().map(|m| m.id.as_str()).collect::<Vec<_>>(), ["e2", "e3"]);
    assert!(messages[0].flagged);
    assert_eq!(messages[0].body.as_ref().unwrap().text.as_deref(), Some("Text of e2"));
}

#[test]
fn passwords_are_never_sent_without_encryption() {
    let login = Credentials::Basic { username: "u".into(), password: "p".into() };
    let url = "http://mail.example.org/jmap/session".parse().unwrap();
    assert!(matches!(JmapBackend::connect(&url, &login), Err(Error::Insecure(_))));
    assert!(matches!(discover("u@example.org", Some("http://mail.example.org")), Err(Error::Insecure(_))));
}

fn address(name: &str, email: &str) -> Address {
    Address { name: name.into(), email: email.into() }
}

fn intro(who: &str, at: i64) -> String {
    format!("{who} at {at}:")
}

const NOW: Duration = Duration::ZERO;

/// An inbox with one message, `t1`, whose envelope is given.
fn with_mail(envelope: Envelope) -> (Engine, Fake, i64) {
    let engine = Engine::in_memory().unwrap();
    let server = Fake { envelope, ..Fake::with(vec![mail(1, true)]) };
    let a = add(&engine, "a");
    sync_all(&engine, a, &server);
    engine.load_conversation(a, "t1", &server).unwrap();
    (engine, server, a)
}

#[test]
fn a_reply_goes_to_the_right_people_from_the_right_address() {
    let me = address("", "ALIAS@example.org");
    let (bob, eve) = (address("Bob, B.", "bob@x.org"), address("", "eve@x.org"));
    let (engine, server, a) = with_mail(Envelope {
        reply_to: vec![],
        to: vec![me.clone(), bob.clone()],
        cc: vec![eve, bob, address("", "sender@example.org")],
        message_id: vec!["m1@x".into()],
        references: vec!["m0@x".into()],
        unsubscribe: None, attachments: vec![], calendar: None,
    });
    let mut d = engine.reply(a, "t1", false, intro).unwrap();
    assert_eq!((d.to.as_str(), d.cc.as_str(), d.subject.as_str()), ("Sender 1 <sender@example.org>", "", "Re: Subject 1"));
    assert_eq!((d.identity.as_str(), d.quote_intro.as_str(), d.quote.as_str()), ("1", "Sender 1 at 1:", "Text of e1"));

    // Closing and pressing Reply again goes on with the same text.
    d.body = "Yes".into();
    engine.save_draft(&d).unwrap();
    assert_eq!(engine.reply(a, "t1", true, intro).unwrap().body, "Yes");
    engine.send_later(&d, NOW).unwrap();
    engine.sync(a, &server).unwrap();
    let (sent, retry) = server.sent.lock().unwrap().remove(0);
    assert!(!retry && sent.message_id.ends_with("@example.org"));
    assert_eq!((sent.in_reply_to, sent.references), (vec!["m1@x".to_string()], vec!["m0@x".to_string(), "m1@x".into()]));
    assert_eq!((sent.text.as_str(), sent.answers.as_deref()), ("Yes\n\nSender 1 at 1:\n> Text of e1\n", Some("e1")));
    assert_eq!(sent.from, address("Alex", "alias@example.org"));
    assert!(engine.drafts().unwrap().is_empty());

    let d = engine.reply(a, "t1", true, intro).unwrap();
    assert_eq!((d.to.as_str(), d.cc.as_str()), ("Sender 1 <sender@example.org>, \"Bob, B.\" <bob@x.org>", "eve@x.org"));
}

#[test]
fn a_message_is_passed_on() {
    let to = vec![address("", "alias@example.org"), address("Bob", "bob@x.org")];
    let (engine, server, a) = with_mail(Envelope { to, message_id: vec!["m1@x".into()], ..Envelope::default() });
    let above = |m: &Message, to: &str| format!("From: {}\nTo: {to}", m.from_address);
    assert!(engine.forward(a, "t1", "gone", above).is_err());
    let answer = engine.reply(a, "t1", false, intro).unwrap();
    let d = engine.forward(a, "t1", "e1", above).unwrap();
    assert_eq!((d.to.as_str(), d.subject.as_str(), d.identity.as_str(), d.quote.as_str()), ("", "Fwd: Subject 1", "1", "Text of e1"));
    // It is not taken for the answer that was begun, nor for another one passed on.
    assert_ne!((answer.id, engine.forward(a, "t1", "e1", above).unwrap().id), (d.id, d.id));
    assert_eq!(engine.reply(a, "t1", false, intro).unwrap().id, answer.id);

    engine.save_draft(&Draft { to: "eve@x.org".into(), body: "See below".into(), forwarded: false, ..d.clone() }).unwrap();
    let saved = engine.drafts().unwrap().into_iter().find(|s| s.id == d.id).unwrap();
    engine.send_later(&saved, NOW).unwrap();
    engine.sync(a, &server).unwrap();
    let sent = server.sent.lock().unwrap().remove(0).0;
    assert_eq!(sent.text, "See below\n\nFrom: sender@example.org\nTo: alias@example.org, Bob <bob@x.org>\n\nText of e1\n");
    assert_eq!((sent.answers, sent.in_reply_to.len(), sent.references.len()), (None, 0, 0));
}

#[test]
fn a_reply_respects_reply_to_and_follows_up_on_own_messages() {
    let list = address("List", "list@x.org");
    let (engine, _, a) = with_mail(Envelope { reply_to: vec![list], ..Default::default() });
    let d = engine.reply(a, "t1", false, intro).unwrap();
    assert_eq!((d.to.as_str(), d.identity.as_str()), ("List <list@x.org>", "3")); // no hint, so the user name

    let engine = Engine::in_memory().unwrap();
    let own = Email { from_address: "user@example.org".into(), ..mail(1, true) };
    let server = Fake { envelope: Envelope { to: vec![address("", "bob@x.org")], ..Default::default() }, ..Fake::with(vec![own]) };
    let a = add(&engine, "a");
    sync_all(&engine, a, &server);
    engine.load_conversation(a, "t1", &server).unwrap();
    assert_eq!(engine.reply(a, "t1", false, intro).unwrap().to, "bob@x.org");
}

#[test]
fn senders_start_with_the_own_address_and_belong_to_one_account() {
    let engine = Engine::in_memory().unwrap();
    let (a, server) = (add(&engine, "a"), Fake::with(vec![]));
    sync_all(&engine, a, &server);
    let emails = || engine.senders().unwrap().into_iter().map(|s| (s.account, s.email)).collect::<Vec<_>>();
    assert_eq!(emails(), [(a, "User@example.org".into()), (a, "alias@example.org".into()), (a, "team@example.org".into())]);
    let remote = RemoteAccount { id: "team".into(), name: "team".into(), personal: false, read_only: false };
    let t = engine.add_account("https://example.org/jmap/session", "user@example.org", &remote).unwrap();
    sync_all(&engine, t, &server);
    assert_eq!(emails(), [(a, "User@example.org".into()), (a, "alias@example.org".into()), (t, "team@example.org".into())]);
    assert_eq!(engine.new_draft(Some(t)).unwrap().account, t);
    assert_eq!(engine.new_draft(None).unwrap().identity, "3");
}

#[test]
fn a_message_waits_for_the_network_and_is_not_sent_twice() {
    let (engine, server, a) = with_mail(Envelope::default());
    let d = Draft { to: "bob@x.org".into(), body: "Hi".into(), ..engine.new_draft(None).unwrap() };
    *server.offline.lock().unwrap() = true;
    engine.send_later(&d, NOW).unwrap();
    assert!(engine.sync(a, &server).is_err());
    assert_eq!(engine.drafts().unwrap()[0].state, DraftState::Waiting);
    assert_eq!(engine.waiting_to_send().unwrap(), [(a, NOW)]);

    *server.offline.lock().unwrap() = false;
    *server.drop_answer.lock().unwrap() = true;
    assert!(engine.sync(a, &server).is_err());
    engine.sync(a, &server).unwrap();
    engine.sync(a, &server).unwrap();
    let sent = server.sent.lock().unwrap();
    // The second attempt is told to look for the first one, by the same id.
    assert_eq!(sent.iter().map(|(_, retry)| *retry).collect::<Vec<_>>(), [false, true]);
    assert_eq!(sent[0].0.message_id, sent[1].0.message_id);
    assert!(engine.drafts().unwrap().is_empty());
}

#[test]
fn a_message_can_be_taken_back_and_a_refused_one_returns() {
    let (engine, server, a) = with_mail(Envelope::default());
    let d = Draft { to: "bob@x.org".into(), ..engine.new_draft(None).unwrap() };
    engine.send_later(&d, Duration::from_secs(60)).unwrap();
    engine.sync(a, &server).unwrap();
    assert!(server.sent.lock().unwrap().is_empty());
    engine.save_draft(&Draft { to: "late@x.org".into(), ..d.clone() }).unwrap(); // a late autosave changes nothing
    assert_eq!(engine.take_back(d.id).unwrap().unwrap().to, "bob@x.org");
    assert_eq!(engine.waiting_to_send().unwrap(), []);

    *server.answer.lock().unwrap() = Some(Outcome::Rejected("too large".into()));
    engine.send_later(&d, NOW).unwrap();
    engine.sync(a, &server).unwrap();
    let back = engine.drafts().unwrap().remove(0);
    assert_eq!((back.state, back.error.as_deref()), (DraftState::Writing, Some("too large")));
    *server.answer.lock().unwrap() = None;
    engine.send_later(&back, NOW).unwrap();
    engine.send_waiting(a, &server).unwrap();
    assert!(engine.take_back(d.id).unwrap().is_none());
    let ids: Vec<_> = server.sent.lock().unwrap().iter().map(|(m, _)| m.message_id.clone()).collect();
    assert_ne!(ids[0], ids[1]);
}

#[test]
fn files_go_with_a_draft() {
    let (engine, server, a) = with_mail(Envelope::default());
    let d = Draft { to: "bob@x.org".into(), ..engine.new_draft(None).unwrap() };
    let plan = engine.attach(d.id, "../Plan\r\n.pdf", "application/pdf", b"plan").unwrap();
    assert_eq!((plan.name.as_str(), plan.size), ("_Plan.pdf", 4));
    let wrong = engine.attach(d.id, "", "message/rfc822", b"x").unwrap();
    assert_eq!((wrong.name.as_str(), wrong.kind.as_str()), ("file", "application/octet-stream"));
    let odd = engine.attach(d.id, "a", "text/plain\r\nX: y", b"y").unwrap();
    assert_eq!(odd.kind, "application/octet-stream");
    engine.detach(odd.id).unwrap();
    assert!(matches!(engine.attach(d.id, "big", "", &vec![0; 24_999_996]), Err(Error::TooLarge(25_000_000))));

    // Saving the text, which does not know of them, keeps them, and so does a refusal.
    engine.save_draft(&d).unwrap();
    engine.send_later(&d, Duration::from_secs(60)).unwrap();
    assert!(engine.attach(d.id, "late", "", b"x").is_err());
    engine.detach(plan.id).unwrap();
    assert_eq!(engine.take_back(d.id).unwrap().unwrap().files, [plan.clone(), wrong.clone()]);
    *server.answer.lock().unwrap() = Some(Outcome::Rejected("too large".into()));
    engine.send_later(&d, NOW).unwrap();
    engine.sync(a, &server).unwrap();
    assert_eq!(engine.drafts().unwrap()[0].files.len(), 2);
    engine.detach(wrong.id).unwrap();
    *server.answer.lock().unwrap() = None;
    engine.send_later(&d, NOW).unwrap();
    engine.sync(a, &server).unwrap();
    let file = OutgoingFile { name: "_Plan.pdf".into(), kind: "application/pdf".into(), data: b"plan".to_vec() };
    assert_eq!(server.sent.lock().unwrap().last().unwrap().0.files, [file]);
    assert!(engine.drafts().unwrap().is_empty());
    assert!(engine.attach(d.id, "gone", "", b"x").is_err());
}

#[test]
fn bad_recipients_are_caught_before_sending() {
    let (engine, _, _) = with_mail(Envelope::default());
    let d = engine.new_draft(None).unwrap();
    assert!(matches!(engine.send_later(&d, NOW), Err(Error::NoRecipient)));
    let bad = Draft { to: "bob@x.org".into(), cc: "Nora".into(), ..d };
    assert!(matches!(engine.send_later(&bad, NOW), Err(Error::BadAddress(what)) if what == "Nora"));
    assert_eq!(engine.waiting_to_send().unwrap(), []);
}

#[test]
fn completes_people() {
    let (engine, ..) = with_mail(Envelope::default());
    let found = |s: &str| engine.people(s).unwrap().len();
    assert_eq!([found("sen"), found("SENDER 1"), found("1"), found("ender"), found("%"), found("s_n"), found(" ")], [1, 1, 1, 0, 0, 0, 0]);
}

/// Databases as earlier releases made them, with one account, message and waiting action.
#[test]
fn an_update_keeps_accounts_and_mail() {
    keeps_accounts_and_mail("0.1.0", include_str!("version-0.1.0.sql"), 0);
    keeps_accounts_and_mail("0.2.0", include_str!("version-0.2.0.sql"), 1);
    keeps_accounts_and_mail("0.3.0", include_str!("version-0.3.0.sql"), 1);
    keeps_accounts_and_mail("0.4.0", include_str!("version-0.4.0.sql"), 1);
    keeps_accounts_and_mail("0.6.0", include_str!("version-0.6.0.sql"), 1);
}

fn stored_by(version: &str, database: &str) -> std::path::PathBuf {
    let path = std::env::temp_dir().join(format!("hauspost-update-{version}-{}.db", std::process::id()));
    let _ = std::fs::remove_file(&path);
    rusqlite::Connection::open(&path).unwrap().execute_batch(database).unwrap();
    path
}

fn remove_database(path: &std::path::Path) {
    for end in ["", "-wal", "-shm"] {
        let _ = std::fs::remove_file(format!("{}{end}", path.display()));
    }
}

fn keeps_accounts_and_mail(version: &str, database: &str, drafts: usize) {
    let path = stored_by(version, database);
    for _ in 0..2 {
        let engine = Engine::open(&path).unwrap();
        assert_eq!(engine.accounts().unwrap()[0].name, "Home");
        assert_eq!(threads(&engine, None, Section::New), ["t1"]);
        assert_eq!(engine.conversation(1, "t1").unwrap()[0].body.as_ref().unwrap().text.as_deref(), Some("Hello"));
        assert!(engine.has_unsent_actions(1).unwrap());
        assert_eq!(engine.drafts().unwrap().len(), drafts);
        assert!(engine.notices().unwrap().is_empty());
    }
    remove_database(&path);
}

/// Mail from before there were groups is asked about at the next sync.
#[test]
fn an_update_sorts_the_mail_that_is_already_there() {
    let more = "
        WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM n WHERE i < 700)
        INSERT INTO email SELECT 1, 'n' || i, 'n' || i, '', 'shop@x.org', 's', 'p', 2, 0, 0, 0, 0, 0 FROM n;
        INSERT INTO email_mailbox SELECT 1, id, 'in' FROM email WHERE id LIKE 'n%';";
    let database = [include_str!("version-0.3.0.sql"), more].concat();
    let path = stored_by("sorting", &database);
    let engine = Engine::open(&path).unwrap();
    let known = Email { category: Category::Updates, from_address: "nora@example.org".into(), ..mail(1, false) };
    let shop = |n: i64| Email { id: format!("n{n}"), thread: format!("n{n}"), received_at: 2, category: Category::Promotions, ..mail(2, false) };
    let server = Fake::with((1..700).map(shop).chain([known]).collect()); // n700 is gone from the server
    *server.offline.lock().unwrap() = true;
    assert!(engine.sync(1, &server).is_err());
    assert_eq!(engine.new_count(None).unwrap(), 701); // as before, until the server can be asked

    *server.offline.lock().unwrap() = false;
    assert!(engine.sync(1, &server).unwrap()); // in parts, so that a large inbox does not take one long step
    sync_all(&engine, 1, &server);
    let count = |c| engine.new_count_in(None, c).unwrap();
    assert_eq!([count(Category::Primary), count(Category::Updates), count(Category::Promotions)], [1, 1, 699]);
    assert_eq!(engine.conversation(1, "t1").unwrap()[0].body.as_ref().unwrap().text.as_deref(), Some("Hello"));
    assert_eq!(engine.drafts().unwrap().len(), 1);
    assert!(engine.notices().unwrap().is_empty());
    drop(engine);
    remove_database(&path);
}

fn in_group(n: i64, from: &str, category: Category) -> Email {
    Email { from_address: from.into(), category, ..mail(n, false) }
}

#[test]
fn new_mail_is_in_three_groups() {
    let engine = Engine::in_memory().unwrap();
    let news = in_group(3, "news@shop.example", Category::Promotions);
    // Someone answered in a conversation that a machine began.
    let mixed = [in_group(4, "bot@x.org", Category::Updates), Email { thread: "t4".into(), ..in_group(5, "nora@x.org", Category::Primary) }];
    let read = Email { seen: true, ..in_group(6, "news@shop.example", Category::Promotions) };
    let server = Fake::with([vec![mail(1, false), in_group(2, "bot@x.org", Category::Updates), news, read], mixed.to_vec()].concat());
    let (a, b) = (add(&engine, "a"), add(&engine, "b"));
    sync_all(&engine, a, &server);
    let show = |account| [Section::New, Section::Updates, Section::Promotions, Section::Seen].map(|s| threads(&engine, account, s).join(" "));
    assert_eq!(show(None), ["t4 t1", "t2", "t3", "t6"]);
    assert_eq!((engine.new_count(None).unwrap(), engine.new_count_in(Some(a), Category::Updates).unwrap()), (2, 1));

    // Off for one account only.
    sync_all(&engine, b, &Fake::with(vec![in_group(9, "news@shop.example", Category::Promotions)]));
    engine.set_sorting(a, false).unwrap();
    assert_eq!(show(Some(a)), ["t4 t3 t2 t1", "", "", "t6"]);
    assert_eq!(show(None), ["t4 t3 t2 t1", "", "t9", "t6"]);
    assert_eq!((engine.sorting(a, "t3").unwrap(), engine.new_count(None).unwrap()), (None, 4));
    engine.set_sorting(a, true).unwrap();

    // One group off, in every account.
    engine.show_category(Category::Promotions, false).unwrap();
    assert_eq!(engine.categories().unwrap(), [Category::Updates]);
    assert_eq!(show(None), ["t9 t4 t3 t1", "t2", "", "t6"]);
    assert_eq!(engine.sorting(a, "t3").unwrap().unwrap().category, Category::Primary);
    engine.show_category(Category::Updates, false).unwrap();
    assert_eq!(show(None), ["t9 t4 t3 t2 t1", "", "", "t6"]);
    assert_eq!(engine.sorting(a, "t3").unwrap(), None); // nothing to choose from
    for group in [Category::Updates, Category::Promotions] {
        engine.show_category(group, true).unwrap();
    }

    // Marking New as read leaves the other groups alone.
    engine.mark_all_seen(None, Section::New).unwrap();
    assert_eq!(show(None), ["", "t2", "t9 t3", "t6 t4 t1"]);

    // A whole group goes to the archive of each account, and comes back.
    *server.offline.lock().unwrap() = true;
    let undo = engine.archive_all(&[(b, "t9".into()), (a, "t3".into())]).unwrap();
    assert_eq!(show(None), ["", "t2", "", "t6 t4 t1"]);
    assert!(engine.has_unsent_actions(a).unwrap() && engine.has_unsent_actions(b).unwrap());
    engine.undo(&undo).unwrap();
    assert_eq!(show(None), ["", "t2", "t9 t3", "t6 t4 t1"]);
}

#[test]
fn the_choice_for_a_sender_wins() {
    let engine = Engine::in_memory().unwrap();
    let server = Fake::with(vec![in_group(1, "News@Shop.example", Category::Promotions), in_group(2, "nora@x.org", Category::Primary)]);
    let a = add(&engine, "a");
    sync_all(&engine, a, &server);
    let sorting = |thread: &str| engine.sorting(a, thread).unwrap().unwrap();
    assert_eq!(sorting("t1"), Sorting { category: Category::Promotions, sender: "News@Shop.example".into(), rule: None });

    *server.offline.lock().unwrap() = true;
    engine.sort_sender("news@shop.example", Some(Category::Primary)).unwrap();
    engine.sort_sender("nora@x.org", Some(Category::Updates)).unwrap();
    assert_eq!((threads(&engine, None, Section::New), threads(&engine, None, Section::Updates)), (vec!["t1".to_string()], vec!["t2".to_string()]));
    assert_eq!(sorting("t1"), Sorting { category: Category::Primary, sender: "News@Shop.example".into(), rule: Some(Category::Primary) });

    // Also for later mail, and against what is known from sent mail.
    *server.offline.lock().unwrap() = false;
    *server.written.lock().unwrap() = Some(vec![Written { thread: "t2".into(), to: vec!["nora@x.org".into()] }]);
    server.mail.lock().unwrap().extend([in_group(3, "news@shop.example", Category::Promotions), in_group(4, "Nora@x.org", Category::Primary)]);
    *server.changed.lock().unwrap() = Some(vec!["e3".into(), "e4".into()]);
    sync_all(&engine, a, &server);
    assert_eq!((threads(&engine, None, Section::New), threads(&engine, None, Section::Updates)), (vec!["t3".to_string(), "t1".into()], vec!["t4".to_string(), "t2".into()]));
    engine.sort_sender("nora@x.org", None).unwrap();
    engine.sort_sender("news@shop.example", None).unwrap();
    assert_eq!(threads(&engine, None, Section::New), ["t4", "t2"]);

    // One's own messages are nobody to sort.
    let own = Email { thread: "t1".into(), ..in_group(5, "user@example.org", Category::Primary) };
    server.mail.lock().unwrap().push(own);
    *server.changed.lock().unwrap() = Some(vec!["e5".into()]);
    sync_all(&engine, a, &server);
    assert_eq!(sorting("t1").sender, "News@Shop.example");
}

#[test]
fn mail_from_people_the_user_writes_to_is_primary() {
    let engine = Engine::in_memory().unwrap();
    let server = Fake::with(vec![
        in_group(1, "list@club.example", Category::Updates), in_group(2, "Ben@club.example", Category::Updates), in_group(3, "bot@x.org", Category::Updates),
    ]);
    *server.written.lock().unwrap() = Some(vec![Written { thread: "t1".into(), to: vec!["ben@club.example".into()] }]);
    let a = add(&engine, "a");
    sync_all(&engine, a, &server);
    assert_eq!((threads(&engine, None, Section::New), threads(&engine, None, Section::Updates)), (vec!["t2".to_string(), "t1".into()], vec!["t3".to_string()]));

    // Written on another device. Only then is the server asked again.
    server.written.lock().unwrap().as_mut().unwrap().insert(0, Written { thread: "x".into(), to: vec!["bot@x.org".into()] });
    sync_all(&engine, a, &server);
    assert_eq!(threads(&engine, None, Section::Updates), ["t3"]);
    server.mail.lock().unwrap().push(Email { mailboxes: vec!["sent".into()], ..mail(9, true) });
    *server.changed.lock().unwrap() = Some(vec!["e9".into()]);
    sync_all(&engine, a, &server);
    assert_eq!(threads(&engine, None, Section::New), ["t3", "t2", "t1"]);
}

#[test]
fn notices_say_which_group_they_are_in() {
    let engine = Engine::in_memory().unwrap();
    let server = Fake::with(vec![mail(1, true)]);
    let a = add(&engine, "a");
    sync_all(&engine, a, &server);
    let arrive = |e: Email| {
        *server.changed.lock().unwrap() = Some(vec![e.id.clone()]);
        server.mail.lock().unwrap().push(e);
        engine.sync(a, &server).unwrap();
        engine.notices().unwrap().into_iter().map(|n| (n.thread, n.category, n.alert)).collect::<Vec<_>>()
    };
    let t2 = |alert| ("t2".to_string(), Category::Updates, alert);
    assert_eq!(arrive(in_group(2, "bot@x.org", Category::Updates)), [t2(true)]);
    let promotion = in_group(3, "news@x.org", Category::Promotions);
    assert_eq!(arrive(promotion), [("t3".into(), Category::Promotions, true), t2(false)]);
    let answer = Email { thread: "t2".into(), ..in_group(4, "nora@x.org", Category::Primary) };
    assert_eq!(arrive(answer)[0], ("t2".into(), Category::Primary, true));
}

#[test]
fn spam_leaves_the_inbox_and_can_come_back() {
    let engine = Engine::in_memory().unwrap();
    let junk = Email { mailboxes: vec!["junk".into()], ..mail(9, false) };
    let suspicious = Email { possible_spam: true, ..mail(2, false) };
    let server = Fake::with(vec![mail(1, false), suspicious, junk]);
    let a = add(&engine, "a");
    sync_all(&engine, a, &server);
    let spam = || spam(&engine).into_iter().map(|r| r.thread).collect::<Vec<_>>();
    let suspected = || engine.inbox(None, Section::New, 0, 9).unwrap().into_iter().map(|r| r.possible_spam).collect::<Vec<_>>();
    assert_eq!(suspected(), [true, false]);
    assert!(spam().is_empty());
    engine.load_folder(a, &Folder::Role(Role::Junk), None, &server).unwrap();
    assert_eq!(spam(), ["t9"]);
    assert_eq!(threads(&engine, None, Section::New), ["t2", "t1"]);

    let undo = engine.mark_spam(a, "t1", None).unwrap();
    assert_eq!((spam(), threads(&engine, None, Section::New)), (vec!["t9".to_string(), "t1".into()], vec!["t2".into()]));
    assert!(engine.conversation(a, "t1").unwrap().is_empty());
    assert_eq!(engine.conversation_in(a, "t1", Role::Junk).unwrap().len(), 1);
    engine.undo(&undo).unwrap();
    assert_eq!((spam().len(), suspected()), (1, vec![true, false]));

    engine.mark_not_spam(a, "t2").unwrap(); // stays where it is
    engine.mark_not_spam(a, "t9").unwrap();
    engine.sync(a, &server).unwrap();
    assert_eq!((spam().len(), suspected()), (0, vec![false, false, false]));
    assert_eq!(server.get("e9").mailboxes, ["in"]);

    engine.mark_spam(a, "t9", None).unwrap();
    engine.delete(a, "t9", None).unwrap();
    engine.sync(a, &server).unwrap();
    assert_eq!(server.get("e9").mailboxes, ["bin"]);
}

#[test]
fn only_mail_that_just_arrived_is_announced() {
    const DAY: i64 = 24 * 60 * 60;
    let engine = Engine::in_memory().unwrap();
    let server = Fake::with(vec![mail(10 * DAY, false)]);
    let a = add(&engine, "a");
    sync_all(&engine, a, &server);
    let notices = || engine.notices().unwrap().into_iter().map(|n| (n.subject, n.messages, n.alert)).collect::<Vec<_>>();
    let arrive = |emails: Vec<Email>| {
        *server.changed.lock().unwrap() = Some(emails.iter().map(|e| e.id.clone()).collect());
        server.mail.lock().unwrap().extend(emails);
        engine.sync(a, &server).unwrap();
    };
    assert!(notices().is_empty()); // the first download is not news

    let at = |minute: i64| 10 * DAY + minute;
    let one = Email { subject: "One".into(), thread: "t".into(), ..mail(at(1), false) };
    let read = mail(at(2), true);
    let elsewhere = Email { mailboxes: vec!["junk".into()], ..mail(at(3), false) };
    arrive(vec![one.clone(), read, elsewhere, mail(2 * DAY, false)]); // the last one was copied here
    assert_eq!(notices(), [("One".into(), 1, true)]);
    assert_eq!(notices(), [("One".into(), 1, false)]); // told once
    engine.sync(a, &server).unwrap();
    assert_eq!(notices(), [("One".into(), 1, false)]);

    arrive(vec![Email { subject: "Two".into(), thread: "t".into(), ..mail(at(4), false) }]);
    assert_eq!(notices(), [("Two".into(), 2, true)]);

    // The server forgot where we were. What is known stays, and later mail is still news.
    *server.changed.lock().unwrap() = None;
    server.mail.lock().unwrap().push(Email { subject: "Three".into(), ..mail(at(5), false) });
    engine.sync(a, &server).unwrap();
    assert_eq!(notices(), [("Three".into(), 1, true), ("Two".into(), 2, false)]);

    // Read on another device.
    let id = format!("e{}", at(5));
    server.mail.lock().unwrap().iter_mut().find(|e| e.id == id).unwrap().seen = true;
    *server.changed.lock().unwrap() = Some(vec![id]);
    engine.sync(a, &server).unwrap();
    assert_eq!(notices(), [("Two".into(), 2, false)]);

    let undo = engine.archive(a, "t").unwrap();
    assert!(notices().is_empty());
    engine.undo(&undo).unwrap();
    engine.clear_notices(Some((a, "other"))).unwrap();
    assert_eq!(notices().len(), 1);
    engine.clear_notices(Some((a, "t"))).unwrap();
    assert!(notices().is_empty());
}

#[test]
fn some_accounts_together() {
    let engine = Engine::in_memory().unwrap();
    let accounts = ["a", "b", "c"].map(|name| add(&engine, name));
    for (n, account) in (1..).zip(accounts) {
        sync_all(&engine, account, &Fake::with(vec![mail(n, false), mail(n + 3, true)]));
    }
    let [a, b, c] = accounts;
    let shown = |accounts: &[i64], section| engine.inbox(accounts.iter().copied(), section, 0, 99).unwrap().into_iter().map(|r| r.thread).collect::<Vec<_>>();
    assert_eq!(shown(&[a, c], Section::New), ["t3", "t1"]);
    assert_eq!(shown(&[c, a], Section::Seen), ["t6", "t4"]);
    assert_eq!(shown(&[], Section::New), ["t3", "t2", "t1"]);
    assert_eq!(engine.new_count([a, b]).unwrap(), 2);
    engine.mark_all_seen([a, c], Section::New).unwrap();
    assert_eq!(shown(&[], Section::New), ["t2"]);
}

/// In place of the model: texts with a word that asks for something mean the same as the description of
/// Priority. Everything else means the same as that of Other, and each word adds a little of its own.
#[derive(Clone)]
struct Words(std::sync::Arc<std::sync::atomic::AtomicUsize>);

impl priority::Reader for Words {
    fn read(&self, text: &str) -> std::io::Result<Vec<f32>> {
        self.0.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let mut numbers = vec![0.0; 384];
        let asks = ["please", "bitte", "personally"].iter().any(|w| text.to_lowercase().contains(w));
        numbers[usize::from(asks)] = 0.3;
        for (n, word) in ["Invoice", "Party"].iter().enumerate() {
            numbers[2 + n] = if text.contains(word) { 1.0 } else { 0.0 };
        }
        Ok(numbers)
    }
}

fn words() -> (Words, priority::Priority) {
    let words = Words(std::sync::Arc::default());
    (words.clone(), priority::Priority::with(Box::new(words)).unwrap())
}

fn about(n: i64, subject: &str) -> Email {
    Email { subject: subject.into(), ..mail(n, false) }
}

#[test]
fn what_matters_comes_first() {
    let engine = Engine::in_memory().unwrap();
    let (work, home) = (add(&engine, "a"), add(&engine, "b"));
    let news = in_group(4, "bot@x.org", Category::Updates);
    let server = Fake::with(vec![about(1, "Please call"), about(2, "Party"), about(3, "Invoice 1"), news]);
    sync_all(&engine, work, &server);
    sync_all(&engine, home, &Fake::with(vec![about(5, "Invoice 2"), about(6, "Please come")]));
    let (words, model) = words();
    let start = words.0.load(std::sync::atomic::Ordering::Relaxed);
    let read = || words.0.load(std::sync::atomic::Ordering::Relaxed) - start;
    let show = |account| [Section::Priority, Section::Other].map(|s| threads(&engine, account, s).join(" "));

    // Everything waits in Other, and notifications say that nothing is known yet.
    assert_eq!(show(None), ["", "t6 t5 t3 t2 t1"]);
    assert!(engine.needs_priority().unwrap());
    assert!(engine.sort_by_priority(&model, 2).unwrap()); // the newest first
    assert_eq!((show(None), read()), (["t6".into(), "t5 t3 t2 t1".into()], 2));
    assert!(!engine.sort_by_priority(&model, 9).unwrap());
    assert_eq!((show(None), read()), (["t6 t1".into(), "t5 t3 t2".into()], 5)); // not the one in Updates
    assert!(!engine.needs_priority().unwrap());
    assert_eq!([true, false].map(|p| engine.new_count_by(None, p).unwrap()), [2, 3]);
    assert_eq!([true, false].map(|p| engine.new_count_by([home], p).unwrap()), [1, 1]);
    assert_eq!((threads(&engine, None, Section::Updates), engine.new_count(None).unwrap()), (vec!["t4".to_string()], 5));

    // Among only a handful, everything would be far from the middle. Real inboxes have more.
    let crowd = add(&engine, "c");
    engine.update_account(crowd, "c", 0, false).unwrap();
    sync_all(&engine, crowd, &Fake::with((1..=60).map(|n| about(n, "Notes")).collect()));
    engine.sort_by_priority(&model, 99).unwrap();

    // A choice counts at once, and then for similar mail in the same account.
    engine.choose_priority(work, "t3", Some(true)).unwrap();
    assert_eq!(show(Some(work)), ["t3 t1", "t2"]);
    assert!(engine.needs_priority().unwrap());
    *server.changed.lock().unwrap() = Some((7..10).map(|n| format!("e{n}")).collect());
    server.mail.lock().unwrap().extend([about(7, "Invoice 3"), about(8, "Invoice 4"), about(9, "Party again")]);
    engine.sync(work, &server).unwrap();
    engine.choose_priority(work, "t7", Some(true)).unwrap(); // before the model has read it
    engine.sort_by_priority(&model, 9).unwrap();
    assert_eq!(show(Some(work)), ["t8 t7 t3 t1", "t9 t2"]);
    assert_eq!(engine.choose_priority(work, "t2", Some(true)).unwrap(), None);
    assert_eq!(engine.choose_priority(work, "t2", None).unwrap(), Some(true)); // as if it had never been moved
    engine.sort_by_priority(&model, 9).unwrap();
    assert_eq!(show(Some(work)), ["t8 t7 t3 t1", "t9 t2"]);
    engine.choose_priority(work, "t3", Some(false)).unwrap(); // the other way
    assert_eq!(engine.priority(work, "t3").unwrap(), Some(false));
    assert_eq!((engine.priority(work, "t1").unwrap(), engine.priority(work, "t4").unwrap()), (Some(true), None)); // Updates is not sorted this way

    // Off for one account: all its mail counts as Priority.
    engine.set_priority(work, false).unwrap();
    assert_eq!(show(Some(work)), ["t9 t8 t7 t3 t2 t1", ""]);
    assert_eq!(engine.priority(work, "t1").unwrap(), None);
    engine.set_priority(work, true).unwrap();

    // Marking one part as read leaves the other alone.
    assert_eq!(show(Some(home)), ["t6 t5", ""]); // two invoices mattered at work, which says a little about home
    engine.choose_priority(home, "t5", Some(false)).unwrap();
    let undo = engine.mark_all_seen([home], Section::Other).unwrap();
    assert_eq!(show(Some(home)), ["t6", ""]);
    engine.undo(&undo).unwrap();
    engine.forget_priority().unwrap();
    assert_eq!(show(Some(home)), ["", "t6 t5"]);
}

#[test]
fn accounts_learn_most_from_their_own_choices() {
    let engine = Engine::in_memory().unwrap();
    let (work, home) = (add(&engine, "a"), add(&engine, "b"));
    // The same mail in both accounts, wanted at work and not at home.
    for account in [work, home] {
        sync_all(&engine, account, &Fake::with((1..=9).map(|n| about(n, "Invoice")).collect()));
    }
    let (_, model) = words();
    engine.sort_by_priority(&model, 99).unwrap();
    for n in 1..=4 {
        engine.choose_priority(work, &format!("t{n}"), Some(true)).unwrap();
        engine.choose_priority(home, &format!("t{n}"), Some(false)).unwrap();
    }
    engine.sort_by_priority(&model, 99).unwrap();
    assert_eq!([work, home].map(|a| engine.new_count_by([a], true).unwrap()), [9, 0]);
    // Goes with the account.
    engine.remove_account(work).unwrap();
    engine.sort_by_priority(&model, 99).unwrap();
    assert_eq!(engine.new_count_by(None, true).unwrap(), 0);
}

#[test]
fn an_answer_moves_a_conversation_and_old_mail_is_left_alone() {
    const DAY: i64 = 24 * 60 * 60;
    let engine = Engine::in_memory().unwrap();
    let a = add(&engine, "a");
    let server = Fake::with(vec![about(DAY, "Please, from long ago"), about(50 * DAY, "Notes")]);
    sync_all(&engine, a, &server);
    let (_, model) = words();
    engine.sort_by_priority(&model, 9).unwrap();
    let priority = || threads(&engine, None, Section::Priority);
    assert!(priority().is_empty());
    let answer = Email { thread: format!("t{}", 50 * DAY), ..about(50 * DAY + 1, "Re: Notes, please look") };
    *server.changed.lock().unwrap() = Some(vec![answer.id.clone()]);
    server.mail.lock().unwrap().push(answer.clone());
    engine.sync(a, &server).unwrap();
    assert_eq!(engine.notices().unwrap()[0].priority, Some(false)); // what is known so far
    engine.sort_by_priority(&model, 9).unwrap();
    assert_eq!(priority(), [answer.thread]);
    assert_eq!(engine.notices().unwrap()[0].priority, Some(true));
}

#[test]
fn choices_of_the_trial_are_kept() {
    let engine = Engine::in_memory().unwrap();
    let a = add(&engine, "a");
    sync_all(&engine, a, &Fake::with(vec![about(1, "Invoice")]));
    let folder = std::env::temp_dir().join(format!("hauspost-trial-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    let choice = |account: i64| format!(r#"{{"account":{account},"thread":"t1","priority":true,"known":false,"meaning":{:?}}}"#, vec![0.0; 384]);
    std::fs::write(folder.join("choices.json"), format!("[{},{}]", choice(a), choice(99))).unwrap(); // the second account is gone
    engine.take_old_choices(&folder).unwrap();
    engine.take_old_choices(&folder).unwrap();
    assert_eq!(threads(&engine, None, Section::Priority), ["t1"]);
    assert!(!folder.join("choices.json").exists());
    std::fs::remove_dir(folder).unwrap();
}

#[test]
fn unsubscribing_by_mail_goes_out_from_the_right_address() {
    let way = Unsubscribe::Mail { to: "leave@list.example".into(), subject: "stop".into(), body: String::new() };
    let (engine, server, a) = with_mail(Envelope { to: vec![address("", "alias@example.org")], unsubscribe: Some(way), ..Default::default() });
    engine.set_writing(a, "", "My signature").unwrap();
    engine.unsubscribe(a, "t1", "e1").unwrap();
    engine.sync(a, &server).unwrap();
    let (sent, _) = server.sent.lock().unwrap().remove(0);
    assert_eq!((sent.to, sent.subject.as_str(), sent.from.email.as_str()), (vec![address("", "leave@list.example")], "stop", "alias@example.org"));
    assert!(engine.drafts().unwrap().is_empty());
    assert!(engine.unsubscribe(a, "t1", "other").is_err());
}

#[test]
fn a_large_inbox_is_sorted_quickly() {
    let engine = Engine::in_memory().unwrap();
    let a = add(&engine, "a");
    let mail = (1..=3000).map(|n| Email { received_at: n * 600, ..about(n, if n % 7 == 0 { "Please" } else { "Notes" }) });
    sync_all(&engine, a, &Fake { page_size: Some(500), ..Fake::with(mail.collect()) });
    let (words, model) = words();
    let start = std::time::Instant::now();
    while engine.sort_by_priority(&model, 10).unwrap() {}
    assert!(words.0.load(std::sync::atomic::Ordering::Relaxed) < 210); // only the newest are read
    assert_eq!(engine.new_count_by(None, true).unwrap(), 28);
    assert_eq!(threads(&engine, None, Section::Other).len(), 1000);
    // Takes under a second. The first version took minutes.
    assert!(start.elapsed() < Duration::from_secs(20), "{:?}", start.elapsed());
}

#[test]
fn lists_and_counts_agree() {
    let engine = Engine::in_memory().unwrap();
    let (a, b) = (add(&engine, "a"), add(&engine, "b"));
    // Conversations of three messages. In every fourth, an old message is still unread.
    let talk = |n: i64| Email { thread: format!("t{}", n % 20), seen: n != n % 20 || n % 4 != 0, flagged: n == 3, ..mail(n, true) };
    sync_all(&engine, a, &Fake::with((0..60).map(talk).collect()));
    sync_all(&engine, b, &Fake::with(vec![mail(58, true), mail(100, false), in_group(101, "bot@x.org", Category::Updates)]));
    assert_eq!(threads(&engine, None, Section::New), ["t100", "t16", "t12", "t8", "t4", "t0"]);
    assert_eq!(engine.new_counts(None).unwrap(), [(a, 5), (b, 1)].into());
    assert_eq!(engine.new_counts(Some(true)).unwrap(), [].into()); // nothing has been read by a model
    let new = engine.new_mail(&[]).unwrap();
    assert_eq!((new.len(), new[0].category, new[2].row.messages), (7, Category::Updates, 3));

    let seen = |offset, limit| engine.inbox(None, Section::Seen, offset, limit).unwrap();
    let all = seen(0, 99);
    assert_eq!(all.len(), 16);
    assert_eq!(all.iter().map(|r| r.received_at).take(4).collect::<Vec<_>>(), [59, 58, 58, 57]);
    assert_eq!((all[0].messages, all.iter().filter(|r| r.flagged).count()), (3, 1));
    assert_eq!(seen(3, 5), all[3..8]);
}

#[test]
fn what_was_read_is_sorted_too() {
    let engine = Engine::in_memory().unwrap();
    let a = add(&engine, "a");
    let read = |n, subject| Email { seen: true, ..about(n, subject) };
    let news = Email { seen: true, ..in_group(6, "bot@x.org", Category::Updates) };
    let answered = Email { thread: "t3".into(), ..read(5, "Party") }; // the newest message counts
    let old = Email { received_at: -40 * 86400, ..read(9, "Please, long ago") };
    let mail = vec![about(1, "Please call"), read(2, "Please pay"), read(3, "Please come"), read(4, "Notes"), answered, news, old];
    sync_all(&engine, a, &Fake::with(mail));
    let (_, model) = words();
    let show = |account| [Section::Priority, Section::SeenPriority, Section::SeenOther].map(|s| threads(&engine, account, s).join(" "));
    assert!(engine.sort_by_priority(&model, 1).unwrap());
    assert_eq!(show(None), ["t1", "", "t6 t3 t4 t2 t9"]); // what is new comes first
    while engine.sort_by_priority(&model, 9).unwrap() {}
    assert_eq!(show(None), ["t1", "t2", "t6 t3 t4 t9"]);
    assert_eq!(threads(&engine, None, Section::Seen), ["t6", "t3", "t4", "t2", "t9"]);
    // Reading a mail leaves it on its page, and moving it works there too.
    engine.mark_seen(a, "t1", true).unwrap();
    engine.choose_priority(a, "t4", Some(true)).unwrap();
    engine.choose_priority(a, "t2", Some(false)).unwrap();
    assert_eq!(show(Some(a)), ["", "t4 t1", "t6 t3 t2 t9"]);
    engine.set_priority(a, false).unwrap();
    assert_eq!(show(None), ["", "t3 t4 t2 t1 t9", "t6"]);
}

#[test]
fn pages_of_a_large_archive_open_quickly() {
    let engine = Engine::in_memory().unwrap();
    let a = add(&engine, "a");
    let mail = (1..=20_000).map(|n| Email { seen: true, received_at: n * 600, preview: "A few words of text ".repeat(12), ..about(n, if n % 20 == 0 { "Please" } else { "Notes" }) });
    sync_all(&engine, a, &Fake { page_size: Some(2000), ..Fake::with(mail.collect()) });
    let (_, model) = words();
    while engine.sort_by_priority(&model, 50).unwrap() {}
    let start = std::time::Instant::now();
    assert_eq!(engine.inbox(None, Section::SeenPriority, 0, 100).unwrap().len(), 10);
    assert_eq!(engine.inbox(None, Section::SeenOther, 0, 100).unwrap().len(), 100);
    println!("both pages: {:?}", start.elapsed());
    assert!(start.elapsed() < Duration::from_secs(1), "{:?}", start.elapsed());
    // The times go with the rows, also with those that are not listed yet.
    for (half, section) in [(None, Section::Seen), (Some(true), Section::SeenPriority), (Some(false), Section::SeenOther)] {
        let rows = engine.inbox(None, section, 0, 1_000_000).unwrap();
        let start = std::time::Instant::now();
        let times = engine.seen_times(&[], half).unwrap();
        println!("times: {:?}", start.elapsed());
        assert!(start.elapsed() < Duration::from_secs(1), "{:?}", start.elapsed());
        assert_eq!(times, rows.iter().map(|r| r.received_at).collect::<Vec<_>>());
    }
    let start = std::time::Instant::now();
    assert!(!engine.authors("", None, &[]).unwrap().is_empty());
    println!("authors: {:?}", start.elapsed());
    assert!(start.elapsed() < Duration::from_secs(1), "{:?}", start.elapsed());
    for words in ["please", "nothing like it", "from:nobody"] {
        let start = std::time::Instant::now();
        let found = engine.search(words, false, &HashMap::new(), &Default::default(), 200).unwrap().len();
        println!("search: {found} in {:?}", start.elapsed());
        assert!(start.elapsed() < Duration::from_secs(1), "{:?}", start.elapsed());
    }
}

#[test]
fn search_finds_what_is_here_and_what_the_server_has() {
    let engine = Engine::in_memory().unwrap();
    let (a, b) = (add(&engine, "a"), add(&engine, "b"));
    let filed = |n, subject| Email { mailboxes: vec!["old".into()], ..about(n, subject) };
    let first = Fake::with(vec![
        about(1, "Grüße aus MÜNCHEN"), Email { seen: true, has_attachment: true, ..about(2, "Invoice for March") },
        Email { mailboxes: vec!["junk".into()], ..about(3, "Invoice, pay now") }, filed(4, "Invoice for May"),
    ]);
    let second = Fake::with(vec![about(5, "Your invoice")]);
    sync_all(&engine, a, &first);
    sync_all(&engine, b, &second);
    let none = HashMap::new();
    let find = |words: &str, attached, found: &HashMap<_, _>| {
        engine.search(words, attached, found, &Default::default(), 100).unwrap().into_iter().map(|f| f.row.thread).collect::<Vec<_>>().join(" ")
    };
    // On the phone, in any case and order. Mail in Junk is left out.
    assert_eq!(find(" INVOICE ", false, &none), "t5 t2");
    assert_eq!(find("march inv", false, &none), "t2");
    assert_eq!(find("münchen", false, &none), "t1");
    assert_eq!(find("", true, &none), "t2");
    assert_eq!((find("", false, &none), find("\"", false, &none)), (String::new(), String::new()));
    assert_eq!(engine.search("inv", false, &none, &Default::default(), 100).unwrap().iter().map(|f| f.seen).collect::<Vec<_>>(), [false, true]);

    // The server knows older mail, which stays here, and texts.
    let ids = engine.search_server(a, "invoice", false, 100, &first).unwrap();
    assert_eq!(ids.len(), 2);
    assert_eq!(find("invoice", false, &none), "t5 t4 t2");
    assert_eq!(threads(&engine, Some(a), Section::New), ["t1"]); // it is not in the inbox
    let ids = engine.search_server(a, "text of", false, 100, &first).unwrap();
    assert_eq!(find("text of", false, &HashMap::from([(a, ids)])), "t4 t2 t1");
    assert!(engine.search_server(a, "", false, 100, &first).unwrap().is_empty());

    // Opening mail that was filed away unread marks it as read, and asking again does not undo that.
    engine.mark_seen(a, "t4", true).unwrap();
    engine.search_server(a, "invoice", false, 100, &first).unwrap();
    assert!(engine.search("may", false, &none, &Default::default(), 100).unwrap()[0].seen);
    sync_all(&engine, a, &first);
    assert!(first.mail.lock().unwrap().iter().any(|e| e.thread == "t4" && e.seen));
}

#[test]
fn files_have_safe_names() {
    for (given, safe) in [
        ("Rechnung März.pdf", "Rechnung März.pdf"), ("../../etc/passwd", "_.._etc_passwd"), ("", "file"), (".pdf", "pdf"), ("a\u{202e}fdp.exe", "afdp.exe"), ("a\nb\0.txt", "ab.txt"),
    ] {
        assert_eq!(file_name(given), safe);
    }
    let long = file_name(&format!("{}.pdf", "ü".repeat(300)));
    assert!(long.len() <= 120 && long.ends_with("ü.pdf"));
}

/// Mail that is not in the inbox, with an answer by the user.
fn filed() -> (Engine, Fake, i64) {
    let engine = Engine::in_memory().unwrap();
    let a = add(&engine, "a");
    let old = |n, from: &str| Email { seen: true, mailboxes: vec!["old".into()], thread: "t4".into(), from_address: from.into(), ..about(n, "Invoice") };
    let server = Fake { unwatched: true, ..Fake::with(vec![old(4, "nora@x.org"), old(5, "user@example.org")]) };
    sync_all(&engine, a, &server);
    assert_eq!(engine.search_server(a, "invoice", false, 100, &server).unwrap().len(), 2);
    (engine, server, a)
}

fn finds(engine: &Engine) -> usize {
    engine.search("invoice", false, &HashMap::new(), &HashMap::new(), 100).unwrap().iter().map(|f| f.row.messages as usize).sum()
}

#[test]
fn mail_outside_the_inbox_can_be_deleted_and_marked() {
    let (engine, server, a) = filed();
    let places = || { sync_all(&engine, a, &server); server.mail.lock().unwrap().iter().map(|e| (e.mailboxes[0].clone(), e.seen)).collect::<Vec<_>>() };
    let at = |one: &str, two: &str| vec![(one.to_string(), true), (two.to_string(), true)];
    assert!(!engine.in_inbox(a, "t4").unwrap());
    assert!(engine.archive(a, "t4").unwrap().is_empty()); // it is out of the inbox already

    let undo = engine.delete(a, "t4", None).unwrap();
    assert_eq!((undo.is_empty(), finds(&engine)), (false, 0));
    assert_eq!(places(), at("bin", "bin"));
    engine.undo(&undo).unwrap();
    assert_eq!((places(), finds(&engine)), (at("old", "old"), 2));

    // The filter must not learn that the user writes spam.
    let undo = engine.mark_spam(a, "t4", None).unwrap();
    assert_eq!(places(), at("junk", "old"));
    engine.undo(&undo).unwrap();
    assert_eq!(places(), at("old", "old"));

    engine.mark_seen(a, "t4", false).unwrap();
    assert_eq!(places(), [("old".to_string(), false), ("old".to_string(), true)]);
    assert!(!engine.search("invoice", false, &HashMap::new(), &HashMap::new(), 9).unwrap()[0].seen);
}

#[test]
fn mail_that_no_sync_looks_after_follows_the_server() {
    let (engine, server, a) = filed();
    engine.mark_seen(a, "t4", false).unwrap();
    server.mail.lock().unwrap()[1].seen = false;
    // What the user did a moment ago stays, and the rest is as on the server.
    engine.search_server(a, "invoice", false, 100, &server).unwrap();
    assert!(engine.conversation(a, "t4").unwrap().iter().all(|m| !m.seen));
    server.mail.lock().unwrap().remove(1);
    engine.load_conversation(a, "t4", &server).unwrap();
    assert_eq!(finds(&engine), 1);
    server.mail.lock().unwrap().clear();
    engine.load_conversation(a, "t4", &server).unwrap();
    assert_eq!(finds(&engine), 1); // still has to be marked as unread
    sync_all(&engine, a, &server);
    engine.load_conversation(a, "t4", &server).unwrap();
    assert_eq!(finds(&engine), 0);
}

#[test]
fn search_knows_what_the_user_calls_people() {
    let (engine, _, _) = filed();
    let names = HashMap::from([("nora@x.org".to_string(), "Tante Frieda".to_string())]);
    let find = |words: &str| engine.search(words, false, &HashMap::new(), &names, 9).unwrap().len();
    assert_eq!((find("frieda inv"), find("frieda march")), (1, 0));
    assert_eq!((find("from:frieda"), find("from:\"tante frieda\" inv"), find("from:invoice"), find("from:nora@x.org")), (1, 1, 0, 1));
}

#[test]
fn a_search_completes_the_sender() {
    let engine = Engine::in_memory().unwrap();
    let (a, b) = (add(&engine, "a"), add(&engine, "team"));
    let by = |n, name: &str, email: &str| Email { from_name: name.into(), from_address: email.into(), ..mail(n, true) };
    let first = Fake::with(vec![
        by(1, "Nora Lind", "nora@x.org"), by(2, "", "Nora@x.org"), by(3, "Bob Noll", "bob@x.org"), by(4, "Me", "user@example.org"),
        Email { mailboxes: vec!["junk".into()], ..by(5, "Nobody", "no@spam.org") },
    ]);
    sync_all(&engine, a, &first);
    sync_all(&engine, b, &Fake::with(vec![by(6, "Norbert", "bert@y.org")]));
    let find = |start: &str, account, named: &[String]| engine.authors(start, account, named).unwrap().into_iter().map(|p| p.name).collect::<Vec<_>>().join(", ");
    assert_eq!(find("no", None, &[]), "Nora Lind, Norbert, Bob Noll"); // those with the most mail first, and no spam
    assert_eq!((find("no", Some(a), &[]), find("no", Some(b), &[])), ("Nora Lind, Bob Noll".into(), "Norbert".into()));
    assert_eq!((find("nora l", None, &[]), find("%", None, &[])), ("Nora Lind".into(), String::new()));
    assert_eq!(find("frieda", None, &["bob@x.org".into(), "else@x.org".into()]), "Bob Noll");
    assert_eq!((find("", None, &[]), find("user", None, &[])), ("Nora Lind, Norbert, Bob Noll".into(), "Me".into()));

    let found = |words: &str| engine.search(words, false, &HashMap::new(), &HashMap::new(), 9).unwrap().len();
    assert_eq!((found("from:nora@x.org"), found("from:\"bob noll\" subject"), found("from:subject"), found("from:")), (2, 1, 0, 0));
}

#[test]
fn an_answer_to_all_adds_who_is_missing_in_the_one_begun() {
    let people = vec![address("", "user@example.org"), address("Bob", "bob@x.org")];
    let (engine, _, a) = with_mail(Envelope { to: people, cc: vec![address("", "eve@x.org")], ..Default::default() });
    let mut d = engine.reply(a, "t1", false, intro).unwrap();
    (d.body, d.to) = ("Hi".into(), format!("{}, ", d.to));
    engine.save_draft(&d).unwrap();
    for _ in 0..2 {
        let all = engine.reply(a, "t1", true, intro).unwrap();
        assert_eq!((all.id, all.body.as_str(), all.to.as_str(), all.cc.as_str()), (d.id, "Hi", "Sender 1 <sender@example.org>, Bob <bob@x.org>", "eve@x.org"));
        assert_eq!(engine.drafts().unwrap()[0].cc, "eve@x.org");
    }
}

fn is_in(n: i64, mailbox: &str) -> Email {
    Email { mailboxes: vec![mailbox.into()], seen: true, ..mail(n, true) }
}

fn found(found: Vec<Found>) -> Vec<String> {
    found.into_iter().map(|f| f.row.thread).collect()
}

fn own(account: i64, mailbox: &str) -> Folder {
    Folder::Own { account, mailbox: mailbox.into() }
}

#[test]
fn folders_are_listed_as_a_tree() {
    let engine = Engine::in_memory().unwrap();
    let folders = vec![
        ("w", "work", None), ("a", "Archive 2019", None), ("w1", "Zeta", Some("w")), ("x", "Xmas", None),
        ("w2", "alpha", Some("w")), ("d", "Deep", Some("w2")), ("i", "Lists", Some("in")), ("t", "Old", Some("bin")),
        ("c1", "Circle", Some("c2")), ("c2", "Circle", Some("c1")),
    ];
    let server = Fake { folders, ..Fake::with(vec![]) };
    let a = add(&engine, "a");
    sync_all(&engine, a, &server);
    let folders: Vec<_> = engine.folders().unwrap().into_iter().filter(|f| !f.mailbox.starts_with('c')).map(|f| (f.name, f.depth)).collect();
    let names: Vec<_> = folders.iter().map(|f| f.0.as_str()).collect();
    assert_eq!(names, ["Archive 2019", "Lists", "trash / Old", "work", "alpha", "Deep", "Zeta", "Xmas"]);
    assert_eq!(folders.iter().map(|f| f.1).collect::<Vec<_>>(), [0, 0, 0, 0, 1, 2, 1, 0]);
}

#[test]
fn a_folder_loads_page_by_page_without_gaps() {
    let engine = Engine::in_memory().unwrap();
    let mail = (1..=250).map(|n| is_in(n, "x")).chain((1..=30).map(|n| is_in(1000 + n, "bin")));
    let server = Fake { folders: vec![("x", "Xmas", None)], page_size: Some(100), unwatched: true, ..Fake::with(mail.collect()) };
    let a = add(&engine, "a");
    sync_all(&engine, a, &server);
    let x = own(a, "x");
    let none = HashMap::new();
    assert_eq!(engine.folder(&x, &[], &none, 999).unwrap(), []);

    // An old one was read on its own before, as a search does.
    engine.load_conversation(a, "t3", &server).unwrap();
    let next = engine.load_folder(a, &x, None, &server).unwrap().unwrap();
    assert_eq!(next, 151);
    let shown = |next: Option<i64>| found(engine.folder(&x, &[], &next.map(|n| (a, n)).into_iter().collect(), 999).unwrap());
    assert_eq!((shown(Some(next)).len(), shown(None).len()), (100, 101));
    let next = engine.load_folder(a, &x, Some(next), &server).unwrap().unwrap();
    assert_eq!(shown(Some(next)).len(), 199);
    let next = engine.load_folder(a, &x, Some(next), &server).unwrap();
    assert_eq!(next.map(|next| shown(Some(next)).len()), Some(250));
    assert_eq!(engine.load_folder(a, &x, next, &server).unwrap(), None);

    // Another program moves some away, and deletes one for good. A page only speaks for the time it covers.
    server.mail.lock().unwrap().retain(|e| e.id != "e200");
    server.mail.lock().unwrap().iter_mut().filter(|e| e.id == "e10" || e.id == "e240").for_each(|e| e.mailboxes = vec!["bin".into()]);
    engine.load_folder(a, &x, None, &server).unwrap();
    let left = shown(None);
    assert!(left.len() == 248 && left.contains(&"t10".into()) && !left.contains(&"t200".into()));

    let trash = Folder::Role(Role::Trash);
    engine.load_folder(a, &trash, None, &server).unwrap();
    assert_eq!(engine.folder(&trash, &[], &none, 5).unwrap().len(), 5);
    assert_eq!(engine.conversation(a, "t1001").unwrap(), []);
    assert_eq!(engine.conversation_in(a, "t1001", Role::Trash).unwrap().len(), 1);
    // This account has no such place.
    assert_eq!(engine.load_folder(a, &Folder::Role(Role::Archive), None, &server).unwrap(), None);
}

#[test]
fn sent_says_whom_it_went_to_and_archive_leaves_out_the_inbox() {
    let engine = Engine::in_memory().unwrap();
    let to = |names: &[&str]| names.iter().map(|n| Address { name: n.to_string(), email: format!("{}@example.net", n.to_lowercase()) }).collect::<Vec<_>>();
    let filed = |n, mailboxes: &[&str]| Email { mailboxes: mailboxes.iter().map(|m| m.to_string()).collect(), ..mail(n, n != 5) };
    let mail = vec![
        Email { to: to(&["Nora"]), ..filed(1, &["sent"]) }, Email { to: to(&["Nora", "Ben"]), ..filed(2, &["sent", "arch"]) },
        filed(3, &["in", "arch"]), filed(4, &["arch"]), filed(5, &["arch", "x"]),
    ];
    let server = Fake { folders: vec![("x", "Xmas", None)], written: Mutex::new(Some(vec![])), ..Fake::with(mail) };
    let a = add(&engine, "a");
    sync_all(&engine, a, &server);
    let sent = Folder::Role(Role::Sent);
    engine.load_folder(a, &sent, None, &server).unwrap();
    let rows: Vec<_> = engine.folder(&sent, &[], &HashMap::new(), 9).unwrap().into_iter().map(|f| (f.row.from_name, f.row.from_address)).collect();
    assert_eq!(rows, [("Nora, Ben".into(), String::new()), ("Nora".into(), "nora@example.net".into())]);
    engine.load_folder(a, &own(a, "x"), None, &server).unwrap();
    let x = engine.folder(&own(a, "x"), &[], &HashMap::new(), 9).unwrap();
    assert_eq!((x.len(), x[0].seen), (1, false));
}

#[test]
fn a_folder_of_some_accounts() {
    let engine = Engine::in_memory().unwrap();
    let server = Fake::with(vec![is_in(1, "bin"), is_in(2, "bin")]);
    let (a, b) = (add(&engine, "a"), add(&engine, "b"));
    let trash = Folder::Role(Role::Trash);
    for account in [a, b] {
        sync_all(&engine, account, &server);
        engine.load_folder(account, &trash, None, &server).unwrap();
    }
    let of = |accounts: &[i64], reached: &[(i64, i64)]| -> Vec<i64> {
        let rows = engine.folder(&trash, accounts, &reached.iter().copied().collect::<HashMap<_, _>>(), 9).unwrap();
        rows.into_iter().map(|f| f.row.account).collect()
    };
    assert_eq!(of(&[], &[]).len(), 4);
    assert_eq!(of(&[b], &[]), [b, b]);
    assert_eq!(of(&[a, b], &[]).len(), 4);
    assert!(of(&[a], &[(a, i64::MAX)]).is_empty());
}

#[test]
fn moves_mail_to_a_folder_and_back() {
    for new_ids in [false, true] {
        let engine = Engine::in_memory().unwrap();
        let answer = |n, mailbox: &str| Email { thread: "t1".into(), ..is_in(n, mailbox) };
        let folders = vec![("x", "Xmas", None), ("y", "Yard", None)];
        let server = Fake { folders, new_ids, ..Fake::with(vec![mail(1, true), answer(2, "x"), mail(3, true)]) };
        let a = add(&engine, "a");
        sync_all(&engine, a, &server);
        let (x, y) = (own(a, "x"), own(a, "y"));
        engine.load_folder(a, &x, None, &server).unwrap();
        let is = |inbox: &[&str], in_x: usize, in_y: usize| {
            assert_eq!(threads(&engine, None, Section::Seen), inbox);
            let count = |f| engine.folder(f, &[], &HashMap::new(), 9).unwrap().first().map_or(0, |f| f.row.messages as usize);
            assert_eq!((count(&x), count(&y)), (in_x, in_y));
        };
        is(&["t3", "t1"], 1, 0);

        // From the inbox, only what is there.
        let undo = engine.move_to(a, "t1", None, &y).unwrap();
        is(&["t3"], 1, 1);
        sync_all(&engine, a, &server);
        is(&["t3"], 1, 1);
        engine.undo(&undo).unwrap();
        is(&["t3", "t1"], 1, 0);
        sync_all(&engine, a, &server);
        is(&["t3", "t1"], 1, 0);

        // From a folder, only what is in that one.
        engine.move_to(a, "t1", Some(&x), &y).unwrap();
        is(&["t3", "t1"], 0, 1);
        assert!(engine.move_to(a, "t1", Some(&y), &y).unwrap().is_empty());
        engine.move_to(a, "t1", Some(&y), &Folder::Role(Role::Inbox)).unwrap();
        is(&["t3", "t1"], 0, 0);
        let undo = engine.delete(a, "t1", None).unwrap();
        engine.undo(&undo).unwrap();
        sync_all(&engine, a, &server);
        assert!(server.mail.lock().unwrap().iter().all(|e| e.mailboxes == ["in"]), "{:?}", server.mail.lock().unwrap());

        // The archive is made when it is needed.
        engine.move_to(a, "t3", None, &x).unwrap();
        engine.move_to(a, "t3", Some(&x), &Folder::Role(Role::Archive)).unwrap();
        sync_all(&engine, a, &server);
        assert_eq!(server.mail.lock().unwrap().iter().find(|e| e.thread == "t3").unwrap().mailboxes, ["arch"]);

        // Deleting from a folder leaves the rest where it is.
        engine.move_to(a, "t1", None, &x).unwrap();
        engine.delete(a, "t1", Some(&x)).unwrap();
        is(&[], 0, 0);
        assert_eq!(engine.conversation_in(a, "t1", Role::Trash).unwrap().len(), 2);
        let folder = own(a + 1, "x"); // of another account
        assert!(engine.move_to(a, "t3", None, &folder).is_err());
    }
}

/// What is stored of Junk.
fn spam(engine: &Engine) -> Vec<InboxRow> {
    engine.folder(&Folder::Role(Role::Junk), &[], &Default::default(), 999).unwrap().into_iter().map(|f| f.row).collect()
}

#[test]
fn a_new_message_has_the_signature_and_name_of_its_account() {
    let engine = Engine::in_memory().unwrap();
    let server = Fake::with(vec![mail(1, false)]);
    let a = add(&engine, "a");
    sync_all(&engine, a, &server);
    assert_eq!(engine.new_draft(Some(a)).unwrap().body, "");
    engine.set_writing(a, " Alex \r\n Hollis ", "\nAlex\n+49 30 1234 \n\n").unwrap();
    let account = &engine.accounts().unwrap()[0];
    assert_eq!((account.sender_name.as_str(), account.signature.as_str()), ("Alex Hollis", "Alex\n+49 30 1234"));

    let d = engine.new_draft(Some(a)).unwrap();
    assert_eq!(d.body, "\n\nAlex\n+49 30 1234");
    let d_body = d.body.clone();
    engine.send_later(&Draft { to: "bob@x.org".into(), body: format!("Hi{}", d.body), ..d }, Duration::ZERO).unwrap();
    let r = engine.reply(a, "t1", false, |_, _| "They wrote:".into()).unwrap();
    assert_eq!(r.body, "\n\nAlex\n+49 30 1234");
    engine.load_conversation(a, "t1", &server).unwrap();
    assert_eq!(engine.forward(a, "t1", "e1", |_, _| "Forwarded".into()).unwrap().body, d_body);
    // Another name does not reach what the server calls the person.
    assert_eq!(engine.senders().unwrap()[0].name, "Alex");
    engine.sync(a, &server).unwrap();
    engine.set_writing(a, "", "").unwrap();
    engine.send_later(&Draft { to: "bob@x.org".into(), ..engine.new_draft(Some(a)).unwrap() }, Duration::ZERO).unwrap();
    engine.sync(a, &server).unwrap();
    let sent = server.sent.lock().unwrap();
    assert_eq!(sent.iter().map(|(m, _)| (m.from.name.as_str(), m.text.as_str())).collect::<Vec<_>>(), [("Alex Hollis", "Hi\n\nAlex\n+49 30 1234\n"), ("Alex", "\n")]);
}

#[test]
fn images_are_shown_for_chosen_senders() {
    let engine = Engine::in_memory().unwrap();
    assert!(!engine.shows_images("news@shop.example").unwrap());
    engine.show_images("News@Shop.example", true).unwrap();
    engine.show_images("news@shop.example", true).unwrap();
    assert!(engine.shows_images("news@SHOP.example").unwrap());
    assert!(!engine.shows_images("other@shop.example").unwrap());
    engine.show_images("NEWS@shop.example", false).unwrap();
    assert!(!engine.shows_images("news@shop.example").unwrap());
}

/// Subject and text of what the server has in Drafts.
fn on_server(server: &Fake) -> Vec<(String, String)> {
    server.drafts.lock().unwrap().iter().flatten().map(|d| (d.subject.clone(), d.text.clone().unwrap_or_default().trim().to_string())).collect()
}

fn here(engine: &Engine) -> Vec<(String, String)> {
    engine.drafts().unwrap().into_iter().map(|d| (d.subject, d.body)).collect()
}

fn pair(subject: &str, text: &str) -> (String, String) {
    (subject.into(), text.into())
}

fn elsewhere(id: &str, subject: &str, text: &str) -> StoredDraft {
    StoredDraft { id: id.into(), message_id: format!("{id}@other"), subject: subject.into(), text: Some(text.into()), saved_at: 2_000, ..Default::default() }
}

/// A draft that was written here and is on the server.
fn stored(engine: &Engine, server: &Fake, a: i64) -> Draft {
    let d = Draft { subject: "Plan".into(), body: "One".into(), ..engine.new_draft(Some(a)).unwrap() };
    engine.save_draft(&d).unwrap();
    engine.close_draft(d.id);
    sync_all(engine, a, server);
    assert_eq!(on_server(server), [pair("Plan", "One")]);
    d
}

#[test]
fn drafts_go_to_the_server() {
    let (engine, server, a) = with_mail(Envelope::default());
    let d = engine.new_draft(Some(a)).unwrap();
    engine.close_draft(d.id);
    sync_all(&engine, a, &server);
    assert_eq!(server.drafts.lock().unwrap().as_ref(), None); // nothing was written yet

    let d = Draft { to: "Bob <bob@x.org>, eve@".into(), subject: "Plan".into(), body: "One".into(), ..engine.take_back(d.id).unwrap().unwrap() };
    engine.save_draft(&d).unwrap();
    sync_all(&engine, a, &server);
    assert!(on_server(&server).is_empty()); // it is still being written
    assert_eq!(engine.accounts_with_changed_drafts().unwrap(), [a]);
    engine.close_draft(d.id);
    sync_all(&engine, a, &server);
    assert_eq!(on_server(&server), [pair("Plan", "One")]);
    assert_eq!(server.drafts.lock().unwrap().as_ref().unwrap()[0].to, [address("Bob", "bob@x.org")]);
    assert!(engine.accounts_with_changed_drafts().unwrap().is_empty());
    let now = engine.drafts().unwrap().remove(0);
    assert!(now.on_server && now.to == "Bob <bob@x.org>, eve@"); // what is not finished stays here

    engine.save_draft(&d).unwrap(); // says the same as before
    sync_all(&engine, a, &server);
    assert_eq!(*server.drafts_stored.lock().unwrap(), 1);
    let file = engine.attach(d.id, "a.txt", "text/plain", b"x").unwrap();
    sync_all(&engine, a, &server);
    engine.detach(file.id).unwrap();
    engine.save_draft(&Draft { body: "Two".into(), ..d.clone() }).unwrap();
    sync_all(&engine, a, &server);
    assert_eq!((on_server(&server), *server.drafts_stored.lock().unwrap()), (vec![pair("Plan", "Two")], 3));

    // What the user does without a connection happens later.
    *server.offline.lock().unwrap() = true;
    engine.discard_draft(d.id).unwrap();
    assert!(engine.sync(a, &server).is_err());
    *server.offline.lock().unwrap() = false;
    assert_eq!(engine.accounts_with_changed_drafts().unwrap(), [a]);
    sync_all(&engine, a, &server);
    assert!(on_server(&server).is_empty() && here(&engine).is_empty());
}

#[test]
fn sending_takes_the_draft_off_the_server() {
    let (engine, server, a) = with_mail(Envelope::default());
    let d = Draft { to: "bob@x.org".into(), ..stored(&engine, &server, a) };
    engine.send_later(&d, Duration::from_secs(60)).unwrap();
    sync_all(&engine, a, &server);
    assert_eq!(on_server(&server), [pair("Plan", "One")]); // until it is really sent
    engine.take_back(d.id).unwrap();
    engine.send_later(&d, Duration::ZERO).unwrap();
    engine.send_waiting(a, &server).unwrap();
    assert!(on_server(&server).is_empty() && here(&engine).is_empty());
    let sent = server.sent.lock().unwrap();
    assert!(sent.len() == 1 && !sent[0].0.message_id.contains("draft"));
}

#[test]
fn drafts_of_other_programs_appear_here() {
    let (engine, server, a) = with_mail(Envelope::default());
    let file = Attachment { place: "p".into(), name: "../a.pdf".into(), kind: "application/pdf".into(), size: 9 };
    *server.drafts.lock().unwrap() = Some(vec![
        StoredDraft { cut: true, ..elsewhere("long", "Long", "...") },
        StoredDraft {
            from: address("", "TEAM@example.org"), to: vec![address("Bob", "bob@x.org")], bcc: vec![address("", "eve@x.org")],
            text: None, html: Some("<p>Hello <b>you</b> <img src=\"cid:1\"></p>".into()), files: vec![file], in_reply_to: vec!["1@x".into()], references: vec!["0@x".into(), "1@x".into()],
            ..elsewhere("w1", "From the web", "")
        },
    ]);
    sync_all(&engine, a, &server);
    sync_all(&engine, a, &server);
    let d = engine.drafts().unwrap();
    assert_eq!(d.len(), 1);
    let d = d[0].clone();
    assert_eq!((d.to.as_str(), d.bcc.as_str(), d.subject.as_str(), d.body.as_str()), ("Bob <bob@x.org>", "eve@x.org", "From the web", "Hello you"));
    assert!(d.formatted && d.on_server && d.updated_at == 2_000 && d.identity == "2");
    assert_eq!((d.files.len(), d.files[0].name.as_str()), (1, "_a.pdf"));
    assert_eq!(*server.drafts_stored.lock().unwrap(), 0); // there is nothing new to say

    // Changed here, it replaces the one there, and goes out as an answer with its file.
    let d = engine.take_back(d.id).unwrap().unwrap();
    engine.save_draft(&Draft { body: "Hello all".into(), ..d.clone() }).unwrap();
    engine.close_draft(d.id);
    sync_all(&engine, a, &server);
    assert_eq!(on_server(&server), [pair("Long", "..."), pair("From the web", "Hello all")]);
    assert!(!engine.drafts().unwrap()[0].formatted);
    engine.send_later(&d, Duration::ZERO).unwrap();
    sync_all(&engine, a, &server);
    let sent = server.sent.lock().unwrap();
    assert_eq!((sent[0].0.files[0].data.as_slice(), sent[0].0.in_reply_to.as_slice(), &sent[0].0.answers), (&b"p of w1"[..], &["1@x".to_string()][..], &None));
    assert_eq!(on_server(&server), [pair("Long", "...")]);
}

#[test]
fn formatting_is_kept_and_sent() {
    let (engine, server, a) = with_mail(Envelope::default());
    *server.drafts.lock().unwrap() = Some(vec![]);
    let styles = vec![Span { start: 3, end: 6, style: Style::Bold }, Span { start: 40, end: 90, style: Style::Bold }];
    let d = Draft { to: "bob@x.org".into(), subject: "Styled".into(), body: "Hi you\n• one".into(), styles, ..engine.new_draft(Some(a)).unwrap() };
    engine.save_draft(&d).unwrap();
    engine.close_draft(d.id);
    assert_eq!(engine.drafts().unwrap()[0].styles, d.styles[..1]);
    sync_all(&engine, a, &server);

    // Another device reads it the same way.
    let other = Engine::in_memory().unwrap();
    let b = add(&other, "a");
    sync_all(&other, b, &server);
    let there = other.drafts().unwrap().remove(0);
    assert_eq!((there.body.as_str(), &there.styles[..], there.formatted), ("Hi you\n• one", &d.styles[..1], false));

    // Only taking the style away is a change too.
    let stored = *server.drafts_stored.lock().unwrap();
    engine.save_draft(&Draft { styles: vec![], ..d.clone() }).unwrap();
    engine.close_draft(d.id);
    sync_all(&engine, a, &server);
    assert_eq!(*server.drafts_stored.lock().unwrap(), stored + 1);
    engine.send_later(&d, NOW).unwrap();
    engine.send_waiting(a, &server).unwrap();
    let sent = server.sent.lock().unwrap().remove(0).0;
    assert_eq!(sent.text, "Hi you\n• one\n");
    assert!(sent.html.unwrap().contains("<div>Hi <b>you</b></div>\n<ul>\n<li>one</li>\n</ul>"));
    // Without any formatting, it stays plain.
    engine.send_later(&Draft { to: "bob@x.org".into(), body: "Hi\n1. one".into(), ..engine.new_draft(Some(a)).unwrap() }, NOW).unwrap();
    engine.send_waiting(a, &server).unwrap();
    assert_eq!(server.sent.lock().unwrap().remove(0).0.html, None);
}

#[test]
fn a_quoted_message_keeps_its_layout() {
    let page = "<html><head><style>td{color:red}</style></head><body><table><tr><td>Offer <b>1</b></td></tr></table><script>x()</script></body></html>";
    let engine = Engine::in_memory().unwrap();
    let server = Fake { html: Some(page.into()), drafts: Mutex::new(Some(vec![])), ..Fake::with(vec![mail(1, true)]) };
    let a = add(&engine, "a");
    sync_all(&engine, a, &server);
    engine.load_conversation(a, "t1", &server).unwrap();
    let above = |m: &Message, _: &str| format!("From: {}", m.from_address);
    let send = |d: &Draft| {
        engine.send_later(&Draft { to: "bob@x.org".into(), body: "See\nbelow".into(), ..d.clone() }, NOW).unwrap();
        engine.send_waiting(a, &server).unwrap();
        server.sent.lock().unwrap().remove(0).0
    };

    let d = engine.forward(a, "t1", "e1", above).unwrap();
    assert!(d.quote_formatted && d.quote.contains("e1"));
    // Another device takes it over, with the quote apart from the text.
    engine.save_draft(&Draft { body: "See".into(), ..d.clone() }).unwrap();
    engine.close_draft(d.id);
    sync_all(&engine, a, &server);
    let other = Engine::in_memory().unwrap();
    let b = add(&other, "a");
    sync_all(&other, b, &server);
    let there = other.drafts().unwrap().remove(0);
    assert_eq!((there.body.as_str(), there.quote.as_str(), there.formatted, there.quote_formatted), ("See", "From: sender@example.org\n\nOffer 1", false, true));

    let sent = send(&d);
    let html = sent.html.unwrap();
    assert!(html.contains("<div>See</div>\n<div>below</div>\n<br>") && html.contains("td{color:red}") && html.contains("<table><tr><td>Offer <b>1</b></td></tr></table>") && !html.contains("x()"));
    assert!(sent.text.starts_with("See\nbelow\n\nFrom: sender@example.org\n\n"));
    other.send_later(&Draft { to: "bob@x.org".into(), ..there }, NOW).unwrap();
    other.send_waiting(b, &server).unwrap();
    let other = server.sent.lock().unwrap().remove(0).0;
    assert_eq!(other.html.unwrap(), html.replace("<div>See</div>\n<div>below</div>", "<div>See</div>"));

    let answer = engine.reply(a, "t1", false, intro).unwrap();
    let html = send(&answer).html.unwrap();
    assert!(html.contains("<blockquote") && html.contains("<table>") && !html.contains("color:red"));

    // A removed quote is gone in both.
    let answer = engine.reply(a, "t1", false, intro).unwrap();
    let sent = send(&Draft { quote_intro: String::new(), quote: String::new(), ..answer });
    assert_eq!((sent.text.as_str(), sent.html), ("See\nbelow\n", None));
}

const INVITATION: &str = "BEGIN:VCALENDAR\r\nMETHOD:REQUEST\r\nBEGIN:VEVENT\r\nUID:1@x\r\nSEQUENCE:0\r\nDTSTART:29990105T090000Z\r\nSUMMARY:Plan\r\n\
ORGANIZER;CN=Nora:mailto:nora@x.org\r\nATTENDEE;PARTSTAT=NEEDS-ACTION:mailto:team@example.org\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n";

#[test]
fn an_invitation_is_answered() {
    let file = Attachment { place: "ics".into(), kind: "text/calendar".into(), size: 300, ..Default::default() };
    let engine = Engine::in_memory().unwrap();
    let envelope = Envelope { message_id: vec!["m1@x".into()], attachments: vec![file], to: vec![address("", "alias@example.org")], ..Default::default() };
    let again = Email { id: "e2".into(), ..mail(1, true) };
    let server = Fake { envelope, ..Fake::with(vec![mail(1, true), again]) };
    let calendar = |id: &str, ics: &str| server.calendars.lock().unwrap().insert(id.into(), ics.into());
    calendar("e1", INVITATION);
    let a = add(&engine, "a");
    sync_all(&engine, a, &server);
    engine.load_conversation(a, "t1", &server).unwrap(); // the second one is not there
    let look = |i: usize| engine.invitations(a, &engine.conversation(a, "t1").unwrap()).unwrap()[i].clone();
    let first = look(0).unwrap();
    assert_eq!((first.can_answer, first.answer, first.event.title.as_str(), first.organized, look(1)), (true, None, "Plan", false, None));

    engine.answer_invitation(a, "t1", "e1", Answer::Yes, "Accepted: Plan", "Yes").unwrap();
    assert_eq!(look(0).unwrap().answer, Some(Answer::Yes));
    // It is not the reply that was begun.
    let waiting = engine.drafts().unwrap()[0].id;
    engine.take_back(waiting).unwrap();
    let reply = engine.reply(a, "t1", false, intro).unwrap();
    assert_ne!(reply.id, waiting);
    engine.discard_draft(reply.id).unwrap();
    // Thrown away, it was never given.
    engine.discard_draft(waiting).unwrap();
    assert_eq!(look(0).unwrap().answer, None);

    engine.answer_invitation(a, "t1", "e1", Answer::Maybe, "Tentative: Plan", "Maybe").unwrap();
    engine.send_waiting(a, &server).unwrap();
    let sent = server.sent.lock().unwrap().remove(0).0;
    assert_eq!((sent.to[0].email.as_str(), sent.from.email.as_str(), sent.subject.as_str(), &sent.in_reply_to[..]), ("nora@x.org", "team@example.org", "Tentative: Plan", &["m1@x".to_string()][..]));
    let answer = sent.calendar.unwrap();
    assert!(answer.contains("METHOD:REPLY") && answer.contains("PARTSTAT=TENTATIVE") && answer.contains("mailto:team@example.org"));
    assert_eq!(look(0).unwrap().answer, Some(Answer::Maybe));

    // A change asks again, and the first one is out of date.
    calendar("e2", &INVITATION.replace("SEQUENCE:0", "SEQUENCE:1"));
    engine.load_conversation(a, "t1", &server).unwrap();
    let (old, new) = (look(0).unwrap(), look(1).unwrap());
    assert_eq!((old.outdated, old.can_answer, new.outdated, new.can_answer, new.answer), (true, false, false, true, None));
    let show = |ics: &str| {
        let other = Engine::in_memory().unwrap();
        let b = add(&other, "a");
        sync_all(&other, b, &server);
        calendar("e2", ics);
        other.load_conversation(b, "t1", &server).unwrap();
        other.invitations(b, &other.conversation(b, "t1").unwrap()).unwrap().into_iter().map(Option::unwrap).collect::<Vec<_>>()
    };
    let cancelled = show(&INVITATION.replace("REQUEST", "CANCEL"));
    assert_eq!((cancelled[0].can_answer, cancelled[0].outdated, cancelled[1].can_answer, cancelled[1].event.purpose), (false, true, false, Purpose::Cancelled));
    // Answered on another device: this message is from the user themself.
    server.mail.lock().unwrap().iter_mut().find(|m| m.id == "e2").unwrap().from_address = "team@example.org".into();
    assert_eq!(show(&answer)[0].answer, Some(Answer::Maybe));
    assert!(!show(&INVITATION.replace("2999", "2020"))[1].can_answer);
    let own = &show(&INVITATION.replace("nora@x.org", "Alias@example.org"))[1];
    assert!(own.organized && !own.can_answer);
}

#[test]
fn a_draft_changed_elsewhere_is_never_lost() {
    let (engine, server, a) = with_mail(Envelope::default());
    let there = |id: &str, text: &str| *server.drafts.lock().unwrap() = Some(vec![elsewhere(id, "Plan", text)]);
    let d = stored(&engine, &server, a);

    // Only changed there: the new one takes its place.
    there("w1", "Two");
    sync_all(&engine, a, &server);
    assert_eq!(here(&engine), [pair("Plan", "Two")]);

    // Open here, and changed there: what the user sees stays, and both stay once it says something else.
    let old = d.id;
    let d = engine.take_back(engine.drafts().unwrap()[0].id).unwrap().unwrap();
    assert_ne!(d.id, old);
    there("w2", "Three");
    sync_all(&engine, a, &server);
    assert_eq!(here(&engine).len(), 2);
    engine.save_draft(&Draft { body: "Mine".into(), ..d.clone() }).unwrap();
    engine.close_draft(d.id);
    sync_all(&engine, a, &server);
    sync_all(&engine, a, &server);
    assert_eq!(on_server(&server), [pair("Plan", "Three"), pair("Plan", "Mine")]);
    assert_eq!(here(&engine).len(), 2);

    // Sent or discarded there: gone here too.
    *server.drafts.lock().unwrap() = Some(vec![]);
    sync_all(&engine, a, &server);
    assert!(here(&engine).is_empty());

    // Only looked at here meanwhile: it goes once it is closed.
    let d = stored(&engine, &server, a);
    engine.take_back(d.id).unwrap();
    *server.drafts.lock().unwrap() = Some(vec![]);
    sync_all(&engine, a, &server);
    assert_eq!(here(&engine).len(), 1);
    engine.close_draft(d.id);
    sync_all(&engine, a, &server);
    assert!(here(&engine).is_empty() && on_server(&server).is_empty());
}

#[test]
fn a_lost_answer_leaves_no_second_draft() {
    let (engine, server, a) = with_mail(Envelope::default());
    let d = stored(&engine, &server, a);
    engine.save_draft(&Draft { body: "Two".into(), ..d.clone() }).unwrap();
    *server.drop_answer.lock().unwrap() = true;
    assert!(engine.sync(a, &server).is_err());
    assert_eq!(on_server(&server).len(), 2);
    sync_all(&engine, a, &server);
    assert_eq!((on_server(&server), here(&engine)), (vec![pair("Plan", "Two")], vec![pair("Plan", "Two")]));
}

#[test]
fn a_draft_moves_with_its_sender() {
    let (engine, server, a) = with_mail(Envelope::default());
    let t = add(&engine, "team");
    let other = Fake::with(vec![]);
    sync_all(&engine, t, &other);
    let d = stored(&engine, &server, a);
    engine.save_draft(&Draft { account: t, identity: "1".into(), ..d }).unwrap();
    assert_eq!(engine.accounts_with_changed_drafts().unwrap(), [a, t]);
    sync_all(&engine, a, &server);
    sync_all(&engine, t, &other);
    assert!(on_server(&server).is_empty());
    assert_eq!(on_server(&other), [pair("Plan", "One")]);
}

#[test]
fn a_server_without_drafts_does_not_stop_the_mail() {
    let (engine, mut server, a) = with_mail(Envelope::default());
    server.no_new_mailboxes = true;
    let d = Draft { subject: "Plan".into(), ..engine.new_draft(Some(a)).unwrap() };
    engine.save_draft(&d).unwrap();
    engine.close_draft(d.id);
    sync_all(&engine, a, &server);
    server.no_new_mailboxes = false;
    *server.refuse.lock().unwrap() = true;
    sync_all(&engine, a, &server);
    *server.refuse.lock().unwrap() = false;
    sync_all(&engine, a, &server);
    assert!(on_server(&server).is_empty()); // not again before it changes
    assert!(engine.accounts_with_changed_drafts().unwrap().is_empty());
    engine.save_draft(&Draft { subject: "Plan B".into(), ..d }).unwrap();
    sync_all(&engine, a, &server);
    assert_eq!(on_server(&server), [pair("Plan B", "")]);
}

/// Milliseconds since 1970, this many seconds from now.
fn at(seconds: i64) -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_millis() as i64 + seconds * 1000
}

#[test]
fn a_snoozed_conversation_comes_back_on_time() {
    let engine = Engine::in_memory().unwrap();
    let a = add(&engine, "a");
    let server = Fake::with(vec![mail(1, true), mail(2, false), mail(3, false), mail(4, true)]);
    sync_all(&engine, a, &server);
    let new = || threads(&engine, None, Section::New);
    let seen = || threads(&engine, None, Section::Seen);
    assert_eq!((new(), seen()), (vec!["t3".to_string(), "t2".into()], vec!["t4".to_string(), "t1".into()]));
    assert!(!engine.wake().unwrap() && engine.next_due().unwrap().is_none());

    let later = at(3600);
    engine.snooze(a, "t1", Some(later)).unwrap();
    engine.snooze(a, "t3", Some(later + 5)).unwrap();
    assert!(!engine.wake().unwrap());
    assert_eq!((new(), seen()), (vec!["t2".to_string()], vec!["t4".to_string()]));
    let snoozed: Vec<_> = engine.snoozed().unwrap().into_iter().map(|s| (s.row.thread, s.seen, s.until)).collect();
    assert_eq!(snoozed, [("t1".into(), true, later), ("t3".into(), false, later + 5)]);
    assert_eq!((engine.next_due().unwrap(), engine.snoozed_until(a, "t1").unwrap()), (Some(later), Some(later)));
    sync_all(&engine, a, &server); // the server says nothing of it, and does not hear of it
    assert_eq!(new(), ["t2"]);
    engine.mark_all_seen([], Section::New).unwrap();
    engine.snooze(a, "t3", None).unwrap(); // as it was
    assert_eq!(new(), ["t3"]);
    assert!(engine.notices().unwrap().is_empty());

    // What was read is new again, above mail that is younger.
    let now = at(-1);
    engine.snooze(a, "t1", Some(now)).unwrap();
    assert!(engine.wake().unwrap() && !engine.wake().unwrap());
    assert_eq!(new(), ["t1", "t3"]);
    let rows = engine.inbox([], Section::New, 0, 9).unwrap();
    assert_eq!((rows[0].received_at, rows[1].received_at), (now / 1000, 3));
    let notices: Vec<_> = engine.notices().unwrap().into_iter().map(|n| (n.thread, n.is_back, n.alert, n.received_at)).collect();
    assert_eq!(notices, [("t1".into(), true, true, now / 1000)]);
    engine.sync(a, &server).unwrap();
    assert!(!server.get("e1").seen); // for other programs too
    assert!(engine.snoozed().unwrap().is_empty() && engine.next_due().unwrap().is_none());

    // It can be put off again. Once it was read, it is back in its old place.
    engine.snooze(a, "t1", Some(at(-1))).unwrap();
    engine.wake().unwrap();
    engine.mark_seen(a, "t1", true).unwrap();
    assert_eq!(seen(), ["t4", "t2", "t1"]);
    engine.snooze(a, "t2", Some(at(-1))).unwrap();
    engine.wake().unwrap();
    engine.mark_seen(a, "t1", false).unwrap();
    assert_eq!(new(), ["t2", "t3", "t1"]);
}

#[test]
fn an_answer_wakes_a_snoozed_conversation() {
    let engine = Engine::in_memory().unwrap();
    let a = add(&engine, "a");
    let server = Fake::with(vec![mail(1, true), mail(2, true)]);
    sync_all(&engine, a, &server);
    engine.snooze(a, "t1", Some(at(3600))).unwrap();
    engine.snooze(a, "t2", Some(at(3600))).unwrap();
    let answer = Email { thread: "t1".into(), ..mail(3, false) };
    *server.changed.lock().unwrap() = Some(vec![answer.id.clone()]);
    server.mail.lock().unwrap().push(answer);
    engine.sync(a, &server).unwrap();
    assert_eq!(threads(&engine, None, Section::New), ["t1"]);
    assert!(!engine.notices().unwrap()[0].is_back);
    assert_eq!(engine.snoozed().unwrap().len(), 1);

    // Archived meanwhile, it does not come back, and undoing that leaves it asleep.
    let undo = engine.archive(a, "t2").unwrap();
    assert!(engine.snoozed().unwrap().is_empty());
    engine.undo(&undo).unwrap();
    assert!(engine.snoozed().unwrap().len() == 1 && threads(&engine, None, Section::Seen).is_empty());
    engine.archive(a, "t2").unwrap();
    engine.snooze(a, "t2", Some(at(-1))).unwrap();
    assert!(!engine.wake().unwrap() && engine.next_due().unwrap().is_none());
    assert_eq!(threads(&engine, None, Section::New), ["t1"]);
    // Whoever moves it to the inbox wants to see it there.
    engine.snooze(a, "t2", Some(at(3600))).unwrap();
    engine.move_to(a, "t2", None, &Folder::Role(Role::Inbox)).unwrap();
    assert_eq!(threads(&engine, None, Section::Seen), ["t2"]);
}

#[test]
fn a_message_is_sent_at_its_time() {
    let (engine, server, a) = with_mail(Envelope::default());
    let d = Draft { to: "bob@x.org".into(), ..stored(&engine, &server, a) };
    engine.send_later(&d, Duration::from_secs(7200)).unwrap();
    let due = engine.drafts().unwrap()[0].send_at.unwrap();
    assert!((at(7100)..at(7300)).contains(&due) && engine.next_due().unwrap() == Some(due));
    let sooner = at(3600);
    assert!(engine.reschedule(d.id, sooner).unwrap());
    sync_all(&engine, a, &server);
    assert!(server.sent.lock().unwrap().is_empty() && engine.drafts().unwrap()[0].send_at == Some(sooner));
    assert!(engine.reschedule(d.id, at(0)).unwrap());
    engine.send_waiting(a, &server).unwrap();
    assert_eq!(server.sent.lock().unwrap().len(), 1);
    assert!(!engine.reschedule(d.id, sooner).unwrap() && engine.drafts().unwrap().is_empty());

    // Another program may send it before. Then it must not go out twice.
    let d = Draft { to: "bob@x.org".into(), ..stored(&engine, &server, a) };
    engine.send_later(&d, Duration::from_secs(3600)).unwrap();
    server.drafts.lock().unwrap().as_mut().unwrap().clear();
    sync_all(&engine, a, &server);
    let back = engine.drafts().unwrap().remove(0);
    assert!(back.state == DraftState::Writing && back.send_at.is_none() && back.error.is_some());
    assert!(!engine.reschedule(d.id, at(0)).unwrap()); // it waits for nothing
}
