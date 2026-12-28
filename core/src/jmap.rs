use crate::unsubscribe;
use crate::backend::*;
use crate::category::{Hints, categorize};
use crate::log::{note, went};
use crate::text::{Address, Query};
use crate::{Error, Result};
use base64::Engine as _;
use serde_json::{Map, Value, json};
use std::io::{BufRead, BufReader, Read};
use std::time::{Duration, Instant};
use url::{Host, Url};

const CORE: &str = "urn:ietf:params:jmap:core";
const MAIL: &str = "urn:ietf:params:jmap:mail";
const SUBMISSION: &str = "urn:ietf:params:jmap:submission";
const MAX_BODY: u64 = 50 * 1024 * 1024;
const SPAM_STATUS: &str = "header:X-Spam-Status:asText:all";
const SPAM_SCORE: &str = "header:X-Spam-Score:asText:all";
// JMAP allows `asText` for headers it does not know and for List-Id, but not for these two.
const LIST_UNSUBSCRIBE: &str = "header:List-Unsubscribe:asRaw";
const UNSUBSCRIBE_POST: &str = "header:List-Unsubscribe-Post:asRaw";
const LIST_POST: &str = "header:List-Post:asRaw";
const LIST_ID: &str = "header:List-Id:asText";
const PRECEDENCE: &str = "header:Precedence:asText";
const AUTO_SUBMITTED: &str = "header:Auto-Submitted:asText";
const FEEDBACK_ID: &str = "header:Feedback-ID:asText";
const EMAIL_PROPERTIES: [&str; 18] = [
    "id", "threadId", "mailboxIds", "keywords", "from", "to", "subject", "preview", "receivedAt", "hasAttachment",
    SPAM_STATUS, SPAM_SCORE, LIST_UNSUBSCRIBE, LIST_POST, LIST_ID, PRECEDENCE, AUTO_SUBMITTED, FEEDBACK_ID,
];

pub enum Credentials {
    Basic { username: String, password: String },
    Bearer(String),
}

impl Credentials {
    fn header(&self) -> String {
        match self {
            Credentials::Basic { username, password } => {
                let pair = base64::engine::general_purpose::STANDARD.encode(format!("{username}:{password}"));
                format!("Basic {pair}")
            }
            Credentials::Bearer(token) => format!("Bearer {token}"),
        }
    }
}

fn agent() -> ureq::Agent {
    ureq::Agent::config_builder()
        .http_status_as_error(false)
        .max_redirects(0) // followed by hand in `discover`, never with credentials
        .max_redirects_will_error(false)
        .timeout_connect(Some(Duration::from_secs(10)))
        .timeout_global(Some(Duration::from_secs(60)))
        .user_agent("Hauspost")
        .build()
        .into()
}

/// HTTPS everywhere, except to a server on this same machine (for development).
fn require_secure(url: &Url) -> Result<()> {
    let loopback = match url.host() {
        Some(Host::Ipv4(ip)) => ip.is_loopback(),
        Some(Host::Ipv6(ip)) => ip.is_loopback(),
        Some(Host::Domain(name)) => name == "localhost",
        None => false,
    };
    match url.scheme() {
        "https" => Ok(()),
        "http" if loopback => Ok(()),
        _ => Err(Error::Insecure(url.to_string())),
    }
}

fn offline(e: ureq::Error) -> Error {
    Error::Offline(e.to_string())
}

fn protocol(e: impl std::fmt::Display) -> Error {
    Error::Protocol(e.to_string())
}

/// Finds the JMAP session address. Sends no credentials, so the app can show the
/// server to the user before asking for a password.
///
/// `server` is what the user typed when finding it by email address did not work.
pub fn discover(address: &str, server: Option<&str>) -> Result<Url> {
    let candidates = match server.map(str::trim).filter(|s| !s.is_empty()) {
        Some(s) if s.contains("://") => vec![s.to_string()],
        Some(s) => vec![format!("https://{s}")],
        None => {
            let domain = address.trim().rsplit_once('@').map(|(_, d)| d).filter(|d| !d.is_empty());
            let domain = domain.ok_or_else(|| Error::ServerNotFound(address.to_string()))?;
            vec![format!("https://{domain}"), format!("https://mail.{domain}")]
        }
    };
    let agent = agent();
    let mut failure = None;
    for candidate in &candidates {
        let found = probe(&agent, candidate);
        note!("jmap: look at {candidate}: {}", if matches!(found, Ok(None)) { "nothing".into() } else { went(&found) });
        match found {
            Ok(Some(url)) => return Ok(url),
            Ok(None) => {}
            Err(e) => failure = Some(e),
        }
    }
    match failure {
        // Being told "insecure" is useful. A failed connection to a guessed name is not.
        Some(e @ Error::Insecure(_)) => Err(e),
        Some(e) if server.is_some() => Err(e),
        _ => Err(Error::ServerNotFound(address.to_string())),
    }
}

