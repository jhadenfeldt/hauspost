//! Against a real server. Start it with `dev/stalwart.sh up`, then run
//! `cargo test -- --include-ignored`. Deletes all mail of the test accounts.

use hauspost_core::*;
use serde_json::{Value, json};
use std::sync::{LazyLock, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

/// Another one can be given in `HAUSPOST_TEST_SERVER`.
static SERVER: LazyLock<String> =
    LazyLock::new(|| std::env::var("HAUSPOST_TEST_SERVER").unwrap_or_else(|_| "http://127.0.0.1:8080".into()));

/// The tests share the mailboxes, so they take turns.
static TURN: Mutex<()> = Mutex::new(());

fn my_turn() -> MutexGuard<'static, ()> {
    TURN.lock().unwrap_or_else(PoisonError::into_inner)
}

fn jmap(user: &str, calls: Value) -> Value {
    jmap_using(user, &["core", "mail"], calls)
}

fn jmap_using(user: &str, using: &[&str], calls: Value) -> Value {
    let using: Vec<_> = using.iter().map(|u| format!("urn:ietf:params:jmap:{u}")).collect();
    use base64::Engine as _;
    let pair = format!("{user}@example.org:hauspost-{user}-pw");
    let answer: Value = ureq::post(format!("{}/jmap", *SERVER))
        .header("Authorization", format!("Basic {}", base64::engine::general_purpose::STANDARD.encode(pair)))
        .send_json(json!({ "using": using, "methodCalls": calls }))
        .unwrap().body_mut().read_json().unwrap();
    answer["methodResponses"].clone()
}

const RETURNED: &str = "Failed to deliver message";

struct Person { user: &'static str, remote: String, inbox: String }

impl Person {
    fn start_empty(user: &'static str, remote: &str) -> Self {
        let got = jmap(user, json!([
            ["Email/query", { "accountId": remote }, "0"],
            ["Email/set", { "accountId": remote, "#destroy": { "resultOf": "0", "name": "Email/query", "path": "/ids" } }, "1"],
            ["Mailbox/get", { "accountId": remote }, "2"],
        ]));
        let list = got[2][1]["list"].as_array().unwrap();
        for m in list.iter().filter(|m| m["role"] == "archive") {
            jmap(user, json!([["Mailbox/set", { "accountId": remote, "destroy": [m["id"]] }, "0"]]));
        }
        let inbox = list.iter().find(|m| m["role"] == "inbox").unwrap()["id"].as_str().unwrap();
        Person { user, remote: remote.into(), inbox: inbox.into() }
    }

    fn receive(&self, subject: &str, minute: u32) {
        let email = json!({
            "mailboxIds": { &self.inbox: true }, "subject": subject,
            "from": [{ "name": "Nora", "email": "nora@example.net" }],
            "receivedAt": format!("2026-01-01T10:{minute:02}:00Z"),
            "bodyStructure": { "type": "text/plain", "partId": "1" },
            "bodyValues": { "1": { "value": "The spare set is in the blue tin." } },
        });
        let got = jmap(self.user, json!([["Email/set", { "accountId": self.remote, "create": { "m": email } }, "0"]]));
        assert!(got[0][1]["created"]["m"].is_object(), "{got}");
    }

    /// Stores a message with these headers in a mailbox, as another mail program would.
    fn import(&self, mailbox: &str, subject: &str, headers: &str) {
        self.import_raw(mailbox, &format!("{headers}Subject: {subject}\r\nMessage-ID: <{subject}@example.net>\r\n\r\nHi\r\n"));
    }

