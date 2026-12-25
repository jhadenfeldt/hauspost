//! Against a real server. Start it with `dev/stalwart.sh up`, then run
//! `cargo test -- --include-ignored`. Deletes all mail of the test accounts.

use hauspost_core::*;
use serde_json::{Value, json};

const SERVER: &str = "http://127.0.0.1:8080";

fn jmap(user: &str, calls: Value) -> Value {
    use base64::Engine as _;
    let pair = format!("{user}@example.org:hauspost-{user}-pw");
    let answer: Value = ureq::post(format!("{SERVER}/jmap"))
        .header("Authorization", format!("Basic {}", base64::engine::general_purpose::STANDARD.encode(pair)))
        .send_json(json!({ "using": ["urn:ietf:params:jmap:core", "urn:ietf:params:jmap:mail"], "methodCalls": calls }))
        .unwrap().body_mut().read_json().unwrap();
    answer["methodResponses"].clone()
}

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
}

fn sign_in(user: &str) -> JmapBackend {
    let session = discover("", Some(SERVER)).unwrap();
    let username = format!("{user}@example.org");
    JmapBackend::connect(&session, &Credentials::Basic { username, password: format!("hauspost-{user}-pw") }).unwrap()
}

fn sync_all(engine: &Engine, account: i64, server: &JmapBackend) {
    while engine.sync(account, server).unwrap() {}
}

fn subjects(engine: &Engine, account: Option<i64>, section: Section) -> Vec<String> {
    engine.inbox(account, section, 0, 1000).unwrap().into_iter().map(|r| r.subject).collect()
}

#[test]
#[ignore = "needs dev/stalwart.sh up"]
fn unified_inbox_across_two_logins_and_a_shared_mailbox() {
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
    let a = engine.add_account(SERVER, "alice", &own).unwrap();
    let t = engine.add_account(SERVER, "alice", &team).unwrap();
    let b = engine.add_account(SERVER, "bob", &bobs).unwrap();
    for (id, server) in [(a, &alice), (t, &alice), (b, &bob)] {
        sync_all(&engine, id, server);
    }
    assert_eq!(subjects(&engine, None, Section::New), ["three", "two", "one"]);
    let row = &engine.inbox(Some(a), Section::New, 0, 1).unwrap()[0];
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
        engine.inbox(Some(a), Section::New, 0, 9).unwrap().into_iter().find(|r| r.subject == s).unwrap().thread
    };
    let (one, four) = (thread("one"), thread("four"));
    engine.mark_seen(a, &one, true).unwrap();
    let undo = engine.archive(a, &four).unwrap(); // Stalwart has no Archive at first
    sync_all(&engine, a, &alice);

    let phone = Engine::in_memory().unwrap();
    let p = phone.add_account(SERVER, "alice", &own).unwrap();
    sync_all(&phone, p, &alice);
    assert!(subjects(&phone, None, Section::New).is_empty());
    assert_eq!(subjects(&phone, None, Section::Seen), ["one"]);
    assert!(alice.mailboxes(&own.id).unwrap().iter().any(|m| m.role.as_deref() == Some("archive")));

    engine.undo(&undo).unwrap();
    sync_all(&engine, a, &alice);
    sync_all(&phone, p, &alice);
    assert_eq!(subjects(&phone, None, Section::New), ["four"]);

    // The same in the shared mailbox.
    let three = engine.inbox(Some(t), Section::New, 0, 1).unwrap()[0].thread.clone();
    engine.delete(t, &three).unwrap();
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
    let id = engine.add_account(SERVER, "carol", &account).unwrap();
    assert!(engine.sync(id, &carol).unwrap());
    assert_eq!(engine.new_count(None).unwrap(), 100);
    sync_all(&engine, id, &carol);
    assert_eq!(engine.new_count(None).unwrap(), 250);
}

#[test]
#[ignore = "needs dev/stalwart.sh up"]
fn a_wrong_password_is_reported_as_such() {
    let session = discover("", Some(SERVER)).unwrap();
    let wrong = Credentials::Basic { username: "alice@example.org".into(), password: "wrong".into() };
    assert!(matches!(JmapBackend::connect(&session, &wrong), Err(Error::AuthFailed)));
}