fn probe(agent: &ureq::Agent, base: &str) -> Result<Option<Url>> {
    let mut url = Url::parse(base).map_err(protocol)?;
    if url.path() == "/" {
        url.set_path("/.well-known/jmap");
    }
    for _ in 0..5 {
        require_secure(&url)?;
        let mut response = agent.get(url.as_str()).call().map_err(offline)?;
        let status = response.status().as_u16();
        if (300..400).contains(&status) {
            let location = response.headers().get("location").and_then(|l| l.to_str().ok());
            url = url.join(location.unwrap_or_default()).map_err(protocol)?;
            continue;
        }
        let found = match status {
            401 => true,
            // An ordinary web site may answer 200 to any address, so look inside.
            200 => response.body_mut().read_json::<Value>().is_ok_and(|v| v["capabilities"][CORE].is_object()),
            _ => false,
        };
        return Ok(found.then_some(url));
    }
    Ok(None)
}

pub struct JmapBackend {
    agent: ureq::Agent,
    api: Url,
    /// Where files are, with places to fill in.
    download: String,
    session: Url,
    /// Where the server reports changes. `None` when it does not.
    events: Option<Url>,
    authorization: String,
    accounts: Vec<RemoteAccount>,
    /// Accounts that can send.
    senders: Vec<String>,
    max_calls: usize,
    max_get: usize,
    upload: String,
    max_upload: u64,
}

impl JmapBackend {
    /// Puts a file on the server, for a message that is about to be written, and returns its id.
    fn upload(&self, account: &str, file: &OutgoingFile) -> Result<String> {
        let account: String = url::form_urlencoded::byte_serialize(account.as_bytes()).collect();
        let url = self.session.join(&self.upload.replace("{accountId}", &account.replace('+', "%20"))).map_err(protocol)?;
        require_secure(&url)?;
        let start = Instant::now();
        let request = self.agent.post(url.as_str()).header("Authorization", &self.authorization).header("Content-Type", &file.kind);
        let request = request.config().timeout_global(Some(Duration::from_secs(900))).build();
        let answer = request.send(&file.data[..]).map_err(offline).and_then(|mut response| {
            let status = response.status().as_u16();
            check(if status == 201 { 200 } else { status })?;
            response.body_mut().with_config().limit(MAX_BODY).read_json::<Value>().map_err(offline)
        });
        note!("jmap: upload a file of {} bytes: {} ({} ms)", file.data.len(), went(&answer), start.elapsed().as_millis());
        answer?["blobId"].as_str().map(Into::into).ok_or_else(|| protocol("the server did not keep the file"))
    }

    /// The message as an object for the server, once its files are there.
    fn compose(&self, account: &str, mail: &Outgoing, drafts: &str) -> Result<Value> {
        let mut text = json!({ "type": "text/plain", "partId": "1" });
        let mut values = json!({ "1": { "value": mail.text } });
        let mut forms = vec![text.clone()];
        if let Some(html) = &mail.html {
            forms.push(json!({ "type": "text/html", "partId": "2" }));
            values["2"] = json!({ "value": html });
        }
        if let Some(calendar) = &mail.calendar {
            // Some calendars only look at the method in the type, which can only be written for an upload.
            let file = OutgoingFile { name: String::new(), kind: "text/calendar".into(), data: calendar.clone().into_bytes() };
            forms.push(json!({ "header:Content-Type": " text/calendar; method=REPLY; charset=utf-8", "blobId": self.upload(account, &file)? }));
        }
        if forms.len() > 1 {
            text = json!({ "type": "multipart/alternative", "subParts": forms });
        }
        let content = if mail.files.is_empty() { text } else {
            let mut parts = vec![text];
            for file in &mail.files {
                let blob = self.upload(account, file)?;
                parts.push(json!({ "type": file.kind, "name": file.name, "blobId": blob, "disposition": "attachment" }));
            }
            json!({ "type": "multipart/mixed", "subParts": parts })
        };
        let list = |a: &[Address]| -> Value {
            a.iter().map(|a| json!({ "name": (!a.name.is_empty()).then_some(&a.name), "email": a.email })).collect()
        };
        let mut email = json!({
            "mailboxIds": { drafts: true }, "keywords": { "$draft": true, "$seen": true },
            "messageId": [mail.message_id], "from": list(std::slice::from_ref(&mail.from)), "subject": mail.subject,
            "bodyStructure": content, "bodyValues": values,
        });
        for (name, to) in [("to", &mail.to), ("cc", &mail.cc), ("bcc", &mail.bcc)] {
            if !to.is_empty() {
                email[name] = list(to);
            }
        }
        for (name, ids) in [("inReplyTo", &mail.in_reply_to), ("references", &mail.references)] {
            if !ids.is_empty() {
                email[name] = json!(ids);
            }
        }
        Ok(email)
    }

    /// Why the server would not take this message.
    fn too_large(&self, mail: &Outgoing) -> Option<String> {
        let large = mail.files.iter().any(|f| f.data.len() as u64 > self.max_upload);
        large.then(|| format!("the server takes files up to {} MB", self.max_upload / 1_000_000))
    }

