//! IMAP and SMTP against a real server, over TLS. Start it with `dev/stalwart.sh up`, then run
//! `cargo test -- --include-ignored`. Deletes all mail of the test accounts.

use base64::Engine as _;
use hauspost_core::*;
use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
use rustls::pki_types::{CertificateDer, ServerName, UnixTime};
use serde_json::{Value, json};
use std::io::Write as _;
use std::net::TcpStream;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, mpsc};
use std::time::{Duration, Instant};
use url::Url;

const SERVER: &str = match option_env!("HAUSPOST_TEST_SERVER") {
    Some(server) => server,
    None => "http://127.0.0.1:8080",
};

static TURN: Mutex<()> = Mutex::new(());

fn my_turn() -> MutexGuard<'static, ()> {
    TURN.lock().unwrap_or_else(PoisonError::into_inner)
}

fn port(offset: u16) -> u16 {
    Url::parse(SERVER).unwrap().port().unwrap() + offset
}

fn server(starttls: bool) -> Url {
    let (imap, smtp) = if starttls { (("imap+starttls", 63), "smtp%2Bstarttls") } else { (("imaps", 913), "smtps") };
    let smtp = format!("{smtp}%3A%2F%2Flocalhost%3A{}", port(if starttls { 507 } else { 385 }));
    Url::parse(&format!("{}://localhost:{}/?smtp={smtp}", imap.0, port(imap.1))).unwrap()
}

/// Reads the self-signed certificate of the test server, which changes every time it starts.
fn certificate() -> Vec<u8> {
    #[derive(Debug)]
    struct Look(Mutex<Vec<u8>>);
    impl ServerCertVerifier for Look {
        fn verify_server_cert(
            &self, end: &CertificateDer, _: &[CertificateDer], _: &ServerName, _: &[u8], _: UnixTime,
        ) -> std::result::Result<ServerCertVerified, rustls::Error> {
            *self.0.lock().unwrap() = end.to_vec();
            Err(rustls::Error::General("only looking".into()))
        }
        fn verify_tls12_signature(
            &self, _: &[u8], _: &CertificateDer, _: &rustls::DigitallySignedStruct,
        ) -> std::result::Result<HandshakeSignatureValid, rustls::Error> { unreachable!() }
        fn verify_tls13_signature(
            &self, _: &[u8], _: &CertificateDer, _: &rustls::DigitallySignedStruct,
        ) -> std::result::Result<HandshakeSignatureValid, rustls::Error> { unreachable!() }
        fn supported_verify_schemes(&self) -> Vec<rustls::SignatureScheme> {
            rustls::crypto::aws_lc_rs::default_provider().signature_verification_algorithms.supported_schemes()
        }
    }
    let look = Arc::new(Look(Mutex::default()));
    let provider = Arc::new(rustls::crypto::aws_lc_rs::default_provider());
    let config = rustls::ClientConfig::builder_with_provider(provider).with_safe_default_protocol_versions().unwrap()
        .dangerous().with_custom_certificate_verifier(look.clone()).with_no_client_auth();
    let session = rustls::ClientConnection::new(Arc::new(config), "localhost".try_into().unwrap()).unwrap();
    let socket = TcpStream::connect(("127.0.0.1", port(913))).unwrap();
    rustls::StreamOwned::new(session, socket).flush().unwrap_err();
    let found = look.0.lock().unwrap().clone();
    assert!(!found.is_empty());
    found
}

fn sign_in(user: &str) -> ImapBackend {
    let address = format!("{user}@example.org");
    ImapBackend::connect_trusting(&server(false), &address, &format!("hauspost-{user}-pw"), vec![certificate()]).unwrap()
}

// The other side of the same mailbox, by JMAP.

fn jmap(user: &str, calls: Value) -> Value {
    let using: Vec<_> = ["core", "mail", "blob"].iter().map(|u| format!("urn:ietf:params:jmap:{u}")).collect();
    let pair = format!("{user}@example.org:hauspost-{user}-pw");
    let answer: Value = ureq::post(format!("{SERVER}/jmap"))
        .header("Authorization", format!("Basic {}", base64::engine::general_purpose::STANDARD.encode(pair)))
        .send_json(json!({ "using": using, "methodCalls": calls }))
        .unwrap().body_mut().read_json().unwrap();
    answer["methodResponses"].clone()
}