    fn import_raw(&self, mailbox: &str, text: &str) {
        use base64::Engine as _;
        let got = jmap_using(self.user, &["core", "mail", "blob"], json!([
            ["Blob/upload", { "accountId": self.remote, "create": { "b": { "data": [{ "data:asBase64": base64::engine::general_purpose::STANDARD.encode(text) }] } } }, "0"],
            ["Email/import", { "accountId": self.remote, "emails": { "m": { "blobId": "#b", "mailboxIds": { mailbox: true } } } }, "1"],
        ]));
        assert!(got[1][1]["created"]["m"].is_object(), "{got}");
    }
}

fn sign_in(user: &str) -> JmapBackend {
    let session = discover("", Some(&SERVER)).unwrap();
    let username = format!("{user}@example.org");
    JmapBackend::connect(&session, &Credentials::Basic { username, password: format!("hauspost-{user}-pw") }).unwrap()
}

fn sync_all(engine: &Engine, account: i64, server: &JmapBackend) {
    while engine.sync(account, server).unwrap() {}
}

/// What arrived, except returned mail. What another test sent to nowhere can come back during this one.
fn inbox(engine: &Engine, account: Option<i64>, section: Section) -> Vec<InboxRow> {
    engine.inbox(account, section, 0, 1000).unwrap().into_iter().filter(|r| r.subject != RETURNED).collect()
}

fn subjects(engine: &Engine, account: Option<i64>, section: Section) -> Vec<String> {
    inbox(engine, account, section).into_iter().map(|r| r.subject).collect()
}

#[test]
#[ignore = "needs dev/stalwart.sh up"]
fn unified_inbox_across_two_logins_and_a_shared_mailbox() {
    let _turn = my_turn();
    let (alice, bob) = (sign_in("alice"), sign_in("bob"));
    assert_eq!(alice.accounts().len(), 2);
    let own = alice.accounts().iter().find(|a| a.personal).unwrap().clone();
    let team = alice.accounts().iter().find(|a| !a.personal).unwrap().clone();
    let bobs = bob.accounts()[0].clone();
    assert_eq!(team.name, "team@example.org");

    let alice_box = Person::start_empty("alice", &own.id);
    let team_box = Person::start_empty("alice", &team.id);
    let bob_box = Person::start_empty("bob", &bobs.id);
    alice_box.receive("one", 1);
    bob_box.receive("two", 2);
    team_box.receive("three", 3);

    let engine = Engine::in_memory().unwrap();
    let a = engine.add_account(&SERVER, "alice", &own).unwrap();
    let t = engine.add_account(&SERVER, "alice", &team).unwrap();
    let b = engine.add_account(&SERVER, "bob", &bobs).unwrap();
    for (id, server) in [(a, &alice), (t, &alice), (b, &bob)] {
        sync_all(&engine, id, server);
    }
    assert_eq!(subjects(&engine, None, Section::New), ["three", "two", "one"]);
    let row = &inbox(&engine, Some(a), Section::New)[0];
    assert_eq!((row.from_name.as_str(), row.preview.as_str()), ("Nora", "The spare set is in the blue tin."));
    assert_eq!(row.received_at, 1767261660);
    engine.load_conversation(a, &row.thread, &alice).unwrap();
    let body = engine.conversation(a, &row.thread).unwrap()[0].body.clone().unwrap();
    assert_eq!((body.text.as_deref(), body.html), (Some("The spare set is in the blue tin."), None));

    // New mail arrives as a change, and an action made here reaches a second device.
    alice_box.receive("four", 4);
    sync_all(&engine, a, &alice);
    assert_eq!(subjects(&engine, None, Section::New), ["four", "three", "two", "one"]);
    let thread = |s: &str| {
        inbox(&engine, Some(a), Section::New).into_iter().find(|r| r.subject == s).unwrap().thread
    };
    let (one, four) = (thread("one"), thread("four"));
    engine.mark_seen(a, &one, true).unwrap();
    let undo = engine.archive(a, &four).unwrap(); // Stalwart has no Archive at first
    sync_all(&engine, a, &alice);

    let phone = Engine::in_memory().unwrap();
    let p = phone.add_account(&SERVER, "alice", &own).unwrap();
    sync_all(&phone, p, &alice);
    assert!(subjects(&phone, None, Section::New).is_empty());
    assert_eq!(subjects(&phone, None, Section::Seen), ["one"]);
    assert!(alice.mailboxes(&own.id).unwrap().iter().any(|m| m.role.as_deref() == Some("archive")));

    engine.undo(&undo).unwrap();
    sync_all(&engine, a, &alice);
    sync_all(&phone, p, &alice);
    assert_eq!(subjects(&phone, None, Section::New), ["four"]);

    // The same in the shared mailbox.
    let three = inbox(&engine, Some(t), Section::New)[0].thread.clone();
    engine.delete(t, &three, None).unwrap();
    sync_all(&engine, t, &alice);
    assert_eq!(subjects(&engine, None, Section::New), ["four", "two"]);
    assert!(!engine.has_unsent_actions(t).unwrap());

    // Mail destroyed elsewhere disappears.
    Person::start_empty("bob", &bobs.id);
    sync_all(&engine, b, &bob);
    assert!(subjects(&engine, Some(b), Section::New).is_empty());
}

#[test]
#[ignore = "needs dev/stalwart.sh up"]
fn loads_a_large_inbox_page_by_page() {
    let _turn = my_turn();
    let carol = sign_in("carol");
    let account = carol.accounts()[0].clone();
    let person = Person::start_empty("carol", &account.id);
    for minute in 0..5 {
        let create: serde_json::Map<_, _> = (0..50).map(|n| {
            (format!("m{n}"), json!({
                "mailboxIds": { &person.inbox: true }, "subject": format!("{minute}-{n}"),
                "receivedAt": format!("2026-01-01T10:{minute:02}:{n:02}Z"),
            }))
        }).collect();
        jmap("carol", json!([["Email/set", { "accountId": account.id, "create": create }, "0"]]));
    }
    let engine = Engine::in_memory().unwrap();
    let id = engine.add_account(&SERVER, "carol", &account).unwrap();
    assert!(engine.sync(id, &carol).unwrap());
    assert_eq!(engine.new_count(None).unwrap(), 100);
    sync_all(&engine, id, &carol);
    assert_eq!(engine.new_count(None).unwrap(), 250);
}

#[test]
#[ignore = "needs dev/stalwart.sh up"]
fn a_wrong_password_is_reported_as_such() {
    let session = discover("", Some(&SERVER)).unwrap();
    let wrong = Credentials::Basic { username: "alice@example.org".into(), password: "wrong".into() };
    assert!(matches!(JmapBackend::connect(&session, &wrong), Err(Error::AuthFailed)));
}

/// Syncs until the inbox has `count` conversations. Delivery takes a moment.
fn wait_for_mail(engine: &Engine, account: i64, server: &JmapBackend, count: usize) -> Vec<InboxRow> {
    let start = Instant::now();
    loop {
        sync_all(engine, account, server);
        let rows = inbox(engine, Some(account), Section::New);
        if rows.len() >= count || start.elapsed() > Duration::from_secs(20) {
            assert_eq!(rows.len(), count);
            return rows;
        }
        std::thread::sleep(Duration::from_millis(200));
    }
}

#[test]
#[ignore = "needs dev/stalwart.sh up"]
fn writes_and_replies() {
    let _turn = my_turn();
    let (alice, bob, carol) = (sign_in("alice"), sign_in("bob"), sign_in("carol"));
    let own = alice.accounts().iter().find(|a| a.personal).unwrap().clone();
    let team = alice.accounts().iter().find(|a| !a.personal).unwrap().clone();
    let (bobs, carols) = (bob.accounts()[0].clone(), carol.accounts()[0].clone());
    for (user, account) in [("alice", &own), ("alice", &team), ("bob", &bobs), ("carol", &carols)] {
        Person::start_empty(user, &account.id);
    }
    let engine = Engine::in_memory().unwrap();
    let a = engine.add_account(&SERVER, "alice@example.org", &own).unwrap();
    let t = engine.add_account(&SERVER, "alice@example.org", &team).unwrap();
    let b = engine.add_account(&SERVER, "bob@example.org", &bobs).unwrap();
    let c = engine.add_account(&SERVER, "carol@example.org", &carols).unwrap();
    for (id, server) in [(a, &alice), (t, &alice), (b, &bob), (c, &carol)] {
        sync_all(&engine, id, server);
    }
    let senders: Vec<_> = engine.senders().unwrap().into_iter().map(|s| (s.account, s.email)).collect();
    assert_eq!(senders, [(a, "alice@example.org".into()), (t, "team@example.org".into()), (b, "bob@example.org".into()), (c, "carol@example.org".into())]);

    let raw = |user: &str, account: &str| {
        let got = jmap(user, json!([["Email/query", { "accountId": account }, "0"], ["Email/get", {
            "accountId": account, "properties": ["subject", "mailboxIds", "keywords", "bcc", "header:Bcc:asRaw", "from"],
            "#ids": { "resultOf": "0", "name": "Email/query", "path": "/ids" } }, "1"]]));
        got[1][1]["list"].as_array().unwrap().clone()
    };
    engine.set_writing(a, "Alice Müller", "").unwrap();
    let draft = Draft {
        to: "Bob <bob@example.org>".into(), bcc: "carol@example.org".into(),
        subject: "Schlüssel 🔑".into(), body: "Grüße\n.\nAlice".into(), ..engine.new_draft(Some(a)).unwrap()
    };
    let large: Vec<u8> = (0..3_000_000u32).flat_map(|n| (n as u8 ^ (n >> 8) as u8).to_le_bytes()).collect();
    engine.attach(draft.id, "Größe.txt", "text/plain", b"one\ntwo\r\n").unwrap();
    engine.attach(draft.id, "plan.pdf", "application/pdf", &large).unwrap();
    engine.send_later(&draft, Duration::ZERO).unwrap();
    engine.send_waiting(a, &alice).unwrap();
    assert_eq!(engine.drafts().unwrap(), []);

    let row = wait_for_mail(&engine, b, &bob, 1).remove(0);
    assert_eq!((row.subject.as_str(), row.from_name.as_str()), ("Schlüssel 🔑", "Alice Müller"));
    wait_for_mail(&engine, c, &carol, 1);
    for (user, account) in [("bob", &bobs), ("carol", &carols)] {
        let got = raw(user, &account.id).remove(0);
        assert!(got["bcc"].is_null() && got["header:Bcc:asRaw"].is_null(), "{user} sees who got a blind copy: {got}");
    }
    // Kept under Sent, with nothing left in Drafts.
    let kept = raw("alice", &own.id);
    let sent = alice.mailboxes(&own.id).unwrap().into_iter().find(|m| m.role.as_deref() == Some("sent")).unwrap();
    assert_eq!(kept.len(), 1);
    assert_eq!(kept[0]["mailboxIds"], json!({ sent.id: true }));
    assert!(kept[0]["keywords"]["$seen"] == true && kept[0]["keywords"]["$draft"].is_null());

    engine.load_conversation(b, &row.thread, &bob).unwrap();
    let message = engine.conversation(b, &row.thread).unwrap().remove(0);
    let files = message.body.unwrap().envelope.attachments;
    assert_eq!(files.iter().map(|f| f.name.as_str()).collect::<Vec<_>>(), ["Größe.txt", "plan.pdf"]);
    assert_eq!(engine.attachment(b, &row.thread, &message.id, 0, &bob).unwrap(), b"one\ntwo\r\n");
    assert!(engine.attachment(b, &row.thread, &message.id, 1, &bob).unwrap() == large);

    let reply = engine.reply(b, &row.thread, false, |who, _| format!("{who} wrote:")).unwrap();
    assert_eq!((reply.to.as_str(), reply.subject.as_str()), ("Alice Müller <alice@example.org>", "Re: Schlüssel 🔑"));
    std::thread::sleep(Duration::from_millis(1100)); // the order of arrival is known to the second
    engine.send_later(&Draft { body: "Danke".into(), ..reply }, Duration::ZERO).unwrap();
    sync_all(&engine, b, &bob);
    let answer = wait_for_mail(&engine, a, &alice, 1).remove(0);
    engine.load_conversation(a, &answer.thread, &alice).unwrap();
    let texts: Vec<_> = engine.conversation(a, &answer.thread).unwrap().into_iter()
        .map(|m| m.body.unwrap().text.unwrap().replace('\r', "").trim().to_string()).collect();
    assert_eq!(texts, ["Grüße\n.\nAlice", "Danke\n\nAlice Müller wrote:\n> Grüße\n> .\n> Alice"]);
    assert!(raw("bob", &bobs.id).iter().any(|m| m["keywords"]["$answered"] == true));

    // The connection dropped after sending: asking again finds the message and sends no second one.
    let boxes = alice.mailboxes(&own.id).unwrap();
    let role = |r: &str| boxes.iter().find(|m| m.role.as_deref() == Some(r)).unwrap().id.clone();
    let mut mail = Outgoing {
        message_id: format!("twice-{}@example.org", std::process::id()),
        identity: alice.identities(&own.id).unwrap().into_iter().find(|i| i.email == "alice@example.org").unwrap().id,
        from: Address { name: String::new(), email: "alice@example.org".into() },
        to: vec![Address { name: String::new(), email: "bob@example.org".into() }],
        cc: vec![], bcc: vec![], subject: "Once".into(), text: "Once".into(), html: None, calendar: None, in_reply_to: vec![], references: vec![], answers: None, files: vec![],
    };
    for retry in [false, true, true] {
        assert_eq!(alice.send(&own.id, &mail, &role("drafts"), &role("sent"), retry).unwrap(), Outcome::Done);
    }
    std::thread::sleep(Duration::from_secs(1));
    sync_all(&engine, b, &bob);
    assert_eq!(subjects(&engine, Some(b), Section::New).iter().filter(|s| *s == "Once").count(), 1);

    // A refused message leaves no draft behind on the server.
    mail.message_id = "refused@example.org".into();
    mail.identity = "nobody".into();
    let refused = alice.send(&own.id, &mail, &role("drafts"), &role("sent"), false).unwrap();
    assert!(matches!(&refused, Outcome::Rejected(_)), "{refused:?}");
    assert!(raw("alice", &own.id).iter().all(|m| m["mailboxIds"][role("drafts")].is_null()));

    // As the shared mailbox.
    let shared = Draft { to: "bob@example.org".into(), subject: "From us".into(), ..engine.new_draft(Some(t)).unwrap() };
    engine.send_later(&shared, Duration::ZERO).unwrap();
    engine.send_waiting(t, &alice).unwrap();
    let rows = wait_for_mail(&engine, b, &bob, 3);
    assert_eq!(rows.iter().find(|r| r.subject == "From us").unwrap().from_address, "team@example.org");
}

#[test]
#[ignore = "needs dev/stalwart.sh up"]
fn spam_is_recognized_and_reported() {
    let _turn = my_turn();
    let bob = sign_in("bob");
    let account = bob.accounts()[0].clone();
    let person = Person::start_empty("bob", &account.id);
    let boxes = bob.mailboxes(&account.id).unwrap();
    let junk = boxes.iter().find(|m| m.role.as_deref() == Some("junk")).unwrap().id.clone();
    let raw = |subject: &str, mailbox: &str, headers: &str| {
        person.import(mailbox, subject, &format!("{headers}From: x@example.net\r\nTo: bob@example.org\r\n"));
    };
    raw("fine", &person.inbox, "X-Spam-Score: ham, score=0.50\r\nX-Spam-Status: No\r\n");
    raw("doubtful", &person.inbox, "X-Spam-Score: ham, score=3.80\r\nX-Spam-Status: No\r\n");
    // The sender's own claim comes after the server's.
    raw("forged", &person.inbox, "X-Spam-Score: ham, score=4.10\r\nX-Spam-Status: No\r\nX-Spam-Score: ham, score=-9.00\r\n");
    raw("caught", &junk, "X-Spam-Score: spam, score=8.00\r\nX-Spam-Status: Yes\r\n");

    let engine = Engine::in_memory().unwrap();
    let b = engine.add_account(&SERVER, "bob@example.org", &account).unwrap();
    sync_all(&engine, b, &bob);
    engine.load_folder(b, &Folder::Role(Role::Junk), None, &bob).unwrap();
    let listed = || {
        let mut rows: Vec<_> = inbox(&engine, None, Section::New).into_iter().map(|r| (r.subject, r.possible_spam)).collect();
        rows.sort();
        rows
    };
    assert_eq!(listed(), [("doubtful".into(), true), ("fine".into(), false), ("forged".into(), true)]);
    assert_eq!(spam(&engine)[0].subject, "caught");

    let thread = |s: &str| {
        let rows = inbox(&engine, None, Section::New).into_iter().chain(spam(&engine));
        rows.into_iter().find(|r| r.subject == s).unwrap().thread
    };
    engine.mark_spam(b, &thread("forged"), None).unwrap();
    engine.mark_not_spam(b, &thread("doubtful")).unwrap();
    engine.mark_not_spam(b, &thread("caught")).unwrap();
    sync_all(&engine, b, &bob);
    assert!(!engine.has_unsent_actions(b).unwrap());

    // A second device sees the same.
    let phone = Engine::in_memory().unwrap();
    let p = phone.add_account(&SERVER, "bob@example.org", &account).unwrap();
    sync_all(&phone, p, &bob);
    phone.load_folder(p, &Folder::Role(Role::Junk), None, &bob).unwrap();
    let mut rows: Vec<_> = inbox(&phone, None, Section::New).into_iter().map(|r| (r.subject, r.possible_spam)).collect();
    rows.sort();
    assert_eq!(rows, [("caught".into(), false), ("doubtful".into(), false), ("fine".into(), false)]);
    assert_eq!(spam(&phone).into_iter().map(|r| r.subject).collect::<Vec<_>>(), ["forged"]);
}

#[test]
#[ignore = "needs dev/stalwart.sh up"]
fn mail_is_sorted_by_its_headers_and_by_sent_mail() {
    let _turn = my_turn();
    let bob = sign_in("bob");
    let account = bob.accounts()[0].clone();
    let person = Person::start_empty("bob", &account.id);
    let sent = bob.mailboxes(&account.id).unwrap().into_iter().find(|m| m.role.as_deref() == Some("sent")).unwrap().id;
    let receive = |subject: &str, headers: &str| person.import(&person.inbox, subject, headers);
    const UNSUBSCRIBE: &str = "List-Unsubscribe: <https://example.net/u>,\r\n <mailto:u@example.net>\r\n";
    receive("Hello", "From: Nora <nora@example.net>\r\n");
    receive("Your code is 482913", &format!("From: noreply@app.example\r\n{UNSUBSCRIBE}"));
    receive("Rechnung Nr. 7", "From: shop@example.net\r\nAuto-Submitted: auto-generated\r\n");
    receive("[dev] Release", "From: per@example.net\r\nList-Id: Dev <dev.example.net>\r\nList-Post: <mailto:dev@example.net>\r\n");
    receive("Hello from the garden", &format!("From: hello@garden.example\r\nPrecedence: bulk\r\n{UNSUBSCRIBE}"));
    receive("Our spring", "From: hi@mode.example\r\nFeedback-ID: 1:2:3:esp\r\nList-Unsubscribe: <https://mode.example/u>\r\nList-Unsubscribe-Post: List-Unsubscribe=One-Click\r\n");
    // Bob has written to the club before he had this app, so its mail matters to him.
    receive("Club night", &format!("From: Club@example.net\r\n{UNSUBSCRIBE}"));
    person.import(&sent, "Question", "From: bob@example.org\r\nTo: x@example.net\r\nCc: The club <club@example.net>\r\n");

    let engine = Engine::in_memory().unwrap();
    let b = engine.add_account(&SERVER, "bob@example.org", &account).unwrap();
    sync_all(&engine, b, &bob);
    let sorted = |section| {
        let mut found = subjects(&engine, None, section);
        found.sort();
        found
    };
    assert_eq!(sorted(Section::New), ["Club night", "Hello", "Your code is 482913"]);
    assert_eq!(sorted(Section::Updates), ["Rechnung Nr. 7", "[dev] Release"]);
    assert_eq!(sorted(Section::Promotions), ["Hello from the garden", "Our spring"]);

    // How to get no more of it comes with the text.
    let way = |section, subject: &str| {
        let row = inbox(&engine, None, section).into_iter().find(|r| r.subject == subject).unwrap();
        engine.load_conversation(b, &row.thread, &bob).unwrap();
        engine.conversation(b, &row.thread).unwrap()[0].body.clone().unwrap().envelope.unsubscribe
    };
    assert_eq!(way(Section::New, "Hello"), None);
    assert_eq!(way(Section::Promotions, "Hello from the garden"), Some(Unsubscribe::Mail { to: "u@example.net".into(), subject: "unsubscribe".into(), body: String::new() }));
    assert_eq!(way(Section::Promotions, "Our spring"), Some(Unsubscribe::OneClick { url: "https://mode.example/u".into() }));

    // Writing to someone moves their mail to Primary.
    let draft = Draft { to: "hi@mode.example".into(), subject: "Sizes?".into(), ..engine.new_draft(Some(b)).unwrap() };
    engine.send_later(&draft, Duration::ZERO).unwrap();
    sync_all(&engine, b, &bob);
    assert_eq!(engine.drafts().unwrap(), []);
    assert_eq!(sorted(Section::Promotions), ["Hello from the garden"]);
}

#[test]
#[ignore = "needs dev/stalwart.sh up"]
fn the_server_reports_new_mail() {
    let _turn = my_turn();
    let carol = sign_in("carol");
    let account = carol.accounts()[0].clone();
    let person = Person::start_empty("carol", &account.id);
    person.receive("before", 1);
    let engine = Engine::in_memory().unwrap();
    let c = engine.add_account(&SERVER, "carol@example.org", &account).unwrap();
    sync_all(&engine, c, &carol);

    let mut listener = carol.listen().unwrap();
    let (tell, told) = std::sync::mpsc::channel();
    std::thread::spawn(move || while listener.next().is_ok() { let _ = tell.send(()); });
    while told.recv_timeout(Duration::from_secs(2)).is_ok() {} // echoes of the above
    person.receive("news", 2);
    let start = Instant::now();
    told.recv_timeout(Duration::from_secs(10)).expect("no report");
    println!("reported after {:?}", start.elapsed());
    engine.sync(c, &carol).unwrap();
    let notices = engine.notices().unwrap();
    assert_eq!(notices.iter().map(|n| (n.subject.as_str(), n.alert)).collect::<Vec<_>>(), [("news", true)]);

    // Reading it on another device is reported too.
    let phone = Engine::in_memory().unwrap();
    let p = phone.add_account(&SERVER, "carol@example.org", &account).unwrap();
    sync_all(&phone, p, &carol);
    phone.mark_seen(p, &notices[0].thread, true).unwrap();
    while told.try_recv().is_ok() {}
    phone.sync(p, &carol).unwrap();
    told.recv_timeout(Duration::from_secs(10)).expect("no report of reading");
    engine.sync(c, &carol).unwrap();
    assert!(engine.notices().unwrap().is_empty());
}

#[test]
#[ignore = "needs dev/stalwart.sh up"]
fn searches_mail_that_is_not_on_the_phone() {
    let _turn = my_turn();
    let bob = sign_in("bob");
    let account = bob.accounts()[0].clone();
    let person = Person::start_empty("bob", &account.id);
    person.receive("one", 1);
    let engine = Engine::in_memory().unwrap();
    let b = engine.add_account(&SERVER, "bob", &account).unwrap();
    sync_all(&engine, b, &bob);
    let sent = bob.mailboxes(&account.id).unwrap().into_iter().find(|m| m.role.as_deref() == Some("sent")).unwrap().id;
    let mixed = "MIME-Version: 1.0\r\nContent-Type: multipart/mixed; boundary=b\r\n";
    let text = "--b\r\nContent-Type: text/plain; charset=utf-8\r\n\r\nDie Schlüssel für Köln\r\n--b\r\nContent-Type: application/pdf\r\nContent-Disposition: attachment; filename=a.pdf\r\n\r\nx\r\n--b--\r\n";
    person.import_raw(&sent, &format!("From: bob@example.org\r\nSubject: two\r\nMessage-ID: <two@example.net>\r\n{mixed}\r\n{text}"));
    let find = |words: &str, attached| {
        let start = std::time::Instant::now();
        let ids = engine.search_server(b, words, attached, 50, &bob).unwrap();
        println!("server: {:?}", start.elapsed());
        let found = engine.search(words, attached, &std::collections::HashMap::from([(b, ids)]), &Default::default(), 50).unwrap();
        found.into_iter().map(|f| f.row.subject).filter(|s| s != RETURNED).collect::<Vec<_>>()
    };
    let end = std::time::Instant::now() + std::time::Duration::from_secs(20);
    while find("schlüssel köln", false) != ["two"] || find("spare tin", false) != ["one"] {
        assert!(std::time::Instant::now() < end, "{:?}", find("schlüssel köln", false)); // it takes a moment to read new mail
        std::thread::sleep(std::time::Duration::from_millis(200));
    }
    assert_eq!(find("", true), ["two"]);
    assert_eq!((find("from:bob@example.org", false), find("from:bob@example.org köln", true)), (vec!["two".to_string()], vec!["two".to_string()]));
    assert!(find("from:köln", false).is_empty() && find("from:bob@example.org spare", false).is_empty());
    assert!(find("spare köln", false).is_empty());

    // The file can be downloaded.
    let thread = engine.search("two", false, &Default::default(), &Default::default(), 9).unwrap().remove(0).row.thread;
    engine.load_conversation(b, &thread, &bob).unwrap();
    let message = engine.conversation(b, &thread).unwrap().remove(0);
    let files = message.body.unwrap().envelope.attachments;
    assert_eq!(files.iter().map(|f| (f.name.as_str(), f.kind.as_str())).collect::<Vec<_>>(), [("a.pdf", "application/pdf")]);
    assert_eq!(engine.attachment(b, &thread, &message.id, 0, &bob).unwrap(), b"x");
    assert!(engine.attachment(b, &thread, &message.id, 1, &bob).is_err());
}

#[test]
#[ignore = "needs dev/stalwart.sh up"]
fn mail_moves_between_folders() {
    let _turn = my_turn();
    let bob = sign_in("bob");
    let account = bob.accounts()[0].clone();
    let person = Person::start_empty("bob", &account.id);
    // Twice, because a folder with others in it stays.
    let clean = || for m in (0..2).flat_map(|_| bob.mailboxes(&account.id).unwrap()).filter(|m| m.role.is_none()) {
        jmap("bob", json!([["Mailbox/set", { "accountId": account.id, "destroy": [m.id], "onDestroyRemoveEmails": true }, "0"]]));
    };
    clean();
    let make = |name: &str, parent: Value| {
        let got = jmap("bob", json!([["Mailbox/set", { "accountId": account.id, "create": { "m": { "name": name, "parentId": parent } } }, "0"]]));
        got[0][1]["created"]["m"]["id"].as_str().unwrap().to_string()
    };
    let work = make("Work", Value::Null);
    let clients = make("Clients", json!(work));
    person.receive("one", 1);
    person.import(&clients, "two", "From: x@example.net\r\nTo: Bob <bob@example.org>\r\n");
    let sent = bob.mailboxes(&account.id).unwrap().into_iter().find(|m| m.role.as_deref() == Some("sent")).unwrap().id;
    person.import(&sent, "three", "From: bob@example.org\r\nTo: Nora <nora@example.net>\r\n");

    let engine = Engine::in_memory().unwrap();
    let b = engine.add_account(&SERVER, "bob@example.org", &account).unwrap();
    sync_all(&engine, b, &bob);
    let folders: Vec<_> = engine.folders().unwrap().into_iter().map(|f| (f.name, f.depth)).collect();
    assert_eq!(folders, [("Work".into(), 0), ("Clients".into(), 1)]);
    let clients = Folder::Own { account: b, mailbox: clients };
    let list = |folder: &Folder| {
        assert_eq!(engine.load_folder(b, folder, None, &bob).unwrap().and_then(|until| engine.load_folder(b, folder, Some(until), &bob).unwrap()), None);
        engine.folder(folder, &[], &Default::default(), 9).unwrap().into_iter().map(|f| (f.row.from_name, f.row.subject)).collect::<Vec<_>>()
    };
    assert_eq!(list(&Folder::Role(Role::Sent))[0], ("Nora".into(), "three".into()));
    assert_eq!(list(&clients).len(), 1);

    let thread = inbox(&engine, Some(b), Section::New).remove(0).thread;
    let undo = engine.move_to(b, &thread, None, &clients).unwrap();
    sync_all(&engine, b, &bob);
    assert_eq!((subjects(&engine, Some(b), Section::New).len(), list(&clients).len()), (0, 2));
    engine.undo(&undo).unwrap();
    sync_all(&engine, b, &bob);
    assert_eq!((subjects(&engine, Some(b), Section::New), list(&clients).len()), (vec!["one".into()], 1));
    // There is no archive yet.
    engine.move_to(b, &thread, None, &Folder::Role(Role::Archive)).unwrap();
    sync_all(&engine, b, &bob);
    assert_eq!(list(&Folder::Role(Role::Archive))[0].1, "one");
    clean();
}

/// What is stored of Junk.
fn spam(engine: &Engine) -> Vec<InboxRow> {
    engine.folder(&Folder::Role(Role::Junk), &[], &Default::default(), 999).unwrap().into_iter().map(|f| f.row).collect()
}

#[test]
#[ignore = "needs dev/stalwart.sh up"]
fn drafts_are_the_same_on_two_devices() {
    let _turn = my_turn();
    let bob = sign_in("bob");
    let account = bob.accounts()[0].clone();
    Person::start_empty("bob", &account.id);
    let (phone, mac) = (Engine::in_memory().unwrap(), Engine::in_memory().unwrap());
    let add = |engine: &Engine| engine.add_account(&SERVER, "bob@example.org", &account).unwrap();
    let (p, m) = (add(&phone), add(&mac));
    let sync = || for _ in 0..2 {
        sync_all(&phone, p, &bob);
        sync_all(&mac, m, &bob);
    };
    sync();

    let d = Draft { to: "Alice <alice@example.org>, x@".into(), bcc: "carol@example.org".into(), subject: "Größe".into(), body: "Eins\n\nzwei".into(), styles: vec![Span { start: 6, end: 10, style: Style::Bold }], ..phone.new_draft(Some(p)).unwrap() };
    phone.save_draft(&d).unwrap();
    phone.attach(d.id, "Maße.txt", "text/plain", b"one\r\ntwo").unwrap();
    phone.close_draft(d.id);
    sync();
    let there = mac.drafts().unwrap();
    assert_eq!(there.len(), 1);
    let there = mac.take_back(there[0].id).unwrap().unwrap();
    assert_eq!((there.to.as_str(), there.bcc.as_str(), there.subject.as_str(), there.body.as_str()), ("Alice <alice@example.org>", "carol@example.org", "Größe", "Eins\n\nzwei"));
    assert_eq!((there.files[0].name.as_str(), there.formatted, &there.styles), ("Maße.txt", false, &vec![Span { start: 6, end: 10, style: Style::Bold }]));

    mac.save_draft(&Draft { body: "Drei".into(), ..there.clone() }).unwrap();
    mac.close_draft(there.id);
    sync();
    let back = phone.drafts().unwrap();
    assert_eq!((back.len(), back[0].body.as_str(), back[0].files.len()), (1, "Drei", 1));

    // Changed on both without a connection.
    phone.save_draft(&Draft { body: "From the phone".into(), ..back[0].clone() }).unwrap();
    mac.save_draft(&Draft { body: "From the Mac".into(), ..there.clone() }).unwrap();
    sync();
    for engine in [&phone, &mac] {
        let mut bodies: Vec<_> = engine.drafts().unwrap().into_iter().map(|d| d.body).collect();
        bodies.sort();
        assert_eq!(bodies, ["From the Mac", "From the phone"]);
    }
    for d in phone.drafts().unwrap() {
        phone.discard_draft(d.id).unwrap();
    }
    sync();
    assert_eq!(mac.drafts().unwrap(), []);

    // As a web mailer leaves it.
    let box_id = bob.mailboxes(&account.id).unwrap().into_iter().find(|m| m.role.as_deref() == Some("drafts")).unwrap().id;
    let web = json!({ "mailboxIds": { box_id: true }, "keywords": { "$draft": true }, "subject": "Web", "from": [{ "email": "bob@example.org" }],
        "htmlBody": [{ "type": "text/html", "partId": "1" }], "bodyValues": { "1": { "value": "<p>Hello <b>you</b></p>" } } });
    jmap("bob", json!([["Email/set", { "accountId": account.id, "create": { "w": web } }, "0"]]));
    sync();
    let web = phone.drafts().unwrap().remove(0);
    assert!(!web.formatted && web.styles.len() == 1 && web.body == "Hello you" && web.to.is_empty());

    // Sent from one, it is gone from the other, and there is only the copy in Sent.
    phone.send_later(&Draft { to: "bob@example.org".into(), ..web }, Duration::ZERO).unwrap();
    phone.send_waiting(p, &bob).unwrap();
    sync();
    assert_eq!((phone.drafts().unwrap(), mac.drafts().unwrap()), (vec![], vec![]));
    let left = jmap("bob", json!([["Email/query", { "accountId": account.id, "filter": { "hasKeyword": "$draft" } }, "0"]]));
    assert_eq!(left[0][1]["ids"], json!([]));
}

#[test]
#[ignore = "needs dev/stalwart.sh up"]
fn an_invitation_is_answered_for_calendars() {
    let _turn = my_turn();
    let (alice, bob) = (sign_in("alice"), sign_in("bob"));
    let own = |b: &JmapBackend| b.accounts().iter().find(|a| a.personal).unwrap().clone();
    let (alices, bobs) = (own(&alice), own(&bob));
    let (hers, his) = (Person::start_empty("alice", &alices.id), Person::start_empty("bob", &bobs.id));
    let ics = "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nPRODID:x\r\nMETHOD:REQUEST\r\nBEGIN:VEVENT\r\nUID:walk@example.net\r\nDTSTAMP:20260101T000000Z\r\nSEQUENCE:0\r\nDTSTART;TZID=Europe/Berlin:29990105T100000\r\nSUMMARY:Spaziergang\r\nORGANIZER;CN=Alice:mailto:alice@example.org\r\nATTENDEE;PARTSTAT=NEEDS-ACTION;RSVP=TRUE:mailto:bob@example.org\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n";
    // Without a name or a disposition, as Google sends it.
    jmap("bob", json!([["Email/set", { "accountId": his.remote, "create": { "m": {
        "mailboxIds": { &his.inbox: true }, "subject": "Invitation: Spaziergang", "messageId": ["walk@mail.example.org"], "from": [{ "email": "alice@example.org" }], "to": [{ "email": "bob@example.org" }],
        "bodyStructure": { "type": "multipart/alternative", "subParts": [{ "type": "text/plain", "partId": "1" }, { "type": "text/calendar", "partId": "2" }] },
        "bodyValues": { "1": { "value": "Come along" }, "2": { "value": ics } },
    } } }, "0"]]));
    let engine = Engine::in_memory().unwrap();
    let b = engine.add_account(&SERVER, "bob@example.org", &bobs).unwrap();
    sync_all(&engine, b, &bob);
    let row = inbox(&engine, Some(b), Section::New).remove(0);
    let look = || {
        engine.load_conversation(b, &row.thread, &bob).unwrap();
        engine.invitations(b, &engine.conversation(b, &row.thread).unwrap()).unwrap()
    };
    let invitation = look().remove(0).unwrap();
    assert!(invitation.can_answer && invitation.event.title == "Spaziergang");
    let id = engine.conversation(b, &row.thread).unwrap()[0].id.clone();
    engine.answer_invitation(b, &row.thread, &id, Answer::Yes, "Accepted: Spaziergang", "Bob comes.").unwrap();
    engine.send_waiting(b, &bob).unwrap();
    assert_eq!(engine.drafts().unwrap(), []);

    // What arrives has the method in its type, for calendars.
    let start = Instant::now();
    let answer = loop {
        let got = jmap("alice", json!([
            ["Email/query", { "accountId": hers.remote, "filter": { "subject": "Accepted" } }, "0"],
            ["Email/get", { "accountId": hers.remote, "#ids": { "resultOf": "0", "name": "Email/query", "path": "/ids" }, "properties": ["bodyStructure", "inReplyTo"],
                "bodyProperties": ["type", "header:Content-Type", "partId", "subParts"] }, "1"],
        ]));
        if let Some(answer) = got[1][1]["list"].as_array().and_then(|l| l.first()) {
            break answer.clone();
        }
        assert!(start.elapsed() < Duration::from_secs(20), "{got}");
        std::thread::sleep(Duration::from_millis(200));
    };
    let parts = answer["bodyStructure"]["subParts"].as_array().unwrap();
    assert_eq!((answer["bodyStructure"]["type"].as_str(), parts.len()), (Some("multipart/alternative"), 2), "{answer}");
    let kind = parts[1]["header:Content-Type"].as_str().unwrap().replace(['\r', '\n', ' ', '"'], "").to_lowercase();
    assert!(kind.starts_with("text/calendar") && kind.contains("method=reply") && kind.contains("charset=utf-8"), "{kind}");
    assert_eq!(answer["inReplyTo"], json!(["walk@mail.example.org"]));

    // Once a cancellation is seen, which is a conversation of its own here, there is nothing left to answer.
    jmap("bob", json!([["Email/set", { "accountId": his.remote, "create": { "m": {
        "mailboxIds": { &his.inbox: true }, "subject": "Cancelled: Spaziergang", "from": [{ "email": "alice@example.org" }], "to": [{ "email": "bob@example.org" }],
        "bodyStructure": { "type": "text/calendar", "partId": "1" }, "bodyValues": { "1": { "value": ics.replace("REQUEST", "CANCEL") } },
    } } }, "0"]]));
    sync_all(&engine, b, &bob);
    assert!(look()[0].as_ref().unwrap().can_answer);
    let off = inbox(&engine, Some(b), Section::New).into_iter().find(|r| r.subject.starts_with("Cancelled")).unwrap();
    assert_ne!(off.thread, row.thread);
    engine.load_conversation(b, &off.thread, &bob).unwrap();
    let after = look().remove(0).unwrap();
    assert_eq!((after.outdated, after.can_answer, after.answer), (true, false, Some(Answer::Yes)));
}