    /// Signs in at the address found by [`discover`].
    pub fn connect(session: &Url, credentials: &Credentials) -> Result<Self> {
        require_secure(session)?;
        let agent = agent();
        let authorization = credentials.header();
        let request = agent.get(session.as_str()).header("Authorization", &authorization);
        let body = request.call().map_err(offline).and_then(read);
        note!("jmap: sign in at {}: {}", session.host_str().unwrap_or_default(), went(&body));
        let body = body?;

        let accounts: Vec<_> = body["accounts"]
            .as_object()
            .into_iter()
            .flatten()
            .filter(|(_, a)| a["accountCapabilities"][MAIL].is_object())
            .map(|(id, a)| RemoteAccount {
                id: id.clone(),
                name: text(&a["name"]),
                personal: a["isPersonal"].as_bool().unwrap_or(true),
                read_only: a["isReadOnly"].as_bool().unwrap_or(false),
            })
            .collect();
        // Stalwart answers 200 with no accounts when a request is not signed in.
        if accounts.is_empty() {
            return Err(Error::AuthFailed);
        }
        let can_send = |(id, a): (&String, &Value)| a["accountCapabilities"][SUBMISSION].is_object().then(|| id.clone());
        let senders = body["accounts"].as_object().into_iter().flatten().filter_map(can_send).collect();
        // The address may be relative.
        let api = session.join(body["apiUrl"].as_str().unwrap_or_default()).map_err(protocol)?;
        require_secure(&api)?;
        let events = match body["eventSourceUrl"].as_str() {
            Some(template) => {
                let address = template.replace("{types}", "Email").replace("{closeafter}", "no");
                let address = address.replace("{ping}", &PING.as_secs().to_string());
                let url = session.join(&address).map_err(protocol)?;
                require_secure(&url)?;
                Some(url)
            }
            None => None,
        };
        let limit = |name: &str, most: usize| {
            body["capabilities"][CORE][name].as_u64().map_or(most, |n| (n as usize).clamp(1, most))
        };
        Ok(Self {
            max_calls: limit("maxCallsInRequest", 16),
            max_get: limit("maxObjectsInGet", 200),
            agent,
            api,
            download: text(&body["downloadUrl"]),
            upload: text(&body["uploadUrl"]),
            max_upload: body["capabilities"][CORE]["maxSizeUpload"].as_u64().unwrap_or(u64::MAX),
            session: session.clone(),
            events,
            authorization,
            accounts,
            senders,
        })
    }

    /// Runs the calls in order and returns one `(name, arguments)` for each.
    fn call(&self, calls: &[(&str, Value)]) -> Result<Vec<(String, Value)>> {
        self.call_using(&[CORE, MAIL], calls)
    }

    fn call_using(&self, using: &[&str], calls: &[(&str, Value)]) -> Result<Vec<(String, Value)>> {
        let calls: Vec<Value> = calls.iter().enumerate().map(|(i, (n, a))| json!([n, a, i.to_string()])).collect();
        let count = calls.len();
        let start = Instant::now();
        let body = json!({ "using": using, "methodCalls": calls });
        let request = self.agent.post(self.api.as_str()).header("Authorization", &self.authorization);
        let answer = request.send_json(&body).map_err(offline).and_then(read);
        note!("jmap: {}: {} ({} ms)", calls.iter().filter_map(|c| c[0].as_str()).collect::<Vec<_>>().join(", "), went(&answer), start.elapsed().as_millis());
        let mut answer = answer?;
        let mut responses = Vec::with_capacity(count);
        for r in answer["methodResponses"].as_array_mut().into_iter().flatten() {
            // Sending adds a second answer to one call, about the message it moved. Skip that.
            if r[0] == "error" {
                note!("jmap: call {} was refused: {}", r[2], r[1]["type"]);
            }
            if r[2].as_str() == Some(&responses.len().to_string()) {
                responses.push((text(&r[0]), r[1].take()));
            }
        }
        if responses.len() != count {
            return Err(Error::Protocol(format!("{} answers to {count} calls", responses.len())));
        }
        Ok(responses)
    }

    /// Looks among the newest messages of a mailbox.
    fn find_message(&self, account: &str, mailbox: &str, message_id: &str) -> Result<Option<String>> {
        let answers = self.call(&[
            ("Email/query", json!({
                "accountId": account, "filter": { "inMailbox": mailbox }, "limit": 100.min(self.max_get),
                "sort": [{ "property": "receivedAt", "isAscending": false }],
            })),
            ("Email/get", json!({
                "accountId": account, "properties": ["id", "messageId"],
                "#ids": { "resultOf": "0", "name": "Email/query", "path": "/ids" },
            })),
        ])?;
        if let Some((_, error)) = answers.iter().find(|(name, _)| name == "error") {
            return Err(method_error(error));
        }
        let mut found = answers[1].1["list"].as_array().into_iter().flatten();
        Ok(found.find(|e| strings(&e["messageId"]).any(|id| id == message_id)).map(|e| text(&e["id"])))
    }

    /// One call whose failure is an error.
    fn one(&self, name: &str, arguments: Value) -> Result<Value> {
        let (got, value) = self.call(&[(name, arguments)])?.remove(0);
        if got == "error" { Err(method_error(&value)) } else { Ok(value) }
    }
}

/// How often the server shows that a [`Listener`] is still connected.
const PING: Duration = Duration::from_secs(300);

struct Listener {
    lines: BufReader<ureq::BodyReader<'static>>,
}