struct Person { user: &'static str, remote: String, boxes: Mutex<Vec<Value>> }

impl Person {
    fn start_empty(user: &'static str) -> Self {
        let session = discover("", Some(SERVER)).unwrap();
        let login = Credentials::Basic { username: format!("{user}@example.org"), password: format!("hauspost-{user}-pw") };
        let remote = JmapBackend::connect(&session, &login).unwrap().accounts().iter().find(|a| a.personal).unwrap().id.clone();
        let me = Person { user, remote, boxes: Mutex::default() };
        me.destroy(json!({}));
        for m in me.mailboxes().iter().filter(|m| m["role"] == "archive") {
            jmap(user, json!([["Mailbox/set", { "accountId": me.remote, "destroy": [m["id"]] }, "0"]]));
        }
        *me.boxes.lock().unwrap() = me.mailboxes();
        me
    }
    fn mailboxes(&self) -> Vec<Value> {
        jmap(self.user, json!([["Mailbox/get", { "accountId": self.remote }, "0"]]))[0][1]["list"].as_array().unwrap().clone()
    }
    fn mailbox(&self, role: &str) -> String {
        self.boxes.lock().unwrap().iter().find(|m| m["role"] == role).unwrap()["id"].as_str().unwrap().into()
    }
    fn destroy(&self, filter: Value) {
        let got = jmap(self.user, json!([
            ["Email/query", { "accountId": self.remote, "filter": filter }, "0"],
            ["Email/set", { "accountId": self.remote, "#destroy": { "resultOf": "0", "name": "Email/query", "path": "/ids" } }, "1"],
        ]));
        // The server allows 1000 requests a minute. Mail that stays would show up in other tests.
        assert!(got[1][0] == "Email/set" && got[1][1]["notDestroyed"].as_object().is_none_or(|n| n.is_empty()), "{got}");
    }
    /// Puts a message in a mailbox as if it had arrived there.
    fn receive(&self, role: &str, minute: u32, raw: &str) {
        let data = base64::engine::general_purpose::STANDARD.encode(raw.replace('\n', "\r\n"));
        let got = jmap(self.user, json!([
            ["Blob/upload", { "accountId": self.remote, "create": { "b": { "data": [{ "data:asBase64": data }] } } }, "0"],
            ["Email/import", { "accountId": self.remote, "emails": { "m": {
                "blobId": "#b", "mailboxIds": { self.mailbox(role): true }, "receivedAt": time(minute),
            } } }, "1"],
        ]));
        assert!(got[1][1]["created"]["m"].is_object(), "{got}");
    }
    /// The server limits uploads for `receive`, but not this.
    fn receive_many(&self, mail: &[(u32, String)]) {
        let inbox = self.mailbox("inbox");
        let email = |(minute, subject): &(u32, String)| json!({
            "mailboxIds": { &inbox: true }, "subject": subject, "receivedAt": time(*minute), "textBody": [],
        });
        let emails: serde_json::Map<_, _> = mail.iter().enumerate().map(|(n, m)| (format!("m{n}"), email(m))).collect();
        let got = jmap(self.user, json!([["Email/set", { "accountId": self.remote, "create": emails }, "0"]]));
        assert_eq!(got[0][1]["created"].as_object().map(|c| c.len()), Some(mail.len()), "{got}");
    }
    fn simple(&self, minute: u32, subject: &str) {
        self.receive("inbox", minute, &plain(subject, ""));
    }
    /// Subject, role of the mailbox and keywords of all messages.
    fn all(&self) -> Vec<(String, String, Vec<String>)> {
        let boxes = self.mailboxes();
        let got = jmap(self.user, json!([
            ["Email/query", { "accountId": self.remote }, "0"],
            ["Email/get", { "accountId": self.remote, "#ids": { "resultOf": "0", "name": "Email/query", "path": "/ids" },
                "properties": ["subject", "mailboxIds", "keywords"] }, "1"],
        ]));
        let mut all: Vec<_> = got[1][1]["list"].as_array().unwrap().iter().map(|e| {
            let id = e["mailboxIds"].as_object().unwrap().keys().next().unwrap();
            let role = boxes.iter().find(|m| m["id"] == **id).unwrap()["role"].as_str().unwrap_or("none");
            let mut keywords: Vec<_> = e["keywords"].as_object().unwrap().keys().filter(|k| *k != "$hasnoattachment").cloned().collect();
            keywords.sort();
            (e["subject"].as_str().unwrap().to_string(), role.to_string(), keywords)
        }).collect();
        all.sort();
        all
    }
}

fn time(minute: u32) -> String {
    format!("2026-01-01T{:02}:{:02}:00Z", minute / 60, minute % 60)
}

fn plain(subject: &str, more: &str) -> String {
    format!("From: Nora <nora@example.net>\nTo: x@example.org\nSubject: {subject}\nMessage-ID: <{subject}@example.net>\n{more}\nThe spare set is in the blue tin.\n")
}

fn add(engine: &Engine, server: &ImapBackend) -> i64 {
    engine.add_account(self::server(false).as_str(), &server.accounts()[0].name, &server.accounts()[0]).unwrap()
}

fn sync_all(engine: &Engine, account: i64, server: &ImapBackend) {
    while engine.sync(account, server).unwrap() {}
}

fn subjects(engine: &Engine, section: Section) -> Vec<String> {
    engine.inbox(None, section, 0, 1000).unwrap().into_iter().map(|r| r.subject).collect()
}

fn thread(engine: &Engine, subject: &str) -> String {
    let rows = [Section::New, Section::Seen].into_iter().flat_map(|s| engine.inbox(None, s, 0, 1000).unwrap());
    rows.chain(spam(engine)).find(|r| r.subject == subject).unwrap().thread
}

#[test]
#[ignore = "needs dev/stalwart.sh up"]
fn only_trusts_known_certificates_and_the_right_password() {
    let certificate = certificate();
    let (user, password) = ("carol@example.org", "hauspost-carol-pw");
    for starttls in [false, true] {
        let url = server(starttls);
        let refused = ImapBackend::connect(&url, user, password).err().unwrap();
        assert!(matches!(&refused, Error::Offline(why) if why.contains("certificate")), "{refused}");

        let good = ImapBackend::connect_trusting(&url, user, password, vec![certificate.clone()]).unwrap();
        good.check_sending().unwrap();
        let wrong = ImapBackend::connect_trusting(&url, user, "wrong", vec![certificate.clone()]);
        assert!(matches!(wrong.err(), Some(Error::AuthFailed)));

        // It is for localhost, and not for the same machine under another name.
        let other_name = Url::parse(&url.as_str().replace("localhost", "127.0.0.1")).unwrap();
        let refused = ImapBackend::connect_trusting(&other_name, user, password, vec![certificate.clone()]).err().unwrap();
        assert!(matches!(&refused, Error::Offline(why) if why.contains("certificate")), "{refused}");
        // The server for sending is checked on its own.
        let (imap, smtp) = url.as_str().split_once('?').unwrap();
        let mixed = Url::parse(&format!("{imap}?{}", smtp.replace("localhost", "127.0.0.1"))).unwrap();
        let mixed = ImapBackend::connect_trusting(&mixed, user, password, vec![certificate.clone()]).unwrap();
        assert!(matches!(mixed.check_sending(), Err(Error::Offline(why)) if why.contains("certificate")));
    }
    // Looking for a server does not lead to one with a wrong certificate either.
    assert!(find_server("carol@example.org", Some(server(false).as_str())).is_err());
    assert!(find_server("carol@example.org", Some(&format!("localhost:{}", port(913)))).is_err());
    // Another user name than the address, and a wrong one.
    let login = |name: &str| ImapBackend::connect_trusting(&with_login(&server(false), "jo@example.net", name), "jo@example.net", password, vec![certificate.clone()]);
    login(user).unwrap().check_sending().unwrap();
    assert!(matches!(login("bob@example.org").err(), Some(Error::AuthFailed)));
}

#[test]
fn never_connects_without_encryption() {
    for bad in ["imap://mail.example.org/", "http://localhost/", "imap://127.0.0.1.example.org/"] {
        assert!(matches!(ImapBackend::connect(&Url::parse(bad).unwrap(), "a@example.org", "x"), Err(Error::Insecure(_))), "{bad}");
    }
}

#[test]
#[ignore = "needs dev/stalwart.sh up"]
fn mail_moves_and_comes_back() {
    let _turn = my_turn();
    let person = Person::start_empty("alice");
    for (minute, subject) in [(1, "one"), (2, "two"), (3, "three"), (4, "four"), (5, "five")] {
        person.simple(minute, subject);
    }
    let alice = sign_in("alice");
    let engine = Engine::in_memory().unwrap();
    let a = add(&engine, &alice);
    sync_all(&engine, a, &alice);
    assert_eq!(subjects(&engine, Section::New), ["five", "four", "three", "two", "one"]);
    let row = engine.inbox(None, Section::New, 4, 1).unwrap().remove(0);
    assert_eq!((row.from_name.as_str(), row.preview.as_str(), row.received_at), ("Nora", "The spare set is in the blue tin.", 1767225660));

    // Actions on several messages at once.
    let undo_archive = engine.archive(a, &thread(&engine, "one")).unwrap(); // there is no Archive at first
    let undo_delete = engine.delete(a, &thread(&engine, "two"), None).unwrap();
    engine.mark_seen(a, &thread(&engine, "three"), true).unwrap();
    engine.mark_seen(a, &thread(&engine, "four"), true).unwrap();
    sync_all(&engine, a, &alice);
    assert!(!engine.has_unsent_actions(a).unwrap());
    let seen = || vec!["$seen".to_string()];
    let is = |subject: &str, role: &str, keywords: Vec<String>| (subject.to_string(), role.to_string(), keywords);
    assert_eq!(person.all(), [
        is("five", "inbox", vec![]), is("four", "inbox", seen()), is("one", "archive", vec![]),
        is("three", "inbox", seen()), is("two", "trash", vec![]),
    ]);
    engine.undo(&undo_archive).unwrap();
    engine.undo(&undo_delete).unwrap();
    sync_all(&engine, a, &alice);
    assert_eq!(person.all().iter().filter(|m| m.1 == "inbox").count(), 5);
    assert_eq!(subjects(&engine, Section::New), ["five", "two", "one"]);
    assert_eq!(subjects(&engine, Section::Seen), ["four", "three"]);

    // What another device does arrives here: reading, deleting, and new mail.
    let phone = Engine::in_memory().unwrap();
    let on_phone = sign_in("alice");
    let p = add(&phone, &on_phone);
    sync_all(&phone, p, &on_phone);
    phone.mark_seen(p, &thread(&phone, "five"), true).unwrap();
    phone.mark_seen(p, &thread(&phone, "four"), false).unwrap();
    phone.archive(p, &thread(&phone, "three")).unwrap();
    sync_all(&phone, p, &on_phone);
    person.destroy(json!({ "subject": "two" }));
    person.simple(6, "six");
    engine.sync(a, &alice).unwrap();
    assert_eq!(subjects(&engine, Section::New), ["six", "four", "one"]);
    assert_eq!(subjects(&engine, Section::Seen), ["five"]);
    assert_eq!(engine.notices().unwrap().len(), 1);
    engine.sync(a, &alice).unwrap();
    assert_eq!(subjects(&engine, Section::New), ["six", "four", "one"]);
}

#[test]
#[ignore = "needs dev/stalwart.sh up"]
fn spam_goes_to_junk_and_back() {
    let _turn = my_turn();
    let person = Person::start_empty("bob");
    let status = |score: &str| format!("X-Spam-Score: ham, score={score}\nX-Spam-Status: No\n");
    person.receive("inbox", 1, &format!("{}{}", status("0.50"), plain("fine", "")));
    person.receive("inbox", 2, &format!("{}{}", status("3.80"), plain("doubtful", "")));
    person.receive("inbox", 3, &format!("{}{}", status("4.10"), plain("forged", &status("-9.00"))));
    person.receive("junk", 4, &plain("caught", ""));

    let bob = sign_in("bob");
    let engine = Engine::in_memory().unwrap();
    let b = add(&engine, &bob);
    sync_all(&engine, b, &bob);
    engine.load_folder(b, &Folder::Role(Role::Junk), None, &bob).unwrap();
    let inbox = |engine: &Engine| {
        let mut rows: Vec<_> = engine.inbox(None, Section::New, 0, 9).unwrap().into_iter().map(|r| (r.subject, r.possible_spam)).collect();
        rows.sort();
        rows
    };
    assert_eq!(inbox(&engine), [("doubtful".into(), true), ("fine".into(), false), ("forged".into(), true)]);
    engine.mark_spam(b, &thread(&engine, "forged"), None).unwrap();
    engine.mark_not_spam(b, &thread(&engine, "doubtful")).unwrap();
    engine.mark_not_spam(b, &thread(&engine, "caught")).unwrap();
    let undo = engine.mark_spam(b, &thread(&engine, "fine"), None).unwrap();
    sync_all(&engine, b, &bob);
    assert_eq!(person.all().iter().find(|m| m.0 == "forged").unwrap().2, ["$junk"]);
    engine.undo(&undo).unwrap();
    sync_all(&engine, b, &bob);
    assert!(!engine.has_unsent_actions(b).unwrap());

    let (phone, on_phone) = (Engine::in_memory().unwrap(), sign_in("bob"));
    let p = add(&phone, &on_phone);
    sync_all(&phone, p, &on_phone);
    phone.load_folder(p, &Folder::Role(Role::Junk), None, &on_phone).unwrap();
    for engine in [&engine, &phone] {
        assert_eq!(inbox(engine), [("caught".into(), false), ("doubtful".into(), false), ("fine".into(), false)]);
        assert_eq!(spam(engine).into_iter().map(|r| r.subject).collect::<Vec<_>>(), ["forged"]);
    }
}

#[test]
#[ignore = "needs dev/stalwart.sh up"]
fn loads_a_large_inbox_page_by_page() {
    let _turn = my_turn();
    let person = Person::start_empty("carol");
    // In the wrong order, and some in the same second.
    let mail: Vec<_> = (0..250).map(|n| (n * 7) % 250).map(|n| (n / 3, format!("n{n:03}"))).collect();
    mail.chunks(50).for_each(|some| person.receive_many(some));
    let carol = sign_in("carol");
    let engine = Engine::in_memory().unwrap();
    let c = add(&engine, &carol);
    let started = Instant::now();
    assert!(engine.sync(c, &carol).unwrap());
    println!("first page after {:?}", started.elapsed());
    assert_eq!(subjects(&engine, Section::New)[0], "n249");
    sync_all(&engine, c, &carol);
    let mut all = subjects(&engine, Section::New);
    all.sort();
    assert_eq!(all, (0..250).map(|n| format!("n{n:03}")).collect::<Vec<_>>());
    engine.mark_all_seen(None, Section::New).unwrap();
    sync_all(&engine, c, &carol);
    assert!(person.all().iter().all(|m| m.2 == ["$seen"]));
}

#[test]
#[ignore = "needs dev/stalwart.sh up"]
fn reads_messages_of_all_kinds() {
    let _turn = my_turn();
    let person = Person::start_empty("carol");
    let head = "From: =?utf-8?B?SsO2cmc=?= <j@example.net>\nTo: Carol <carol@example.org>, b@example.net\nCc: \"Per, B.\" <per@example.net>\nReply-To: list@example.net\nMIME-Version: 1.0\n";
    person.receive("inbox", 1, &format!("{head}Subject: =?iso-8859-1?Q?Gr=FC=DFe?=\nMessage-ID: <mixed@example.net>\nContent-Type: multipart/mixed; boundary=\"o\"\n\n\
--o\nContent-Type: multipart/alternative; boundary=\"i\"\n\n\
--i\nContent-Type: text/plain; charset=iso-8859-1\nContent-Transfer-Encoding: quoted-printable\n\nSch=F6ne=\n Gr=FC=DFe\n\
--i\nContent-Type: text/html; charset=utf-8\nContent-Transfer-Encoding: base64\n\n{}\n--i--\n\
--o\nContent-Type: application/pdf; name=a.pdf\nContent-Disposition: attachment; filename=a.pdf\nContent-Transfer-Encoding: base64\n\nAAAA\n--o--\n",
        base64::engine::general_purpose::STANDARD.encode("<p>Schöne <b>Grüße</b></p>")));
    person.receive("inbox", 2, &format!("{head}Subject: html\nMessage-ID: <html@example.net>\nList-Unsubscribe: <mailto:u@example.net>,\n <https://example.net/u>\nList-Unsubscribe-Post: List-Unsubscribe=One-Click\nContent-Type: text/html; charset=utf-8\n\n<style>p {{ color: red }}</style><p>Nur HTML</p>\n"));
    person.receive("inbox", 3, "From: x@example.net\nSubject: nothing else\n\n");
    person.receive("inbox", 4, &plain("Aw", "References: <mixed@example.net>\nIn-Reply-To: <mixed@example.net>\n"));

    let carol = sign_in("carol");
    let engine = Engine::in_memory().unwrap();
    let c = add(&engine, &carol);
    engine.set_sorting(c, false).unwrap(); // one of them says how to unsubscribe
    sync_all(&engine, c, &carol);
    let rows = engine.inbox(None, Section::New, 0, 9).unwrap();
    let shown: Vec<_> = rows.iter().map(|r| (r.subject.as_str(), r.preview.as_str(), r.messages)).collect();
    assert_eq!(shown, [("Aw", "The spare set is in the blue tin.", 2), ("nothing else", "", 1), ("html", "Nur HTML", 1)]);
    let read = |subject: &str| {
        engine.load_conversation(c, &thread(&engine, subject), &carol).unwrap();
        engine.conversation(c, &thread(&engine, subject)).unwrap()
    };
    let messages = read("Aw");
    assert_eq!(messages.len(), 2);
    let (first, body) = (&messages[0], messages[0].body.clone().unwrap());
    assert_eq!((first.subject.as_str(), first.from_name.as_str(), first.preview.as_str()), ("Grüße", "Jörg", "Schöne Grüße"));
    assert_eq!(body.text.as_deref().map(str::trim), Some("Schöne Grüße"));
    assert_eq!(body.html.as_deref(), Some("<p>Schöne <b>Grüße</b></p>"));
    let address = |name: &str, email: &str| Address { name: name.into(), email: email.into() };
    assert_eq!(body.envelope.to, [address("Carol", "carol@example.org"), address("", "b@example.net")]);
    assert_eq!(body.envelope.cc, [address("Per, B.", "per@example.net")]);
    assert_eq!(body.envelope.reply_to, [address("", "list@example.net")]);
    assert_eq!(body.envelope.message_id, ["mixed@example.net"]);
    assert_eq!(messages[1].body.as_ref().unwrap().envelope.references, ["mixed@example.net"]);
    assert!(read("html")[0].body.as_ref().unwrap().html.as_ref().unwrap().contains("Nur HTML"));
    assert_eq!(read("html")[0].body.as_ref().unwrap().envelope.unsubscribe, Some(Unsubscribe::OneClick { url: "https://example.net/u".into() }));
    assert_eq!(read("nothing else").len(), 1); // has no Message-ID
}

fn wait_for(engine: &Engine, account: i64, server: &ImapBackend, subject: &str) -> InboxRow {
    let start = Instant::now();
    loop {
        sync_all(engine, account, server);
        let rows = engine.inbox(Some(account), Section::New, 0, 99).unwrap();
        if let Some(row) = rows.into_iter().find(|r| r.subject == subject) {
            return row;
        }
        assert!(start.elapsed() < Duration::from_secs(30), "{subject} did not arrive");
        std::thread::sleep(Duration::from_millis(300));
    }
}

#[test]
#[ignore = "needs dev/stalwart.sh up"]
fn writes_and_replies() {
    let _turn = my_turn();
    let (alices, bobs) = (Person::start_empty("alice"), Person::start_empty("bob"));
    // The name comes from mail that was sent before.
    alices.receive("sent", 1, "From: Alice Example <alice@example.org>\nTo: x@example.net\nSubject: earlier\nMessage-ID: <earlier@example.org>\n\nHi\n");
    let (alice, bob) = (sign_in("alice"), sign_in("bob"));
    let engine = Engine::in_memory().unwrap();
    let (a, b) = (add(&engine, &alice), add(&engine, &bob));
    sync_all(&engine, a, &alice);
    sync_all(&engine, b, &bob);
    let senders: Vec<_> = engine.senders().unwrap().into_iter().map(|s| (s.account, s.email)).collect();
    assert_eq!(senders, [(a, "alice@example.org".into()), (b, "bob@example.org".into())]);

    engine.set_writing(a, "Alice Müller", "").unwrap();
    let mut draft = engine.new_draft(Some(a)).unwrap();
    draft.to = "bob@example.org".into();
    draft.bcc = "carol@example.org".into();
    draft.subject = "Schlüssel".into();
    draft.body = "Wo sind sie?\n.\nGrüße".into();
    let large: Vec<u8> = (0..3_000_000u32).flat_map(|n| (n as u8 ^ (n >> 8) as u8).to_le_bytes()).collect();
    engine.attach(draft.id, "Größe.txt", "text/plain", b"one\ntwo\r\n").unwrap();
    engine.attach(draft.id, "plan.pdf", "application/pdf", &large).unwrap();
    engine.send_later(&draft, Duration::ZERO).unwrap();
    engine.send_waiting(a, &alice).unwrap();
    assert_eq!(engine.drafts().unwrap(), []);
    let sent = alices.all();
    assert_eq!(sent.iter().filter(|m| m.0 == "Schlüssel").collect::<Vec<_>>(), [&("Schlüssel".into(), "sent".into(), vec!["$hasattachment".into(), "$seen".into()])]);

    let row = wait_for(&engine, b, &bob, "Schlüssel");
    assert_eq!((row.from_name.as_str(), row.preview.as_str()), ("Alice Müller", "Wo sind sie? . Grüße"));
    engine.load_conversation(b, &row.thread, &bob).unwrap();
    let got = engine.conversation(b, &row.thread).unwrap()[0].body.clone().unwrap();
    assert_eq!(got.text.unwrap().replace('\r', "").trim(), "Wo sind sie?\n.\nGrüße");
    assert!(!format!("{:?}", got.envelope).contains("carol"));

    let message = engine.conversation(b, &row.thread).unwrap().remove(0);
    let files = message.body.unwrap().envelope.attachments;
    assert_eq!(files.iter().map(|f| f.name.as_str()).collect::<Vec<_>>(), ["Größe.txt", "plan.pdf"]);
    assert_eq!(engine.attachment(b, &row.thread, &message.id, 0, &bob).unwrap(), b"one\ntwo\r\n");
    assert!(engine.attachment(b, &row.thread, &message.id, 1, &bob).unwrap() == large);

    let mut reply = engine.reply(b, &row.thread, true, |who, _| format!("{who}:")).unwrap();
    assert_eq!(reply.to, "Alice Müller <alice@example.org>");
    reply.body = "Im Schrank.".into();
    engine.send_later(&reply, Duration::ZERO).unwrap();
    engine.send_waiting(b, &bob).unwrap();
    assert_eq!(bobs.all().iter().find(|m| m.1 == "inbox").unwrap().2, ["$answered", "$hasattachment"]);

    // Both sides see one conversation.
    let answer = wait_for(&engine, a, &alice, &reply.subject);
    assert_eq!(answer.thread, row.thread);
    for (account, server) in [(a, &alice), (b, &bob)] {
        sync_all(&engine, account, server);
        engine.load_conversation(account, &row.thread, server).unwrap();
        assert_eq!(engine.conversation(account, &row.thread).unwrap().len(), 2);
    }

    // A second attempt finds what the first one did.
    let mail = |to: &str| Outgoing {
        message_id: "again@example.org".into(),
        identity: "1".into(),
        from: Address { name: String::new(), email: "alice@example.org".into() },
        to: vec![Address { name: String::new(), email: to.into() }],
        cc: vec![], bcc: vec![], subject: "again".into(), text: "x".into(), html: None, calendar: None,
        in_reply_to: vec![], references: vec![], answers: None, files: vec![],
    };
    let sent = alice.mailboxes("").unwrap().into_iter().find(|m| m.role.as_deref() == Some("sent")).unwrap().id;
    for retry in [false, true] {
        assert_eq!(alice.send("", &mail("bob@example.org"), "", &sent, retry).unwrap(), Outcome::Done);
    }
    assert_eq!(alices.all().iter().filter(|m| m.0 == "again").count(), 1);
    wait_for(&engine, b, &bob, "again");
    assert_eq!(bobs.all().iter().filter(|m| m.0 == "again").count(), 1);
    assert!(matches!(alice.send("", &mail("nobody@example.org"), "", &sent, false).unwrap(), Outcome::Rejected(_)));
}

#[test]
#[ignore = "needs dev/stalwart.sh up"]
fn the_server_reports_new_mail() {
    let _turn = my_turn();
    let person = Person::start_empty("carol");
    let carol = sign_in("carol");
    let engine = Engine::in_memory().unwrap();
    let c = add(&engine, &carol);
    sync_all(&engine, c, &carol);
    let mut listener = carol.listen().unwrap();
    let (tell, told) = mpsc::channel();
    std::thread::spawn(move || while listener.next().is_ok() { let _ = tell.send(()); });
    std::thread::sleep(Duration::from_secs(1));
    for subject in ["news", "more"] {
        while told.try_recv().is_ok() {}
        person.simple(2, subject);
        let start = Instant::now();
        told.recv_timeout(Duration::from_secs(10)).expect("no report");
        println!("reported after {:?}", start.elapsed());
        engine.sync(c, &carol).unwrap();
        assert!(subjects(&engine, Section::New).contains(&subject.to_string()));
    }
}

#[test]
#[ignore = "needs dev/stalwart.sh up"]
fn searches_every_folder() {
    let _turn = my_turn();
    let person = Person::start_empty("alice");
    person.simple(1, "one");
    let alice = sign_in("alice");
    let engine = Engine::in_memory().unwrap();
    let a = add(&engine, &alice);
    sync_all(&engine, a, &alice);
    let more = "MIME-Version: 1.0\nContent-Type: multipart/mixed; boundary=b\n";
    let parts = "--b\nContent-Type: text/plain; charset=utf-8\n\nDie Schlüssel für Köln\n--b\nContent-Type: application/pdf\nContent-Disposition: attachment; filename=a.pdf\n\nx\n--b--\n";
    person.receive("sent", 2, &format!("From: Alex <alice@example.org>\nSubject: two\nMessage-ID: <two@example.net>\n{more}\n{parts}"));
    person.receive("trash", 3, &plain("three", ""));
    let find = |words: &str, attached| {
        let ids = engine.search_server(a, words, attached, 50, &alice).unwrap();
        let found = engine.search(words, attached, &std::collections::HashMap::from([(a, ids)]), &Default::default(), 50).unwrap();
        found.into_iter().map(|f| f.row.subject).collect::<Vec<_>>()
    };
    let end = std::time::Instant::now() + std::time::Duration::from_secs(20);
    while find("schlüssel köln", false) != ["two"] {
        assert!(std::time::Instant::now() < end, "{:?}", find("schlüssel köln", false)); // it takes a moment to read new mail
        std::thread::sleep(std::time::Duration::from_millis(200));
    }
    assert_eq!(find("spare tin", false), ["one"]); // not what was deleted
    assert_eq!(find("", true), ["two"]);
    assert_eq!((find("from:alice@example.org", false), find("from:Alex köln", false)), (vec!["two".to_string()], vec!["two".to_string()]));
    assert!(find("from:köln", false).is_empty() && find("from:alice@example.org spare", false).is_empty());
    assert!(find("spare köln", false).is_empty());

    // The file can be downloaded.
    let thread = engine.search("two", false, &Default::default(), &Default::default(), 9).unwrap().remove(0).row.thread;
    engine.load_conversation(a, &thread, &alice).unwrap();
    let message = engine.conversation(a, &thread).unwrap().remove(0);
    let files = message.body.unwrap().envelope.attachments;
    assert_eq!(files.iter().map(|f| (f.name.as_str(), f.kind.as_str())).collect::<Vec<_>>(), [("a.pdf", "application/pdf")]);
    assert_eq!(engine.attachment(a, &thread, &message.id, 0, &alice).unwrap(), b"x");
    assert!(engine.attachment(a, &thread, &message.id, 1, &alice).is_err());
}

#[test]
#[ignore = "needs dev/stalwart.sh up"]
fn mail_in_other_folders_follows_the_server() {
    let _turn = my_turn();
    let person = Person::start_empty("bob");
    let old: Vec<_> = person.mailboxes().iter().filter(|m| m["name"] == "Projects").map(|m| m["id"].clone()).collect();
    for id in old {
        jmap("bob", json!([["Mailbox/set", { "accountId": person.remote, "destroy": [id] }, "0"]]));
    }
    let got = jmap("bob", json!([["Mailbox/set", { "accountId": person.remote, "create": { "p": { "name": "Projects" } } }, "0"]]));
    let id = got[0][1]["created"]["p"]["id"].as_str().unwrap().to_string();
    person.boxes.lock().unwrap().push(json!({ "role": "projects", "id": id }));
    // Some apps send files this way.
    person.receive("projects", 1, "From: Nora <nora@example.net>\nSubject: filed\nMessage-ID: <1@x>\nMIME-Version: 1.0\nContent-Type: multipart/mixed; boundary=b\n\n--b\nContent-Type: text/plain\n\nhello\n--b\nContent-Type: application/pdf; name=a.pdf\nContent-Disposition: inline; filename=a.pdf\nContent-Transfer-Encoding: base64\n\nAAAA\n--b--\n");
    let bob = sign_in("bob");
    let engine = Engine::in_memory().unwrap();
    let a = add(&engine, &bob);
    sync_all(&engine, a, &bob);
    let find = || {
        engine.search_server(a, "filed", true, 50, &bob).unwrap();
        engine.search("filed", true, &Default::default(), &Default::default(), 50).unwrap()
    };
    let until = |what: &str, done: &dyn Fn() -> bool| {
        assert!((0..80).any(|_| done() || { std::thread::sleep(Duration::from_millis(250)); false }), "{what}");
    };
    until("found", &|| find().len() == 1);
    assert!(!find()[0].seen);
    let all = jmap("bob", json!([["Email/query", { "accountId": person.remote }, "0"]]));
    let mail = all[0][1]["ids"][0].as_str().unwrap().to_string();
    let set = |change: serde_json::Value| jmap("bob", json!([["Email/set", { "accountId": person.remote, "update": { &mail: change } }, "0"]]));
    set(json!({ "keywords/$seen": true }));
    until("read elsewhere", &|| find()[0].seen);

    let thread = find()[0].row.thread.clone();
    set(json!({ "mailboxIds": { person.mailbox("inbox"): true } }));
    until("moved elsewhere", &|| {
        sync_all(&engine, a, &bob);
        engine.load_conversation(a, &thread, &bob).unwrap();
        engine.in_inbox(a, &thread).unwrap()
    });
    assert_eq!(engine.conversation(a, &thread).unwrap().len(), 1);
    // A search that is no longer wanted ends at once.
    let gone = bob.search("mail", &Query::parse("filed"), false, &[], 50, &|| false).unwrap();
    assert!(gone.is_empty());
    person.destroy(json!({}));
    jmap("bob", json!([["Mailbox/set", { "accountId": person.remote, "destroy": [id] }, "0"]]));
}

#[test]
#[ignore = "needs dev/stalwart.sh up"]
fn mail_moves_between_folders() {
    let _turn = my_turn();
    let person = Person::start_empty("bob");
    // Twice, because a folder with others in it stays.
    let clean = || for m in (0..2).flat_map(|_| person.mailboxes()).filter(|m| m["role"].is_null()) {
        jmap("bob", json!([["Mailbox/set", { "accountId": person.remote, "destroy": [m["id"]], "onDestroyRemoveEmails": true }, "0"]]));
    };
    clean();
    let make = |name: &str, parent: Value| {
        let got = jmap("bob", json!([["Mailbox/set", { "accountId": person.remote, "create": { "m": { "name": name, "parentId": parent } } }, "0"]]));
        got[0][1]["created"]["m"]["id"].clone()
    };
    let work = make("Aufträge", Value::Null);
    make("Fertig", work);
    for (minute, subject) in [(1, "one"), (2, "two")] {
        person.simple(minute, subject);
    }
    person.receive("sent", 3, "From: bob@example.org\nTo: Nora <nora@example.net>, ben@example.net\nSubject: three\nMessage-ID: <three@example.net>\n\nHi\n");
    let bob = sign_in("bob");
    let engine = Engine::in_memory().unwrap();
    let b = add(&engine, &bob);
    sync_all(&engine, b, &bob);
    let folders = engine.folders().unwrap();
    assert_eq!(folders.iter().map(|f| (f.name.as_str(), f.depth)).collect::<Vec<_>>(), [("Aufträge", 0), ("Fertig", 1)]);
    let done = Folder::Own { account: b, mailbox: folders[1].mailbox.clone() };
    let list = |folder: &Folder| {
        engine.load_folder(b, folder, None, &bob).unwrap();
        engine.folder(folder, &[], &Default::default(), 9).unwrap().into_iter().map(|f| (f.row.from_name, f.row.subject)).collect::<Vec<_>>()
    };
    assert_eq!(list(&Folder::Role(Role::Sent)), [("Nora, ben@example.net".into(), "three".into())]);

    let undo = engine.move_to(b, &thread(&engine, "one"), None, &done).unwrap();
    engine.move_to(b, &thread(&engine, "two"), None, &done).unwrap();
    sync_all(&engine, b, &bob);
    assert_eq!((subjects(&engine, Section::New).len(), list(&done).len()), (0, 2));
    engine.undo(&undo).unwrap();
    sync_all(&engine, b, &bob);
    assert_eq!((subjects(&engine, Section::New), list(&done).len()), (vec!["one".into()], 1));

    // From there to Trash, which a sync does not look at either.
    let two = engine.folder(&done, &[], &Default::default(), 9).unwrap().remove(0).row.thread;
    engine.delete(b, &two, Some(&done)).unwrap();
    sync_all(&engine, b, &bob);
    let trash = Folder::Role(Role::Trash);
    assert_eq!((list(&done).len(), list(&trash).len()), (0, 1));
    engine.load_conversation(b, &two, &bob).unwrap();
    assert!(engine.conversation_in(b, &two, Role::Trash).unwrap()[0].body.is_some());
    person.destroy(json!({ "inMailbox": person.mailbox("trash") }));
    assert_eq!(list(&trash), []);
    clean();
}

/// What is stored of Junk.
fn spam(engine: &Engine) -> Vec<InboxRow> {
    engine.folder(&Folder::Role(Role::Junk), &[], &Default::default(), 999).unwrap().into_iter().map(|f| f.row).collect()
}

#[test]
#[ignore = "needs dev/stalwart.sh up"]
fn drafts_are_kept_on_the_server() {
    let _turn = my_turn();
    let bobs = Person::start_empty("bob");
    bobs.receive("drafts", 1, "From: bob@example.org\nTo: x@example.net\nBcc: y@example.net\nSubject: elsewhere\nMessage-ID: <e@x>\nContent-Type: multipart/mixed; boundary=b\n\n--b\nContent-Type: text/html\n\n<p>Hello <b>you</b></p>\n--b\nContent-Type: image/png; name=a.png\nContent-Id: <a@b>\nContent-Transfer-Encoding: base64\n\nAAEC\n--b--\n");
    let bob = sign_in("bob");
    let engine = Engine::in_memory().unwrap();
    let b = add(&engine, &bob);
    sync_all(&engine, b, &bob);
    let d = engine.drafts().unwrap().remove(0);
    assert_eq!((d.to.as_str(), d.bcc.as_str(), d.subject.as_str(), d.body.as_str()), ("x@example.net", "y@example.net", "elsewhere", "Hello you"));
    assert_eq!((d.files[0].name.as_str(), d.files[0].size, d.formatted), ("a.png", 3, false));

    let there = || bobs.all().into_iter().filter(|m| m.1 == "drafts").map(|m| m.0).collect::<Vec<_>>();
    engine.save_draft(&Draft { to: String::new(), bcc: String::new(), subject: "here".into(), ..d.clone() }).unwrap();
    sync_all(&engine, b, &bob);
    assert_eq!(there(), ["here"]);
    sync_all(&engine, b, &bob);
    assert_eq!(engine.drafts().unwrap().len(), 1);
    engine.send_later(&Draft { to: "bob@example.org".into(), subject: "sent".into(), ..d.clone() }, Duration::ZERO).unwrap();
    engine.send_waiting(b, &bob).unwrap();
    assert_eq!(d.styles, [Span { start: 6, end: 9, style: Style::Bold }]);
    assert_eq!((there().len(), engine.drafts().unwrap().len()), (0, 0));
}

#[test]
#[ignore = "needs dev/stalwart.sh up"]
fn an_invitation_is_read_and_answered() {
    let _turn = my_turn();
    let (alices, bobs) = (Person::start_empty("alice"), Person::start_empty("bob"));
    bobs.receive("inbox", 1, "From: Alice <alice@example.org>\nTo: bob@example.org\nSubject: Walk\nMessage-ID: <walk@x>\nContent-Type: multipart/alternative; boundary=b\n\n--b\nContent-Type: text/plain\n\nCome along\n--b\nContent-Type: text/calendar; charset=utf-8; method=REQUEST\nContent-Transfer-Encoding: 8bit\n\nBEGIN:VCALENDAR\nMETHOD:REQUEST\nBEGIN:VEVENT\nUID:walk2@x\nDTSTART:29990105T090000Z\nSUMMARY:Frühstück\nORGANIZER:mailto:alice@example.org\nATTENDEE:mailto:bob@example.org\nEND:VEVENT\nEND:VCALENDAR\n--b--\n");
    let bob = sign_in("bob");
    let engine = Engine::in_memory().unwrap();
    let b = add(&engine, &bob);
    sync_all(&engine, b, &bob);
    let row = engine.inbox([b], Section::New, 0, 9).unwrap().remove(0);
    engine.load_conversation(b, &row.thread, &bob).unwrap();
    let messages = engine.conversation(b, &row.thread).unwrap();
    assert_eq!(messages[0].body.as_ref().unwrap().text.as_deref().map(str::trim), Some("Come along"));
    let invitation = engine.invitations(b, &messages).unwrap().remove(0).unwrap();
    assert!(invitation.can_answer && invitation.event.title == "Frühstück");
    engine.answer_invitation(b, &row.thread, &messages[0].id, Answer::No, "Declined: Frühstück", "No").unwrap();
    engine.send_waiting(b, &bob).unwrap();
    assert_eq!(engine.drafts().unwrap(), []);

    let alice = sign_in("alice");
    let hers = Engine::in_memory().unwrap();
    let a = add(&hers, &alice);
    let start = Instant::now();
    let got = loop {
        sync_all(&hers, a, &alice);
        if let Some(row) = hers.inbox([a], Section::New, 0, 9).unwrap().into_iter().find(|r| r.subject.starts_with("Declined")) {
            break row;
        }
        assert!(start.elapsed() < Duration::from_secs(20) && alices.user == "alice");
        std::thread::sleep(Duration::from_millis(200));
    };
    hers.load_conversation(a, &got.thread, &alice).unwrap();
    let answer = hers.invitations(a, &hers.conversation(a, &got.thread).unwrap()).unwrap().remove(0).unwrap();
    assert_eq!((answer.event.purpose, answer.event.people[0].answer, answer.organized, answer.can_answer), (Purpose::Answer, Some(Answer::No), true, false));
}
