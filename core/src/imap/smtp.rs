//! Sends mail by SMTP.

use super::{Trust, wire};
use crate::backend::{Outcome, Outgoing};
use crate::log::{note, went};
use crate::oauth::{self, Proof};
use crate::text::Address;
use crate::{Error, Result};
use lettre::message::header::{ContentTransferEncoding, ContentType};
use lettre::message::{Attachment, Body, Mailbox, MultiPart, SinglePart};
use lettre::transport::smtp::authentication::{Credentials, Mechanism};
use lettre::transport::smtp::client::{Certificate, CertificateStore, SmtpConnection, TlsParameters};
use lettre::transport::smtp::extension::ClientId;
use lettre::transport::smtp;
use lettre::{Message, address};
use std::time::{Duration, SystemTime};
use url::Url;

const CONNECT: Duration = Duration::from_secs(10);
const ANSWER: Duration = Duration::from_secs(60);
/// The server may look through the files before it answers. Giving up early would send the message twice.
const ANSWER_TO_FILES: Duration = Duration::from_secs(600);

fn offline(e: impl std::fmt::Display) -> Error {
    Error::Offline(e.to_string())
}

/// Connects without signing in. The schemes are `smtps`, `smtp+starttls`, and `smtp` for a
/// server on this same machine.
pub fn open(url: &Url, trust: &Trust) -> Result<SmtpConnection> {
    let opened = connect(url, trust);
    note!("smtp: connect {} {} {:?}: {}", url.scheme(), url.host_str().unwrap_or_default(), url.port(), went(&opened));
    opened
}

fn connect(url: &Url, trust: &Trust) -> Result<SmtpConnection> {
    let (host, local) = wire::host(url)?;
    let wrapped = url.scheme() == "smtps";
    let upgrade = url.scheme() == "smtp+starttls";
    if !wrapped && !upgrade && !(url.scheme() == "smtp" && local) {
        return Err(Error::Insecure(url.to_string()));
    }
    let mut tls = TlsParameters::builder(host.into()).certificate_store(CertificateStore::WebpkiRoots);
    for certificate in &trust.0 {
        tls = tls.add_root_certificate(Certificate::from_der(certificate.clone()).map_err(offline)?);
    }
    let tls = tls.build().map_err(offline)?;
    let address = (host, url.port().unwrap_or(if wrapped { 465 } else { 587 }));
    // Without `hostname`, this says 127.0.0.1 and nothing about the phone.
    let hello = ClientId::default();
    let mut connection = SmtpConnection::connect(address, Some(CONNECT), &hello, wrapped.then_some(&tls), None).map_err(offline)?;
    if upgrade {
        connection.starttls(&tls, &hello).map_err(offline)?;
    }
    connection.set_timeout(Some(ANSWER)).map_err(offline)?;
    Ok(connection)
}

pub fn sign_in(url: &Url, username: &str, proof: &Proof, trust: &Trust) -> Result<SmtpConnection> {
    let mut connection = open(url, trust)?;
    let answer = match proof {
        Proof::Password(password) => connection.auth(&[Mechanism::Plain, Mechanism::Login], &Credentials::new(username.into(), (*password).into())),
        Proof::Token(token) => connection.command(format!("AUTH XOAUTH2 {}\r\n", oauth::xoauth2(username, token))).and_then(|answer| {
            // It says why it refuses, and only then that it does.
            if answer.has_code(334) { connection.command("\r\n") } else { Ok(answer) }
        }),
    };
    note!("smtp: sign in: {}", answer.as_ref().map_or_else(ToString::to_string, |_| "ok".into()));
    match answer {
        Ok(_) => Ok(connection),
        Err(e) if e.is_permanent() => Err(Error::AuthFailed),
        Err(e) if e.is_client() => Err(Error::Protocol(e.to_string())),
        Err(e) => Err(offline(e)),
    }
}

pub fn send(mut connection: SmtpConnection, message: &Message) -> Result<Outcome> {
    let data = message.formatted();
    if data.len() > 1_000_000 {
        connection.set_timeout(Some(ANSWER_TO_FILES)).map_err(offline)?;
    }
    let sent = connection.send(message.envelope(), &data);
    note!("smtp: send: {}", sent.as_ref().map_or_else(ToString::to_string, |_| "ok".into()));
    match sent {
        Ok(_) => {
            let _ = connection.quit(); // it is on its way, whatever the server says to this
            Ok(Outcome::Done)
        }
        Err(e) if e.is_permanent() && is_about_login(&e) => Err(Error::AuthFailed),
        Err(e) if e.is_permanent() || e.is_client() => Ok(Outcome::Rejected(e.to_string())),
        Err(e) if e.is_transient() => Ok(Outcome::Later),
        Err(e) => Err(offline(e)),
    }
}