impl Listen for Listener {
    fn next(&mut self) -> Result<()> {
        let mut is_change = false;
        let mut line = String::new();
        loop {
            line.clear();
            if self.lines.by_ref().take(MAX_BODY).read_line(&mut line).map_err(|e| Error::Offline(e.to_string()))? == 0 {
                return Err(Error::Offline("the server closed the connection".into()));
            }
            match line.trim_end() {
                "" if is_change => return Ok(()),
                "" => {}
                text => {
                    if let Some(event) = text.strip_prefix("event:") {
                        is_change = event.trim() == "state";
                    }
                }
            }
        }
    }
}

fn check(status: u16) -> Result<()> {
    match status {
        200 => Ok(()),
        401 | 403 => Err(Error::AuthFailed),
        408 | 429 | 500.. => Err(Error::Offline(format!("HTTP {status}"))),
        _ => Err(Error::Protocol(format!("HTTP {status}"))),
    }
}

fn read(mut response: ureq::http::Response<ureq::Body>) -> Result<Value> {
    check(response.status().as_u16())?;
    // A cut-off transfer and bad JSON look alike here. Either way, trying again is right.
    response.body_mut().with_config().limit(MAX_BODY).read_json().map_err(offline)
}

fn is_transient(kind: &str) -> bool {
    matches!(kind, "serverUnavailable" | "serverFail" | "serverPartialFail" | "rateLimit" | "limit")
}

fn method_error(value: &Value) -> Error {
    let kind = text(&value["type"]);
    let detail = format!("{kind} {}", text(&value["description"]));
    if is_transient(&kind) { Error::Offline(detail) } else { Error::Protocol(detail) }
}

fn text(value: &Value) -> String {
    value.as_str().unwrap_or_default().to_string()
}

fn addresses(value: &Value) -> Vec<Address> {
    let address = |a: &Value| Address { name: text(&a["name"]), email: text(&a["email"]) };
    value.as_array().into_iter().flatten().map(address).filter(|a| !a.email.is_empty()).collect()
}

/// What a `/set` call says about one object it was asked to create or change.
fn outcome(name: &str, got: &Value, refused: &str, id: &str) -> Outcome {
    let error = if name == "error" { got } else { &got[refused][id] };
    match error["type"].as_str() {
        None => Outcome::Done,
        Some(kind) if is_transient(kind) => Outcome::Later,
        Some(kind) => Outcome::Rejected(error["description"].as_str().filter(|d| !d.is_empty()).unwrap_or(kind).to_string()),
    }
}

fn strings(value: &Value) -> impl Iterator<Item = String> {
    value.as_array().into_iter().flatten().map(text)
}

fn parse_email(e: &Value) -> Result<Email> {
    let received: jiff::Timestamp = text(&e["receivedAt"]).parse().map_err(protocol)?;
    let from = &e["from"][0];
    Ok(Email {
        id: text(&e["id"]),
        thread: text(&e["threadId"]),
        mailboxes: e["mailboxIds"].as_object().into_iter().flatten().map(|(id, _)| id.clone()).collect(),
        from_name: text(&from["name"]),
        from_address: text(&from["email"]),
        to: addresses(&e["to"]).into_iter().take(MOST_TO).collect(),
        subject: text(&e["subject"]),
        preview: text(&e["preview"]),
        received_at: received.as_second(),
        seen: e["keywords"]["$seen"] == true,
        flagged: e["keywords"]["$flagged"] == true,
        has_attachment: e["hasAttachment"] == true,
        possible_spam: match (e["keywords"]["$junk"] == true, e["keywords"]["$notjunk"] == true) {
            (_, true) => false,
            (true, _) => true,
            // The first header is the one our server added. Any others came with the message.
            _ => possible_spam(e[SPAM_STATUS][0].as_str().unwrap_or_default(), e[SPAM_SCORE][0].as_str().unwrap_or_default()),
        },
        category: categorize(&Hints {
            from: from["email"].as_str().unwrap_or_default(),
            subject: e["subject"].as_str().unwrap_or_default(),
            list_unsubscribe: e[LIST_UNSUBSCRIBE].as_str(),
            list_id: e[LIST_ID].as_str(),
            list_post: e[LIST_POST].as_str(),
            precedence: e[PRECEDENCE].as_str(),
            auto_submitted: e[AUTO_SUBMITTED].as_str(),
            feedback_id: e[FEEDBACK_ID].as_str(),
        }),
    })
}

/// Reads what a spam filter wrote about a message that it did not move to Junk.
///
/// Stalwart writes `X-Spam-Status: No` and `X-Spam-Score: ham, score=3.20`, and calls a message
/// spam from 5 points. SpamAssassin writes `X-Spam-Status: No, score=3.2 required=5.0`.
pub(crate) fn possible_spam(status: &str, score: &str) -> bool {
    let status = status.trim().to_ascii_lowercase();
    // Stalwart gives a reason when it trusts a sender in spite of the score.
    if status.contains("reason=") {
        return false;
    }
    let number = |text: &str, name: &str| -> Option<f32> {
        let rest = text.split_once(name)?.1;
        rest.split(|c: char| !(c.is_ascii_digit() || c == '.' || c == '-')).next()?.parse().ok()
    };
    let points = number(score, "score=").or_else(|| score.trim().parse().ok()).or_else(|| number(&status, "score="));
    let limit = number(&status, "required=").filter(|n| *n > 0.0).unwrap_or(5.0);
    status.starts_with("yes") || points.is_some_and(|points| points >= limit * 0.6)
}

