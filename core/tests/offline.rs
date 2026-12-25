//! The engine against a scripted server, for things a real one will not do on demand.

use hauspost_core::*;
use std::sync::Mutex;

#[derive(Default)]
struct Fake {
    mail: Mutex<Vec<Email>>,
    /// Ids to report as changed. `None` means the sync position expired.
    changed: Mutex<Option<Vec<String>>>,
    offline: Mutex<bool>,
    refuse: Mutex<bool>,
    no_new_mailboxes: bool,
    page_size: Option<usize>,
}

fn mail(n: i64, seen: bool) -> Email {
    Email {
        id: format!("e{n}"),
        thread: format!("t{n}"),
        mailboxes: vec!["in".into()],
        from_name: format!("Sender {n}"),
        from_address: "sender@example.org".into(),
        subject: format!("Subject {n}"),
        preview: String::new(),
        received_at: n,
        seen,
        flagged: false,
        has_attachment: false,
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
        Ok(vec![m("in", "inbox"), m("bin", "trash")])
    }
    fn create_mailbox(&self, _: &str, _: &str, _: Role) -> Result<String> {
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
    fn changes(&self, account: &str, _: &str) -> Result<Change> {
        self.check()?;
        let ids = self.changed.lock().unwrap().clone().ok_or(Error::CursorExpired)?;
        Ok(Change { cursor: "2".into(), changed: self.emails(account, &ids)?, removed: vec![] })
    }
    fn conversation(&self, _: &str, thread: &str) -> Result<Vec<(Email, Body)>> {
        self.check()?;
        let mail = self.mail.lock().unwrap();
        let body = |e: &Email| Body { text: Some(format!("Text of {}", e.id)), html: None };
        Ok(mail.iter().filter(|e| e.thread == thread).map(|e| (e.clone(), body(e))).collect())
    }
    fn emails(&self, _: &str, ids: &[String]) -> Result<Vec<Email>> {
        Ok(self.mail.lock().unwrap().iter().filter(|e| ids.contains(&e.id)).cloned().collect())
    }
    fn update(&self, _: &str, updates: &[(String, EmailUpdate)]) -> Result<Vec<Outcome>> {
        self.check()?;
        let refuse = *self.refuse.lock().unwrap();
        let mut mail = self.mail.lock().unwrap();
        Ok(updates.iter().map(|(id, update)| {
            let Some(e) = mail.iter_mut().find(|e| e.id == *id) else { return Outcome::Rejected("notFound".into()) };
            match update {
                _ if refuse => return Outcome::Rejected("forbidden".into()),
                EmailUpdate::Seen(on) => e.seen = *on,
                EmailUpdate::Flagged(on) => e.flagged = *on,
                EmailUpdate::Mailboxes(to) if to.iter().any(|m| m.contains(':')) => return Outcome::Rejected("invalid".into()),
                EmailUpdate::Mailboxes(to) => e.mailboxes = to.clone(),
            }
            Outcome::Done
        }).collect())
    }
}

fn add(engine: &Engine, name: &str) -> i64 {
    let remote = RemoteAccount { id: name.into(), name: name.into(), personal: true, read_only: false };
    engine.add_account("https://example.org/jmap/session", "user", &remote).unwrap()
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
    let undo = engine.delete(a, "t1").unwrap();
    assert!(threads(&engine, None, Section::New).is_empty());
    sync_all(&engine, a, &server);
    assert_eq!(server.get("e1").mailboxes, ["bin"]);
    engine.undo(&undo).unwrap();
    assert_eq!(threads(&engine, None, Section::New), ["t1"]);
    sync_all(&engine, a, &server);
    assert_eq!(server.get("e1").mailboxes, ["in"]);
}

#[test]
fn a_refused_action_shows_the_truth_again() {
    let engine = Engine::in_memory().unwrap();
    let server = Fake::with(vec![mail(1, false)]);
    let a = add(&engine, "a");
    sync_all(&engine, a, &server);
    *server.refuse.lock().unwrap() = true;
    engine.mark_seen(a, "t1", true).unwrap();
    engine.delete(a, "t1").unwrap();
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
    engine.mark_all_seen(None).unwrap();
    assert_eq!(engine.new_count(None).unwrap(), 0);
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