fn is_about_login(e: &smtp::Error) -> bool {
    e.status().is_some_and(|code| matches!(code.to_string().as_str(), "530" | "534" | "535"))
}

/// Writes the message. The copy in Sent keeps the Bcc line, which nobody else must see.
pub fn message(mail: &Outgoing, date: SystemTime, keep_bcc: bool) -> std::result::Result<Message, String> {
    let mailbox = |a: &Address| -> std::result::Result<Mailbox, String> {
        let email: address::Address = a.email.parse().map_err(|e| format!("{}: {e}", a.email))?;
        Ok(Mailbox::new((!a.name.is_empty()).then(|| a.name.clone()), email))
    };
    let ids = |ids: &[String]| ids.iter().map(|id| format!("<{id}>")).collect::<Vec<_>>().join(" ");
    let mut m = Message::builder()
        .date(date)
        .message_id(Some(ids(std::slice::from_ref(&mail.message_id))))
        .from(mailbox(&mail.from)?)
        .subject(mail.subject.clone());
    for a in &mail.to {
        m = m.to(mailbox(a)?);
    }
    for a in &mail.cc {
        m = m.cc(mailbox(a)?);
    }
    for a in &mail.bcc {
        m = m.bcc(mailbox(a)?);
    }
    if !mail.in_reply_to.is_empty() {
        m = m.in_reply_to(ids(&mail.in_reply_to));
    }
    if !mail.references.is_empty() {
        m = m.references(ids(&mail.references));
    }
    if keep_bcc {
        m = m.keep_bcc();
    }
    if mail.to.is_empty() && mail.cc.is_empty() && mail.bcc.is_empty() {
        // A draft can be without recipients, but then the library wants to be told who gets it.
        let own = mailbox(&mail.from)?.email;
        m = m.envelope(address::Envelope::new(Some(own.clone()), vec![own]).map_err(|e| e.to_string())?);
    }
    let both = (mail.html.is_some() || mail.calendar.is_some()).then(|| {
        let mut forms = MultiPart::alternative().singlepart(SinglePart::plain(mail.text.clone()));
        if let Some(html) = &mail.html {
            forms = forms.singlepart(SinglePart::html(html.clone()));
        }
        if let Some(calendar) = &mail.calendar {
            // Some calendars only look at the method in the type.
            let kind = ContentType::parse("text/calendar; method=REPLY; charset=utf-8").expect("it is one");
            forms = forms.singlepart(SinglePart::builder().header(kind).body(calendar.clone()));
        }
        forms
    });
    let mut parts = match (both, mail.files.is_empty()) {
        (Some(both), true) => return m.multipart(both).map_err(|e| e.to_string()),
        (None, true) => return m.header(ContentType::TEXT_PLAIN).body(mail.text.clone()).map_err(|e| e.to_string()),
        (Some(both), false) => MultiPart::mixed().multipart(both),
        (None, false) => MultiPart::mixed().singlepart(SinglePart::plain(mail.text.clone())),
    };
    for file in &mail.files {
        let kind = ContentType::parse(&file.kind).map_err(|e| e.to_string())?;
        // In any other encoding a text file could arrive with other line ends.
        let data = Body::new_with_encoding(file.data.clone(), ContentTransferEncoding::Base64).map_err(|_| "a file could not be encoded")?;
        parts = parts.singlepart(Attachment::new(file.name.clone()).body(data, kind));
    }
    m.multipart(parts).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::backend::OutgoingFile;

    #[test]
    fn writes_messages() {
        let a = |name: &str, email: &str| Address { name: name.into(), email: email.into() };
        let mail = Outgoing {
            message_id: "1@example.org".into(),
            identity: String::new(),
            from: a("Jörg", "joerg@example.org"),
            to: vec![a("", "nora@example.net"), a("Per, B.", "per@example.net")],
            cc: vec![],
            bcc: vec![a("", "secret@example.net")],
            subject: "Grüße".into(),
            text: "Hallo\n.\nJörg".into(),
            html: None,
            calendar: None,
            files: vec![],
            in_reply_to: vec!["0@example.net".into()],
            references: (0..30).map(|n| format!("{n}-a-rather-long-message-id@mail.example.net")).collect(),
            answers: None,
        };
        let sent = message(&mail, SystemTime::now(), false).unwrap();
        assert_eq!(sent.envelope().to().len(), 3);
        let raw = sent.formatted();
        let raw = String::from_utf8(raw).unwrap();
        assert!(!raw.contains("secret") && raw.is_ascii(), "{raw}");
        assert!(raw.lines().all(|l| l.len() < 200), "{raw}");
        let read = mail_parser::MessageParser::default().parse(&raw).unwrap();
        assert_eq!((read.message_id(), read.subject()), (Some("1@example.org"), Some("Grüße")));
        assert_eq!(read.references().unwrap().iter().collect::<Vec<_>>(), mail.references);
        assert_eq!(read.in_reply_to().unwrap().first(), Some("0@example.net"));

        let file = |name: &str, kind: &str, data: &[u8]| OutgoingFile { name: name.into(), kind: kind.into(), data: data.into() };
        let long = format!("{}.pdf", "Übersicht \"Haus\" ".repeat(6));
        let files = vec![file("notes.txt", "text/plain", b"one\ntwo\r\n.\n"), file(&long, "application/pdf", &[0, 255, 10, 13])];
        let raw = message(&Outgoing { files: files.clone(), ..mail.clone() }, SystemTime::now(), false).unwrap().formatted();
        assert!(raw.is_ascii());
        let read = mail_parser::MessageParser::default().parse(&raw).unwrap();
        assert_eq!(read.body_text(0).unwrap().trim_end(), "Hallo\r\n.\r\nJörg");
        assert_eq!(raw.windows(8).filter(|w| w == b"Content-").count(), 3 * 2 + 2 + 1, "{}", String::from_utf8_lossy(&raw));
        let names: Vec<_> = read.attachments().map(|a| a.attachment_name().unwrap().to_string()).collect();
        assert_eq!(names, files.iter().map(|f| f.name.clone()).collect::<Vec<_>>());
        let joined = String::from_utf8_lossy(&raw).replace("\r\n", "");
        assert!(files.iter().all(|f| joined.contains(&base64::Engine::encode(&base64::prelude::BASE64_STANDARD, &f.data))));
        let html = format!("<b>Grüße</b>{}", " lang".repeat(400));
        for files in [files.clone(), vec![]] {
            let raw = message(&Outgoing { files: files.clone(), html: Some(html.clone()), ..mail.clone() }, SystemTime::now(), false).unwrap().formatted();
            assert!(raw.is_ascii() && raw.split(|b| *b == b'\n').all(|l| l.len() < 1000));
            let read = mail_parser::MessageParser::default().parse(&raw).unwrap();
            assert_eq!((read.body_html(0).unwrap().trim_end(), read.attachments().count()), (html.as_str(), files.len()));
            assert_eq!(read.text_bodies().count(), 1);
            assert!(read.body_text(0).unwrap().starts_with("Hallo"));
        }
        let raw = message(&Outgoing { calendar: Some("BEGIN:VCALENDAR\r\nSUMMARY:Größe\r\n".into()), ..mail.clone() }, SystemTime::now(), false).unwrap().formatted();
        let read_back = mail_parser::MessageParser::default().parse(&raw).unwrap();
        let part = read_back.parts().last().unwrap();
        let mut calendar = String::new();
        assert!(part.text_into(&mut calendar));
        assert_eq!(calendar.trim_end(), "BEGIN:VCALENDAR\r\nSUMMARY:Größe");
        assert_eq!(part.content_type().unwrap().attribute("method"), Some("REPLY"));
        assert_eq!(read.to().unwrap().mailboxes().nth(1).unwrap().name(), Some("Per, B."));
        assert_eq!(read.body_text(0).unwrap().replace('\r', ""), "Hallo\n.\nJörg");
        assert!(String::from_utf8(message(&mail, SystemTime::now(), true).unwrap().formatted()).unwrap().contains("secret"));
        assert!(message(&Outgoing { to: vec![a("", "nonsense")], ..mail }, SystemTime::now(), false).is_err());
    }
}