/// Joins the text of the parts that are really of this type. For a message with only one
/// form, JMAP lists the same part under both names.
fn parse_body(email: &Value, list: &str, kind: &str) -> Option<String> {
    let parts = email[list].as_array()?.iter().filter(|p| p["type"] == kind);
    let values: Vec<_> = parts.filter_map(|p| email["bodyValues"][p["partId"].as_str()?]["value"].as_str()).collect();
    (!values.is_empty()).then(|| values.join("\n"))
}

fn parse_file(a: &Value) -> Option<Attachment> {
    let file = Attachment { place: text(&a["blobId"]), name: text(&a["name"]), kind: text(&a["type"]), size: a["size"].as_u64().unwrap_or(0) };
    (!file.place.is_empty()).then_some(file)
}

fn parse_emails(value: &Value) -> Result<Vec<Email>> {
    value["list"].as_array().into_iter().flatten().map(parse_email).collect()
}

impl Backend for JmapBackend {
    fn mailboxes(&self, account: &str) -> Result<Vec<Mailbox>> {
        let got = self.one("Mailbox/get", json!({ "accountId": account, "ids": null }))?;
        Ok(got["list"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|m| Mailbox {
                id: text(&m["id"]),
                name: text(&m["name"]),
                parent: m["parentId"].as_str().map(Into::into),
                role: m["role"].as_str().map(Into::into),
            })
            .collect())
    }

    fn create_mailbox(&self, account: &str, name: &str, role: Role) -> Result<String> {
        let create = json!({ "m": { "name": name, "parentId": null, "role": role.as_str() } });
        let got = self.one("Mailbox/set", json!({ "accountId": account, "create": create }))?;
        match got["created"]["m"]["id"].as_str() {
            Some(id) => Ok(id.to_string()),
            None => Err(method_error(&got["notCreated"]["m"])),
        }
    }

    fn page(&self, account: &str, mailbox: &str, until: Option<i64>, limit: usize) -> Result<Page> {
        let mut filter = json!({ "inMailbox": mailbox });
        if let Some(until) = until {
            // JMAP's `before` leaves out the moment itself.
            let before = jiff::Timestamp::from_second(until + 1).map_err(protocol)?;
            filter["before"] = json!(before.to_string());
        }
        let limit = limit.min(self.max_get);
        let answers = self.call(&[
            // Reads the sync position before the list.
            ("Email/get", json!({ "accountId": account, "ids": [] })),
            ("Email/query", json!({
                "accountId": account, "filter": filter, "limit": limit,
                "sort": [{ "property": "receivedAt", "isAscending": false }],
            })),
            ("Email/get", json!({
                "accountId": account, "properties": EMAIL_PROPERTIES,
                "#ids": { "resultOf": "1", "name": "Email/query", "path": "/ids" },
            })),
        ])?;
        if let Some((_, error)) = answers.iter().find(|(name, _)| name == "error") {
            return Err(method_error(error));
        }
        Ok(Page { cursor: text(&answers[0].1["state"]), emails: parse_emails(&answers[2].1)? })
    }

    fn changes(&self, account: &str, cursor: &str, _: &[Known], _: Option<i64>) -> Result<Change> {
        let mut cursor = cursor.to_string();
        let (mut changed, mut removed) = (Vec::new(), Vec::new());
        loop {
            let arguments = json!({ "accountId": account, "sinceState": cursor, "maxChanges": 500 });
            let (name, got) = self.call(&[("Email/changes", arguments)])?.remove(0);
            if name == "error" {
                return Err(match got["type"].as_str() {
                    // Stalwart reports a position it does not know as `invalidArguments`.
                    Some("cannotCalculateChanges" | "invalidArguments") => Error::CursorExpired,
                    _ => method_error(&got),
                });
            }
            changed.extend(strings(&got["created"]).chain(strings(&got["updated"])));
            removed.extend(strings(&got["destroyed"]));
            let next = text(&got["newState"]);
            let more = got["hasMoreChanges"] == true;
            if more && next == cursor {
                return Err(Error::Protocol("the list of changes does not move forward".into()));
            }
            cursor = next;
            if !more {
                break;
            }
        }
        changed.sort();
        changed.dedup();
        changed.retain(|id| !removed.contains(id));
        Ok(Change { cursor, changed: self.emails(account, &changed)?, flags: vec![], removed })
    }

    fn conversation(&self, account: &str, thread: &str, _: &[String]) -> Result<Vec<(Email, Body)>> {
        let properties: Vec<_> =
            EMAIL_PROPERTIES.iter().chain(&["textBody", "htmlBody", "bodyValues", "replyTo", "cc", "messageId", "references", "attachments", UNSUBSCRIBE_POST]).collect();
        let answers = self.call(&[
            ("Thread/get", json!({ "accountId": account, "ids": [thread] })),
            ("Email/get", json!({
                "accountId": account, "properties": properties, "bodyProperties": ["partId", "type", "blobId", "name", "size", "disposition", "cid"],
                "fetchTextBodyValues": true, "fetchHTMLBodyValues": true, "maxBodyValueBytes": 1_000_000,
                "#ids": { "resultOf": "0", "name": "Thread/get", "path": "/list/*/emailIds" },
            })),
        ])?;
        if let Some((_, error)) = answers.iter().find(|(name, _)| name == "error") {
            return Err(method_error(error));
        }
        let list = answers[1].1["list"].as_array().into_iter().flatten();
        list.map(|e| {
            let body = Body {
                text: parse_body(e, "textBody", "text/plain"),
                html: parse_body(e, "htmlBody", "text/html"),
                envelope: Envelope {
                    reply_to: addresses(&e["replyTo"]),
                    to: addresses(&e["to"]),
                    cc: addresses(&e["cc"]),
                    message_id: strings(&e["messageId"]).collect(),
                    references: strings(&e["references"]).collect(),
                    unsubscribe: unsubscribe::find(e[LIST_UNSUBSCRIBE].as_str().unwrap_or_default(), e[UNSUBSCRIBE_POST].as_str().unwrap_or_default()),
                    // A picture that the text shows has an id.
                    attachments: e["attachments"].as_array().into_iter().flatten()
                        .filter(|a| a["disposition"] == "attachment" || a["cid"].is_null())
                        .filter_map(parse_file)
                        .collect(),
                    calendar: None,
                },
            };
            Ok((parse_email(e)?, body))
        })
        .collect()
    }

    fn attachment(&self, account: &str, _: &str, attachment: &Attachment) -> Result<Vec<u8>> {
        let fill = |value: &str| url::form_urlencoded::byte_serialize(value.as_bytes()).collect::<String>().replace('+', "%20");
        let address = self.download.replace("{accountId}", &fill(account)).replace("{blobId}", &fill(&attachment.place));
        let address = address.replace("{type}", "application%2Foctet-stream").replace("{name}", "file");
        let url = self.session.join(&address).map_err(protocol)?;
        require_secure(&url)?;
        let start = Instant::now();
        let request = self.agent.get(url.as_str()).header("Authorization", &self.authorization);
        let request = request.config().timeout_global(Some(Duration::from_secs(900))).build();
        let answer = request.call().map_err(offline).and_then(|mut response| {
            check(response.status().as_u16())?;
            response.body_mut().with_config().limit(MOST_ATTACHED as u64).read_to_vec().map_err(offline)
        });
        note!("jmap: download a file: {} ({} ms)", went(&answer), start.elapsed().as_millis());
        answer
    }

    fn emails(&self, account: &str, ids: &[String]) -> Result<Vec<Email>> {
        let mut emails = Vec::with_capacity(ids.len());
        for ids in ids.chunks(self.max_get) {
            let arguments = json!({ "accountId": account, "ids": ids, "properties": EMAIL_PROPERTIES });
            emails.extend(parse_emails(&self.one("Email/get", arguments)?)?);
        }
        Ok(emails)
    }

    fn search(&self, account: &str, query: &Query, attached: bool, skip: &[String], limit: usize, _: &dyn Fn() -> bool) -> Result<Vec<Email>> {
        let words = query.words.iter().map(|word| json!({ "text": word }));
        let mut all: Vec<Value> = words.chain(query.from.iter().map(|who| json!({ "from": who }))).collect();
        if !skip.is_empty() {
            all.push(json!({ "inMailboxOtherThan": skip }));
        }
        if attached {
            all.push(json!({ "hasAttachment": true }));
        }
        let answers = self.call(&[
            ("Email/query", json!({
                "accountId": account, "filter": { "operator": "AND", "conditions": all }, "limit": limit.min(self.max_get),
                "sort": [{ "property": "receivedAt", "isAscending": false }],
            })),
            ("Email/get", json!({
                "accountId": account, "properties": EMAIL_PROPERTIES,
                "#ids": { "resultOf": "0", "name": "Email/query", "path": "/ids" },
            })),
        ])?;
        if let Some((_, error)) = answers.iter().find(|(name, _)| name == "error") {
            return Err(method_error(error));
        }
        parse_emails(&answers[1].1)
    }

    fn written(&self, account: &str, sent: &str, limit: u32) -> Result<Vec<Written>> {
        let (limit, mut written) = (limit as usize, Vec::new());
        while written.len() < limit {
            let answers = self.call(&[
                ("Email/query", json!({
                    "accountId": account, "filter": { "inMailbox": sent }, "position": written.len(),
                    "limit": (limit - written.len()).min(self.max_get),
                    "sort": [{ "property": "receivedAt", "isAscending": false }],
                })),
                ("Email/get", json!({
                    "accountId": account, "properties": ["threadId", "to", "cc", "bcc"],
                    "#ids": { "resultOf": "0", "name": "Email/query", "path": "/ids" },
                })),
            ])?;
            if let Some((_, error)) = answers.iter().find(|(name, _)| name == "error") {
                return Err(method_error(error));
            }
            let before = written.len();
            written.extend(answers[1].1["list"].as_array().into_iter().flatten().map(|e| Written {
                thread: text(&e["threadId"]),
                to: ["to", "cc", "bcc"].iter().flat_map(|field| addresses(&e[*field])).map(|a| a.email).collect(),
            }));
            if written.len() == before {
                break;
            }
        }
        Ok(written)
    }

    fn update(&self, account: &str, updates: &[(String, EmailUpdate)]) -> Result<Vec<Outcome>> {
        let mut outcomes = Vec::with_capacity(updates.len());
        for updates in updates.chunks(self.max_calls) {
            let calls: Vec<_> = updates
                .iter()
                .map(|(id, update)| {
                    let keyword = |on: bool| if on { json!(true) } else { Value::Null };
                    let patch = match update {
                        EmailUpdate::Seen(on) => json!({ "keywords/$seen": keyword(*on) }),
                        EmailUpdate::Flagged(on) => json!({ "keywords/$flagged": keyword(*on) }),
                        EmailUpdate::Mailboxes(to) => {
                            let to: Map<_, _> = to.iter().map(|m| (m.clone(), json!(true))).collect();
                            json!({ "mailboxIds": to })
                        }
                        EmailUpdate::Move { add, remove } => {
                            let to = |list: &[String], value: Value| list.iter().map(|m| (format!("mailboxIds/{m}"), value.clone())).collect::<Vec<_>>();
                            Value::Object(to(remove, Value::Null).into_iter().chain(to(add, json!(true))).collect())
                        }
                        EmailUpdate::Spam { spam, to } => {
                            let to: Map<_, _> = to.iter().map(|m| (m.clone(), json!(true))).collect();
                            json!({ "mailboxIds": to, "keywords/$junk": keyword(*spam), "keywords/$notjunk": keyword(!spam) })
                        }
                    };
                    let mut update = Map::new();
                    update.insert(id.clone(), patch);
                    ("Email/set", json!({ "accountId": account, "update": update }))
                })
                .collect();
            let answers = self.call(&calls)?;
            outcomes.extend(updates.iter().zip(answers).map(|((id, _), (name, got))| outcome(&name, &got, "notUpdated", id)));
        }
        Ok(outcomes)
    }

    fn identities(&self, account: &str) -> Result<Vec<Identity>> {
        if !self.senders.iter().any(|a| a == account) {
            return Ok(Vec::new());
        }
        let arguments = json!({ "accountId": account, "ids": null });
        let (name, got) = self.call_using(&[CORE, SUBMISSION], &[("Identity/get", arguments)])?.remove(0);
        if name == "error" {
            return Err(method_error(&got));
        }
        let identity = |i: &Value| Identity { id: text(&i["id"]), name: text(&i["name"]), email: text(&i["email"]) };
        // An address like *@example.org stands for a whole domain and cannot be a sender itself.
        let usable = |i: &Identity| i.email.contains('@') && !i.email.starts_with('*');
        Ok(got["list"].as_array().into_iter().flatten().map(identity).filter(usable).collect())
    }

    fn send(&self, account: &str, mail: &Outgoing, drafts: &str, sent: &str, retry: bool) -> Result<Outcome> {
        let mut stored = None;
        if retry {
            for mailbox in [sent, drafts] {
                if let Some(id) = self.find_message(account, mailbox, &mail.message_id)? {
                    if mailbox == sent {
                        return Ok(Outcome::Done);
                    }
                    stored = Some(id);
                }
            }
        }

        let mut calls = Vec::new();
        if stored.is_none() {
            if let Some(why) = self.too_large(mail) {
                return Ok(Outcome::Rejected(why));
            }
            let email = self.compose(account, mail, drafts)?;
            calls.push(("Email/set", json!({ "accountId": account, "create": { "m": email } })));
        }
        // The server takes the recipients from the message, and removes Bcc before sending.
        calls.push(("EmailSubmission/set", json!({
            "accountId": account,
            "create": { "s": { "identityId": mail.identity, "emailId": stored.as_deref().unwrap_or("#m") } },
            "onSuccessUpdateEmail": { "#s": {
                (format!("mailboxIds/{drafts}")): null, (format!("mailboxIds/{sent}")): true, "keywords/$draft": null,
            } },
        })));
        let answers = self.call_using(&[CORE, MAIL, SUBMISSION], &calls)?;
        if stored.is_none() {
            let (name, got) = &answers[0];
            match outcome(name, got, "notCreated", "m") {
                Outcome::Done => stored = got["created"]["m"]["id"].as_str().map(Into::into),
                refused => return Ok(refused),
            }
        }
        let (name, got) = answers.last().expect("there is an answer to every call");
        let result = outcome(name, got, "notCreated", "s");
        // Neither of these changes whether the message was sent.
        let _ = match (&result, &mail.answers, stored) {
            (Outcome::Done, Some(id), _) => {
                self.call(&[("Email/set", json!({ "accountId": account, "update": { id: { "keywords/$answered": true } } }))])
            }
            // The app keeps the draft, so do not leave a second one on the server.
            (Outcome::Rejected(_), _, Some(id)) => self.call(&[("Email/set", json!({ "accountId": account, "destroy": [id] }))]),
            _ => return Ok(result),
        };
        Ok(result)
    }

    fn draft_ids(&self, account: &str, drafts: &str) -> Result<Vec<String>> {
        let mut ids = Vec::new();
        loop {
            let got = self.one("Email/query", json!({
                "accountId": account, "filter": { "inMailbox": drafts }, "position": ids.len(), "limit": 500, "calculateTotal": true,
                "sort": [{ "property": "receivedAt", "isAscending": false }],
            }))?;
            let before = ids.len();
            ids.extend(strings(&got["ids"]));
            if ids.len() == before || got["total"].as_u64().is_some_and(|total| ids.len() as u64 >= total) {
                return Ok(ids);
            }
        }
    }

    fn read_drafts(&self, account: &str, ids: &[String]) -> Result<Vec<StoredDraft>> {
        let mut drafts = Vec::new();
        for ids in ids.chunks(self.max_get) {
            let got = self.one("Email/get", json!({
                "accountId": account, "ids": ids,
                "properties": ["id", "messageId", "from", "to", "cc", "bcc", "subject", "receivedAt", "inReplyTo", "references", "textBody", "htmlBody", "bodyValues", "attachments"],
                "bodyProperties": ["partId", "type", "blobId", "name", "size"],
                "fetchTextBodyValues": true, "fetchHTMLBodyValues": true, "maxBodyValueBytes": 1_000_000,
            }))?;
            for e in got["list"].as_array().into_iter().flatten() {
                let saved: jiff::Timestamp = text(&e["receivedAt"]).parse().map_err(protocol)?;
                drafts.push(StoredDraft {
                    id: text(&e["id"]),
                    message_id: strings(&e["messageId"]).next().unwrap_or_default(),
                    from: addresses(&e["from"]).into_iter().next().unwrap_or_default(),
                    to: addresses(&e["to"]),
                    cc: addresses(&e["cc"]),
                    bcc: addresses(&e["bcc"]),
                    subject: text(&e["subject"]),
                    text: parse_body(e, "textBody", "text/plain"),
                    html: parse_body(e, "htmlBody", "text/html"),
                    files: e["attachments"].as_array().into_iter().flatten().filter_map(parse_file).collect(),
                    in_reply_to: strings(&e["inReplyTo"]).collect(),
                    references: strings(&e["references"]).collect(),
                    saved_at: saved.as_second(),
                    cut: e["bodyValues"].as_object().into_iter().flatten().any(|(_, v)| v["isTruncated"] == true),
                });
            }
        }
        Ok(drafts)
    }

    fn store_draft(&self, account: &str, mail: &Outgoing, drafts: &str) -> Result<String> {
        if let Some(why) = self.too_large(mail) {
            return Err(Error::Protocol(why));
        }
        let email = self.compose(account, mail, drafts)?;
        let got = self.one("Email/set", json!({ "accountId": account, "create": { "m": email } }))?;
        match got["created"]["m"]["id"].as_str() {
            Some(id) => Ok(id.to_string()),
            None => Err(method_error(&got["notCreated"]["m"])),
        }
    }

    fn remove_drafts(&self, account: &str, ids: &[String]) -> Result<()> {
        for ids in ids.chunks(self.max_get) {
            let got = self.one("Email/set", json!({ "accountId": account, "destroy": ids }))?;
            let refused = got["notDestroyed"].as_object().into_iter().flatten().find(|(_, why)| why["type"] != "notFound");
            if let Some((_, why)) = refused {
                return Err(method_error(why));
            }
        }
        Ok(())
    }
}

impl Server for JmapBackend {
    fn accounts(&self) -> &[RemoteAccount] {
        &self.accounts
    }

    fn check_sending(&self) -> Result<()> {
        Ok(()) // the same server does it
    }

    fn listen(&self) -> Result<Box<dyn Listen>> {
        let url = self.events.as_ref().ok_or_else(|| Error::Protocol("the server does not report changes".into()))?;
        let agent: ureq::Agent = ureq::Agent::config_builder()
            .http_status_as_error(false)
            .max_redirects(0)
            .max_redirects_will_error(false)
            .timeout_connect(Some(Duration::from_secs(10)))
            .timeout_recv_response(Some(Duration::from_secs(60)))
            // It stays open for as long as the server says something now and then.
            .timeout_per_read(Some(PING + Duration::from_secs(60)))
            .user_agent("Hauspost")
            .build()
            .into();
        let request = agent.get(url.as_str()).header("Authorization", &self.authorization);
        let request = request.header("Accept", "text/event-stream").header("Accept-Encoding", "identity");
        let response = request.call().map_err(offline)?;
        check(response.status().as_u16())?;
        let body = response.into_body().into_with_config().limit(u64::MAX).reader();
        Ok(Box::new(Listener { lines: BufReader::new(body) }))
    }
}

#[cfg(test)]
mod tests {
    use super::possible_spam;

    #[test]
    fn reads_what_spam_filters_write() {
        for (status, score, expected) in [
            ("No", "ham, score=1.20", false),
            ("No", "ham, score=-4.00, avg_confidence=0.10", false),
            ("No", "ham, score=3.20", true),
            ("No, reason=trusted-reply", "spam, score=9.00", false),
            ("Yes", "spam, score=9.00", true),
            ("No, score=3.4 required=5.0 tests=X", "", true),
            ("No, score=3.4 required=8.0", "", false),
            ("", "4.1", true),
            ("", "", false),
            ("No", "score=nonsense", false),
        ] {
            assert_eq!(possible_spam(status, score), expected, "{status} / {score}");
        }
    }
}
