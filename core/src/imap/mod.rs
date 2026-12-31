//! Mail servers without JMAP: IMAP for reading mail and SMTP for sending it.
//!
//! An IMAP message is known by its folder and a number in it, so it gets a new id whenever it
//! moves. Gmail is different: every message is in All Mail, and being in the inbox is a label.

mod find;
mod mime;
mod smtp;
mod wire;

pub use find::{find_server, with_login};

use crate::text::{Address, Query};
use crate::unsubscribe;
use crate::backend::*;
use crate::category::{Hints, categorize};
use crate::jmap::possible_spam;
use crate::log::note;
use crate::oauth::Secret;
use crate::{Error, Result};
use mail_parser::MessageParser;
use mime::Part;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant, SystemTime};
use url::Url;
use wire::{Answer, Connection, Item, get, numbers, quote, sets};

/// More changes than this are not worth following one by one.
const MANY: usize = 2000;
/// Most of a message's text that is downloaded, in bytes.
const MOST_TEXT: usize = 1_000_000;
const LIST_HEADERS: &str = "BODY.PEEK[HEADER.FIELDS (FROM TO SUBJECT MESSAGE-ID REFERENCES IN-REPLY-TO X-SPAM-STATUS X-SPAM-SCORE \
    LIST-UNSUBSCRIBE LIST-ID LIST-POST PRECEDENCE AUTO-SUBMITTED FEEDBACK-ID)]";
const SENT_HEADERS: &str = "BODY.PEEK[HEADER.FIELDS (TO CC BCC MESSAGE-ID REFERENCES IN-REPLY-TO)]";
/// How to search for Google's own groups. Its other tabs, Social and Forums, are Updates here too.
pub(crate) const GOOGLE_GROUPS: [(&str, Category); 3] = [
    ("category:primary", Category::Primary),
    ("{category:updates category:social category:forums}", Category::Updates),
    ("category:promotions", Category::Promotions),
];
const REPLY_HEADERS: &str = "BODY.PEEK[HEADER.FIELDS (REPLY-TO TO CC MESSAGE-ID REFERENCES LIST-UNSUBSCRIBE LIST-UNSUBSCRIBE-POST)]";
/// Starts the thread of a message that has no Message-ID, and so cannot have answers.
const ALONE: &str = "alone:";

/// Certificates to trust besides the usual authorities. The apps never add any; the tests do.
#[derive(Clone, Default)]
struct Trust(Vec<Vec<u8>>);

impl Trust {
    fn tls(&self) -> Result<std::sync::Arc<rustls::ClientConfig>> {
        wire::tls_config(&self.0)
    }
}

/// The value of `name` in an address such as `imaps://host/?smtp=…&login=…`.
fn setting(url: &Url, name: &str) -> Option<String> {
    url.query_pairs().find(|(n, _)| n == name).map(|(_, v)| v.into_owned())
}

fn protocol(e: impl std::fmt::Display) -> Error {
    Error::Protocol(e.to_string())
}

// ---- Ids ----

#[derive(Debug, Clone, PartialEq)]
struct Id {
    uid: u32,
    validity: u32,
    /// Gmail's own number for the message, which it keeps when it moves. Otherwise 0.
    gmail: u64,
    folder: String,
}

impl Id {
    fn parse(id: &str) -> Option<Self> {
        let mut parts = id.splitn(4, '.');
        Some(Self {
            uid: parts.next()?.parse().ok()?,
            validity: parts.next()?.parse().ok()?,
            gmail: parts.next()?.parse().ok()?,
            folder: parts.next()?.into(),
        })
    }
}

impl std::fmt::Display for Id {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        write!(f, "{}.{}.{}.{}", self.uid, self.validity, self.gmail, self.folder)
    }
}

// ---- Folders ----

#[derive(Debug, Clone)]
struct Folder {
    /// The name as the server writes it.
    id: String,
    name: String,
    parent: Option<String>,
    role: Option<Role>,
}

const ROLES: [(Role, &str, &[&str]); 5] = [
    (Role::Archive, "\\Archive", &["archive", "archives", "archiv"]),
    (Role::Drafts, "\\Drafts", &["drafts", "draft", "entwürfe"]),
    (Role::Sent, "\\Sent", &["sent", "sent items", "sent mail", "sent messages", "gesendet", "gesendete objekte", "gesendete elemente"]),
    (Role::Trash, "\\Trash", &["trash", "deleted", "deleted items", "deleted messages", "papierkorb", "gelöschte objekte", "gelöschte elemente"]),
    (Role::Junk, "\\Junk", &["junk", "spam", "junk mail", "junk email", "junk e-mail", "bulk mail", "bulk", "spamverdacht"]),
];

/// Reads the answers to LIST, and whether this is Gmail with its All Mail folder.
fn read_folders<'a>(lines: impl Iterator<Item = &'a [Item]>, gmail: bool) -> (Vec<Folder>, bool) {
    let mut folders = Vec::new();
    let mut attributes = Vec::new();
    for line in lines {
        let [marks, separator, id, ..] = line else { continue };
        let marked = |mark: &str| marks.list().iter().any(|m| m.is(mark));
        let id = id.text();
        // These only show mail that is in other folders too.
        let is_view = marked("\\Flagged") || marked("\\Important") || (marked("\\All") && !gmail);
        if is_view || marked("\\Noselect") || marked("\\NonExistent") || folders.iter().any(|f: &Folder| f.id == id) {
            continue;
        }
        let separator = separator.text();
        let split = if separator.is_empty() { None } else { id.rsplit_once(&separator) };
        let (parent, name) = split.map_or((None, id.as_str()), |(parent, name)| (Some(parent.to_string()), name));
        let role = if id.eq_ignore_ascii_case("INBOX") {
            Some(Role::Inbox)
        } else if gmail && marked("\\All") {
            Some(Role::Archive)
        } else {
            ROLES.iter().find(|(_, mark, _)| marked(mark)).map(|(role, ..)| *role)
        };
        attributes.push(role);
        folders.push(Folder { name: decode_name(name), parent, role: None, id });
    }
    // What the server says comes first, and then well-known names at the top or in the inbox.
    let has = |folders: &[Folder], role| folders.iter().any(|f| f.role == Some(role));
    for (i, role) in attributes.into_iter().enumerate() {
        if let Some(role) = role
            && !has(&folders, role)
        {
            folders[i].role = Some(role);
        }
    }
    for (role, _, names) in ROLES {
        let is_top = |f: &Folder| f.parent.as_ref().is_none_or(|p| p.eq_ignore_ascii_case("INBOX"));
        if !has(&folders, role)
            && let Some(f) = folders.iter_mut().find(|f| f.role.is_none() && is_top(f) && names.contains(&f.name.to_lowercase().as_str()))
        {
            f.role = Some(role);
        }
    }
    let gmail = gmail && has(&folders, Role::Archive);
    // The name of a folder that holds no mail itself is needed to tell those in it apart.
    let ids: Vec<String> = folders.iter().map(|f| f.id.clone()).collect();
    for f in &mut folders {
        if f.role.is_none() && let Some(parent) = f.parent.take_if(|p| !ids.contains(p) && !p.starts_with('[')) {
            let separator = f.id[parent.len()..].chars().next().unwrap_or('/');
            let above = parent.split(separator).filter(|name| !name.eq_ignore_ascii_case("INBOX")).map(decode_name);
            f.name = above.chain([f.name.clone()]).collect::<Vec<_>>().join(" / ");
        }
    }
    (folders, gmail)
}

/// Folder names are written in a variant of UTF-7, such as `Entw&APw-rfe`.
fn decode_name(name: &str) -> String {
    use base64::Engine as _;
    use base64::engine::{GeneralPurpose, general_purpose::NO_PAD};
    let base64 = GeneralPurpose::new(&base64::alphabet::IMAP_MUTF7, NO_PAD);
    let mut text = String::new();
    let mut rest = name;
    while let Some((before, after)) = rest.split_once('&') {
        let Some((code, after)) = after.split_once('-') else { return name.into() };
        text.push_str(before);
        if code.is_empty() {
            text.push('&');
        } else {
            let Ok(bytes) = base64.decode(code) else { return name.into() };
            let units: Vec<u16> = bytes.as_chunks().0.iter().map(|b| u16::from_be_bytes(*b)).collect();
            text.push_str(&String::from_utf16_lossy(&units));
        }
        rest = after;
    }
    text + rest
}

/// What a folder was like at one moment. Comparing two of these tells what to look for.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct State {
    /// Message numbers are only good for as long as this stays the same.
    validity: u32,
    /// The number the next new message gets, or a higher one.
    next: u32,
    count: u32,
    /// Goes up with every change, on servers that count changes.
    changes: Option<u64>,
}

type Cursor = BTreeMap<String, State>;

// ---- One connection ----

struct Session {
    connection: Connection,
    used: Instant,
    gmail: bool,
    /// The server does not count messages, and answers in portions.
    in_portions: bool,
    folders: Vec<Folder>,
    selected: Option<(String, State)>,
    /// When every message of a mailbox arrived, newest first, for reading it page by page.
    dates: Option<(String, State, Dates)>,
}

type Dates = Vec<(i64, u32)>;

/// What a fetch says about each message.
type Fetched = HashMap<u32, Vec<Item>>;

/// The content of a section. Servers may add where it starts, as in `BODY[1]<0>`.
fn section<'a>(items: &'a [Item], name: &str) -> Option<&'a [u8]> {
    let start = format!("BODY[{name}");
    let is_it = |key: &str| {
        let rest = key.get(..start.len()).filter(|k| k.eq_ignore_ascii_case(&start)).map(|_| &key[start.len()..]);
        rest.is_some_and(|r| r.starts_with([']', '.', ' ']) && (name.starts_with("HEADER") || r.starts_with(']')))
    };
    items.as_chunks().0.iter().find(|[key, _]| is_it(&key.text())).map(|[_, value]| value.bytes())
}

impl Session {
    fn list_folders(&mut self) -> Result<()> {
        let gmail = self.connection.can("X-GM-EXT-1");
        let extended = self.connection.can("SPECIAL-USE") && self.connection.can("LIST-EXTENDED");
        let command = if extended { "LIST \"\" \"*\" RETURN (SPECIAL-USE)" } else { "LIST \"\" \"*\"" };
        let answer = self.connection.run(command)?;
        (self.folders, self.gmail) = read_folders(answer.lines("LIST"), gmail);
        Ok(())
    }

    fn folder(&self, role: Role) -> Option<String> {
        self.folders.iter().find(|f| f.role == Some(role)).map(|f| f.id.clone())
    }

    fn has_inbox(&self, mailboxes: &[String]) -> bool {
        self.folder(Role::Inbox).is_some_and(|inbox| mailboxes.contains(&inbox))
    }

    /// The folders where changes are looked for. Mail in others is only read on demand.
    fn watched(&self) -> Vec<String> {
        let roles: &[Role] = if self.gmail { &[Role::Archive, Role::Junk] } else { &[Role::Inbox, Role::Junk, Role::Sent] };
        roles.iter().filter_map(|r| self.folder(*r)).collect()
    }

    /// Opens a folder and says what it is like now.
    fn select(&mut self, folder: &str) -> Result<State> {
        self.selected = None;
        let how = if self.connection.can("CONDSTORE") { " (CONDSTORE)" } else { "" };
        let answer = self.connection.run(&format!("SELECT {}{how}", quote(folder)?))?;
        let number = |name| answer.code(name).and_then(|n| n.parse::<u64>().ok());
        let missing = || Error::Protocol("the server does not number its messages".into());
        let state = State {
            validity: number("UIDVALIDITY").ok_or_else(missing)? as u32,
            next: number("UIDNEXT").ok_or_else(missing)? as u32,
            count: answer.data.iter().filter(|l| l.len() > 1 && l[1].is("EXISTS")).filter_map(|l| l[0].number()).next_back().unwrap_or(0) as u32,
            changes: number("HIGHESTMODSEQ"),
        };
        self.selected = Some((folder.into(), state.clone()));
        Ok(state)
    }

    /// Opens a folder unless it is open already. Returns its validity.
    fn enter(&mut self, folder: &str) -> Result<u32> {
        match &self.selected {
            Some((open, state)) if open == folder => Ok(state.validity),
            _ => Ok(self.select(folder)?.validity),
        }
    }

    fn search(&mut self, folder: &str, what: &str) -> Result<Vec<u32>> {
        self.search_text(folder, what, None)
    }

    /// Like `search`, with a text at the end that is not just ASCII, so it has to be sent on its own.
    fn search_text(&mut self, folder: &str, what: &str, text: Option<&str>) -> Result<Vec<u32>> {
        self.enter(folder)?;
        let (mut found, mut below) = (Vec::new(), None);
        loop {
            let rest = older(below).map(|set| format!("UID {set} ")).unwrap_or_default();
            let answer = match text {
                None => self.connection.run(&format!("UID SEARCH {rest}{what}"))?,
                Some(text) => self.connection.run_with(&format!("UID SEARCH CHARSET UTF-8 {rest}{what} {{{}}}", text.len()), text.as_bytes())?,
            };
            found.extend(answer.lines("SEARCH").flatten().filter_map(|n| n.number()).map(|n| n as u32));
            match goes_on(below, answer.stopped_at()) {
                Some(stop) => below = Some(stop),
                None => return Ok(found),
            }
        }
    }

    /// Messages with all of this. Only Gmail also looks for attachments.
    fn look_for(&mut self, folder: &str, query: &Query, attached: bool) -> Result<Vec<u32>> {
        if self.gmail {
            let from = query.from.iter().map(|who| format!("from:({who})"));
            let mut all = query.words.iter().cloned().chain(from).collect::<Vec<_>>().join(" ");
            if attached {
                all += " has:attachment";
            }
            return if all.is_ascii() { self.search(folder, &format!("X-GM-RAW {}", quote(&all)?)) } else { self.search_text(folder, "X-GM-RAW", Some(&all)) };
        }
        let all = query.words.iter().map(|w| ("TEXT", w)).chain(query.from.iter().map(|w| ("FROM", w)));
        let (plain, other): (Vec<_>, Vec<_>) = all.partition(|(_, w)| w.is_ascii());
        let mut found: Option<HashSet<u32>> = None;
        let mut keep = |uids: Vec<u32>| {
            let uids: HashSet<u32> = uids.into_iter().collect();
            found = Some(match found.take() {
                Some(before) => &before & &uids,
                None => uids,
            });
        };
        if !plain.is_empty() || other.is_empty() {
            let plain = plain.into_iter().map(|(place, w)| Ok(format!(" {place} {}", quote(w)?))).collect::<Result<String>>()?;
            keep(self.search(folder, &format!("UNDELETED{plain}"))?);
        }
        for (place, word) in other {
            keep(self.search_text(folder, place, Some(word))?);
        }
        Ok(found.unwrap_or_default().into_iter().collect())
    }

    /// Which of these messages are still there.
    fn still_in(&mut self, folder: &str, uids: &[u32]) -> Result<HashSet<u32>> {
        let mut found = HashSet::new();
        for set in sets(uids) {
            found.extend(self.search(folder, &format!("UID {set} UNDELETED"))?);
        }
        Ok(found)
    }

    fn fetch(&mut self, folder: &str, uids: &[u32], what: &str) -> Result<Fetched> {
        self.enter(folder)?;
        let mut all = Fetched::new();
        for set in sets(uids) {
            if let Some(stop) = self.fetch_set(&set, what, "", &mut all)? {
                let rest: Vec<u32> = numbers(&set).into_iter().filter(|uid| *uid < stop).collect();
                all.extend(self.fetch(folder, &rest, what)?);
            }
        }
        Ok(all)
    }

    /// Like `fetch`, for every message up to this one.
    fn fetch_up_to(&mut self, last: u32, what: &str, only: &str, all: &mut Fetched) -> Result<()> {
        let mut below = None;
        loop {
            let set = older(below).unwrap_or_else(|| format!("1:{last}"));
            match goes_on(below, self.fetch_set(&set, what, only, all)?) {
                Some(stop) => below = Some(stop),
                None => return Ok(()),
            }
        }
    }

    /// Reads messages by their place in the open folder, which has `count` of them. 1 is the oldest.
    fn fetch_places(&mut self, first: u32, last: u32, count: u32, what: &str) -> Result<Answer> {
        if self.in_portions {
            let (newest, oldest) = (count - last + 1, count - first + 1);
            return self.connection.run(&format!("UID FETCH 1:* (UID {what}) (PARTIAL -{newest}:-{oldest})"));
        }
        self.connection.run(&format!("FETCH {first}:{last} (UID {what})"))
    }

    /// Returns where the server stopped, if it did not get to the end.
    fn fetch_set(&mut self, set: &str, what: &str, only: &str, all: &mut Fetched) -> Result<Option<u32>> {
        let answer = self.connection.run(&format!("UID FETCH {set} (UID {what}){only}"))?;
        for item in answer.fetched() {
            if let Some(uid) = item.get("UID").and_then(Item::number) {
                all.entry(uid as u32).or_default().extend_from_slice(item.list());
            }
        }
        Ok(answer.stopped_at())
    }

    /// Reads what a list shows of these messages. Those that no longer exist are left out.
    fn read(&mut self, folder: &str, uids: &[u32], preview: bool) -> Result<Vec<(u32, Email, Vec<Part>)>> {
        let validity = self.enter(folder)?;
        let gmail = if self.gmail { " X-GM-MSGID X-GM-THRID X-GM-LABELS" } else { "" };
        let mut read = Vec::new();
        for uids in uids.chunks(200) {
            let got = self.fetch(folder, uids, &format!("FLAGS INTERNALDATE BODYSTRUCTURE{gmail} {LIST_HEADERS}"))?;
            let mut found: Vec<_> = got.iter().filter_map(|(uid, items)| Some((*uid, self.email(folder, validity, *uid, items)?, mime::parts(get(items, "BODYSTRUCTURE").unwrap_or(&Item::Nil))))).collect();
            for (_, email, parts) in &mut found {
                email.has_attachment = parts.iter().any(|p| p.attached);
            }
            for (group, uids) in self.google_groups(folder, uids)? {
                found.iter_mut().filter(|(uid, ..)| uids.contains(uid)).for_each(|(_, email, _)| email.category = group);
            }
            if preview {
                // Most messages have their text in the same place, so a few commands are enough.
                let mut places: BTreeMap<(String, bool), Vec<u32>> = BTreeMap::new();
                for (uid, _, parts) in &found {
                    if let Some(part) = mime::preview_part(parts) {
                        places.entry((part.section.clone(), part.is_html())).or_default().push(*uid);
                    }
                }
                for ((place, html), uids) in places {
                    let size = if html { 16384 } else { 2048 }; // HTML starts with a lot of styles
                    let got = self.fetch(folder, &uids, &format!("BODY.PEEK[{place}]<0.{size}>"))?;
                    for (uid, email, parts) in &mut found {
                        if let Some(data) = got.get(uid).and_then(|items| section(items, &place)) {
                            email.preview = mime::preview_part(parts).map(|p| p.preview(data)).unwrap_or_default();
                        }
                    }
                }
            }
            read.append(&mut found);
        }
        read.sort_by_key(|(uid, email, _)| (std::cmp::Reverse(email.received_at), std::cmp::Reverse(*uid)));
        Ok(read)
    }

    /// Which tab Google puts these messages in. Those it does not say anything about are missing.
    fn google_groups(&mut self, folder: &str, uids: &[u32]) -> Result<Vec<(Category, Vec<u32>)>> {
        let mut groups = Vec::new();
        if !self.gmail || uids.is_empty() {
            return Ok(groups);
        }
        let set = sets(uids).join(",");
        for (search, group) in GOOGLE_GROUPS {
            match self.search(folder, &format!("UID {set} X-GM-RAW \"{search}\"")) {
                Ok(uids) => groups.push((group, uids)),
                Err(Error::Protocol(_)) => {} // the headers have to do
                Err(e) => return Err(e),
            }
        }
        Ok(groups)
    }

    fn thread(&self, items: &[Item], message: &mail_parser::Message) -> Option<String> {
        if self.gmail {
            return get(items, "X-GM-THRID").and_then(Item::number).map(|n| n.to_string());
        }
        let first = |list: Option<mail_parser::TextList>| list.and_then(|l| l.first()).filter(|id| !id.is_empty()).map(str::to_string);
        let start = first(message.references()).or_else(|| first(message.in_reply_to()));
        start.or_else(|| message.message_id().filter(|id| !id.is_empty()).map(Into::into))
    }

    fn email(&self, folder: &str, validity: u32, uid: u32, items: &[Item]) -> Option<Email> {
        let flags = get(items, "FLAGS")?.list();
        let flag = |name: &str| flags.iter().any(|f| f.is(name));
        if flag("\\Deleted") {
            return None;
        }
        let message = MessageParser::default().parse_headers(section(items, "HEADER")?)?;
        let number = |name| get(items, name).and_then(Item::number).unwrap_or(0);
        let id = Id { uid, validity, gmail: if self.gmail { number("X-GM-MSGID") } else { 0 }, folder: folder.into() }.to_string();
        let from = message.from().and_then(|f| f.first());
        // The first header is the one our server added. Any others came with the message.
        let header = |name: &str| message.headers().all(name).next().map(|h| String::from_utf8_lossy(h.raw_value()).into_owned());
        let lists = ["List-Unsubscribe", "List-Id", "List-Post", "Precedence", "Auto-Submitted", "Feedback-ID"].map(header);
        let [list_unsubscribe, list_id, list_post, precedence, auto_submitted, feedback_id] = lists.each_ref().map(|h| h.as_deref());
        Some(Email {
            thread: self.thread(items, &message).unwrap_or_else(|| format!("{ALONE}{id}")),
            mailboxes: self.mailboxes_of(folder, items),
            from_name: from.as_ref().and_then(|f| f.name()).unwrap_or_default().into(),
            from_address: from.as_ref().and_then(|f| f.address()).unwrap_or_default().into(),
            to: mime::addresses(message.to()).into_iter().take(MOST_TO).collect(),
            subject: message.subject().unwrap_or_default().into(),
            preview: String::new(),
            received_at: received_at(items)?,
            seen: flag("\\Seen"),
            flagged: flag("\\Flagged"),
            has_attachment: false,
            possible_spam: match (flag("$Junk"), flag("$NotJunk")) {
                _ if self.gmail => false, // it has no such header, so one that is there is not to be trusted
                (_, true) => false,
                (true, _) => true,
                _ => possible_spam(&header("X-Spam-Status").unwrap_or_default(), &header("X-Spam-Score").unwrap_or_default()),
            },
            category: categorize(&Hints {
                from: from.as_ref().and_then(|f| f.address()).unwrap_or_default(),
                subject: message.subject().unwrap_or_default(),
                list_unsubscribe, list_id, list_post, precedence, auto_submitted, feedback_id,
            }),
            id,
        })
    }

    fn mailboxes_of(&self, folder: &str, items: &[Item]) -> Vec<String> {
        let mut mailboxes = vec![folder.to_string()];
        if self.gmail && self.folder(Role::Archive).as_deref() == Some(folder) {
            let labels = get(items, "X-GM-LABELS").map(Item::list).unwrap_or_default().iter().map(Item::text);
            mailboxes.extend(labels.filter_map(|label| match label.to_ascii_lowercase().as_str() {
                "\\inbox" => self.folder(Role::Inbox),
                "\\sent" => self.folder(Role::Sent),
                "\\draft" | "\\drafts" => self.folder(Role::Drafts),
                _ => self.folders.iter().find(|f| f.id == label).map(|f| f.id.clone()),
            }));
        }
        mailboxes
    }

    /// When each message of a mailbox arrived, newest first.
    fn dates(&mut self, mailbox: &str) -> Result<(String, Dates)> {
        let here = || (mailbox.to_string(), "UNDELETED".to_string());
        let (folder, what) = match self.folder(Role::Archive).filter(|_| self.gmail) {
            None => here(),
            // There a message has the same number whatever folder it is looked for in.
            Some(all) => match self.folders.iter().find(|f| f.id == mailbox).and_then(|f| f.role) {
                Some(Role::Trash | Role::Junk) => here(),
                Some(Role::Inbox) => (all, "X-GM-RAW \"in:inbox\"".into()),
                Some(Role::Sent) => (all, "X-GM-RAW \"in:sent\"".into()),
                Some(Role::Drafts) => (all, "X-GM-RAW \"in:drafts\"".into()),
                Some(Role::Archive) => (all, "X-GM-RAW \"-in:inbox -in:sent -in:drafts\"".into()),
                None => (all, format!("X-GM-LABELS {}", quote(mailbox)?)),
            },
        };
        let state = self.select(&folder)?;
        if let Some((known, before, dates)) = &self.dates
            && known == mailbox
            && (before.validity, before.next, before.count) == (state.validity, state.next, state.count)
        {
            return Ok((folder, dates.clone()));
        }
        let mut got = Fetched::new();
        if self.in_portions {
            // Half as many commands as searching first.
            if state.count > 0 {
                self.fetch_up_to(state.next.saturating_sub(1).max(1), "FLAGS INTERNALDATE", "", &mut got)?;
            }
            got.retain(|_, items| !get(items, "FLAGS").is_some_and(|f| f.list().iter().any(|f| f.is("\\Deleted"))));
        } else {
            let uids = self.search(&folder, &what)?;
            got = self.fetch(&folder, &uids, "INTERNALDATE")?;
        }
        let mut dates: Vec<_> = got.iter().filter_map(|(uid, items)| Some((received_at(items)?, *uid))).collect();
        dates.sort_unstable_by(|a, b| b.cmp(a));
        self.dates = Some((mailbox.into(), state, dates.clone()));
        Ok((folder, dates))
    }

    fn cursor(&mut self) -> Result<Cursor> {
        self.watched().into_iter().map(|f| Ok((f.clone(), self.select(&f)?))).collect()
    }

    /// What changed in one folder. Adds to `change` and returns the new state.
    fn changes_in(&mut self, folder: &str, before: Option<&State>, known: &[(Id, &Known)], loaded_to: Option<i64>, change: &mut Change) -> Result<State> {
        let now = self.select(folder)?;
        let start = State { next: 1, count: 0, ..now.clone() }; // a folder that did not exist before
        let before = before.unwrap_or(&start);
        if before.validity != now.validity {
            return Err(Error::CursorExpired);
        }
        note!("  {before:?} is now {now:?}, with {} known", known.len());
        let mut new = Vec::new();
        if now.next > before.next {
            new = self.search(folder, &format!("UID {}:*", before.next))?;
            new.retain(|uid| *uid >= before.next); // `*` is the last message, even when it is older
        }
        if new.len() > MANY {
            return Err(Error::CursorExpired);
        }
        change.changed.extend(self.read(folder, &new, true)?.into_iter().map(|(_, email, _)| email));

        let old: HashMap<u32, &(Id, &Known)> = known.iter().filter(|(id, _)| id.uid < before.next).map(|k| (k.0.uid, k)).collect();
        let uids: Vec<u32> = old.keys().copied().collect();
        let mut got = Fetched::new();
        match (before.changes, now.changes) {
            (Some(then), Some(now)) if then == now => {}
            (Some(then), Some(_)) if before.next > 1 => {
                let what = if self.gmail { "FLAGS INTERNALDATE X-GM-LABELS" } else { "FLAGS INTERNALDATE" };
                self.fetch_up_to(before.next - 1, what, &format!(" (CHANGEDSINCE {then})"), &mut got)?;
            }
            _ => got = self.fetch(folder, &uids, "FLAGS")?,
        }
        let mut changed = Vec::new();
        for (uid, items) in &got {
            let flags = get(items, "FLAGS").map(Item::list).unwrap_or_default();
            let flag = |name: &str| flags.iter().any(|f| f.is(name));
            match old.get(uid) {
                Some((_, k)) if flag("\\Deleted") => change.removed.push(k.id.clone()),
                Some((_, k)) if self.gmail && !same_places(&self.mailboxes_of(folder, items), &k.mailboxes) => changed.push(*uid),
                Some((_, k)) => {
                    let (seen, flagged) = (flag("\\Seen"), flag("\\Flagged"));
                    if (seen, flagged) != (k.seen, k.flagged) {
                        change.flags.push((k.id.clone(), seen, flagged));
                    }
                }
                // The next pages will bring it.
                None if loaded_to.is_some_and(|to| received_at(items).is_some_and(|at| at < to)) => {}
                // Someone moved older mail back to the inbox.
                None if self.has_inbox(&self.mailboxes_of(folder, items)) => changed.push(*uid),
                _ => {}
            }
        }
        note!("  {} new, {} reported, {} of them to read again", new.len(), got.len(), changed.len());
        let (again, unknown): (Vec<u32>, Vec<u32>) = changed.iter().partition(|uid| old.contains_key(uid));
        // Old mail that is new here is rare. Without this, a change to all mail would load all of it.
        if unknown.len() > MANY {
            return Err(Error::CursorExpired);
        }
        for (uids, preview) in [(again, false), (unknown, true)] {
            change.changed.extend(self.read(folder, &uids, preview)?.into_iter().map(|(_, email, _)| email));
        }

        if now.count as usize != before.count as usize + new.len() && !uids.is_empty() {
            let there = self.still_in(folder, &uids)?;
            change.removed.extend(old.values().filter(|(id, _)| !there.contains(&id.uid)).map(|(_, k)| k.id.clone()));
        }
        Ok(now)
    }

    // ---- Changing mail ----

    /// Applies one update to messages of one folder, at most 300 of them.
    fn apply(&mut self, ids: &[Id], update: &EmailUpdate) -> Result<Vec<Outcome>> {
        if self.enter(&ids[0].folder)? != ids[0].validity {
            return Err(Error::Protocol("this message is no longer there".into()));
        }
        let set = sets(&ids.iter().map(|id| id.uid).collect::<Vec<_>>()).join(",");
        let sign = |on: bool| if on { '+' } else { '-' };
        match update {
            EmailUpdate::Seen(on) => self.store(&set, &format!("{}FLAGS.SILENT (\\Seen)", sign(*on)))?,
            EmailUpdate::Flagged(on) => self.store(&set, &format!("{}FLAGS.SILENT (\\Flagged)", sign(*on)))?,
            EmailUpdate::Mailboxes(to) => return self.place(ids, &set, to),
            EmailUpdate::Move { add, remove } => return self.shift(ids, &set, add, remove),
            EmailUpdate::Spam { spam, to } => {
                if !self.gmail {
                    for (on, word) in [(*spam, "$Junk"), (!spam, "$NotJunk")] {
                        match self.store(&set, &format!("{}FLAGS.SILENT ({word})", sign(on))) {
                            Ok(()) | Err(Error::Protocol(_)) => {} // some servers have no such words
                            Err(e) => return Err(e),
                        }
                    }
                }
                return self.place(ids, &set, to);
            }
        }
        Ok(vec![Outcome::Done; ids.len()])
    }

    fn store(&mut self, set: &str, what: &str) -> Result<()> {
        self.connection.run(&format!("UID STORE {set} {what}")).map(|_| ())
    }

    /// Deletes messages of the open folder for good. Without UIDPLUS they are only marked, because
    /// the other command would also delete what other programs marked.
    fn expunge(&mut self, set: &str) -> Result<()> {
        self.store(set, "+FLAGS.SILENT (\\Deleted)")?;
        if self.connection.can("UIDPLUS") {
            self.connection.run(&format!("UID EXPUNGE {set}"))?;
        }
        Ok(())
    }

    fn place(&mut self, ids: &[Id], set: &str, to: &[String]) -> Result<Vec<Outcome>> {
        let from = &ids[0].folder;
        let done = Ok(vec![Outcome::Done; ids.len()]);
        if !self.gmail {
            let to = to.first().ok_or_else(|| Error::Protocol("no mailbox to move to".into()))?;
            return if to == from { done } else { self.move_to(ids, set, to) };
        }
        let all = self.folder(Role::Archive).unwrap_or_default();
        let in_inbox = self.has_inbox(to);
        let away = [self.folder(Role::Trash), self.folder(Role::Junk)].into_iter().flatten().find(|f| to.contains(f));
        match away {
            Some(away) if away == *from => done,
            Some(away) => {
                self.move_to(ids, set, &away)?;
                self.find_again(ids, &away)
            }
            None if *from == all => {
                self.store(set, &format!("{}X-GM-LABELS (\\Inbox)", if in_inbox { '+' } else { '-' }))?;
                done
            }
            None => {
                let label = self.folders.iter().find(|f| f.role.is_none() && to.contains(&f.id)).map(|f| f.id.clone());
                self.move_to(ids, set, if in_inbox { "INBOX" } else { label.as_ref().unwrap_or(&all) })?;
                self.find_again(ids, &all)
            }
        }
    }

    /// Adds and removes places. Elsewhere than at Gmail, a message is only in one.
    fn shift(&mut self, ids: &[Id], set: &str, add: &[String], remove: &[String]) -> Result<Vec<Outcome>> {
        let is_kept = self.gmail && self.folder(Role::Archive).as_ref() == Some(&ids[0].folder);
        let goes_away = [Role::Trash, Role::Junk].into_iter().filter_map(|r| self.folder(r)).any(|f| add.contains(&f));
        if !is_kept || goes_away {
            return if add.is_empty() { Ok(vec![Outcome::Done; ids.len()]) } else { self.place(ids, set, add) };
        }
        for (sign, places) in [('+', add), ('-', remove)] {
            let label = |f: &Folder| match f.role {
                Some(Role::Inbox) => Some(Ok("\\Inbox".to_string())),
                Some(_) => None,
                None => Some(quote(&f.id)),
            };
            let labels: Vec<String> = self.folders.iter().filter(|f| places.contains(&f.id)).filter_map(label).collect::<Result<_>>()?;
            if !labels.is_empty() {
                self.store(set, &format!("{sign}X-GM-LABELS ({})", labels.join(" ")))?;
            }
        }
        Ok(vec![Outcome::Done; ids.len()])
    }

    fn move_to(&mut self, ids: &[Id], set: &str, to: &str) -> Result<Vec<Outcome>> {
        let folder = quote(to)?;
        let answer = if self.connection.can("MOVE") {
            self.connection.run(&format!("UID MOVE {set} {folder}"))?
        } else {
            let answer = self.connection.run(&format!("UID COPY {set} {folder}"))?;
            self.expunge(set)?;
            answer
        };
        let code: Vec<&str> = answer.code("COPYUID").unwrap_or_default().split(' ').collect();
        let [validity, old, new] = code[..] else { return Ok(vec![Outcome::Done; ids.len()]) };
        let validity = validity.parse().map_err(protocol)?;
        let moved: HashMap<u32, u32> = numbers(old).into_iter().zip(numbers(new)).collect();
        let outcome = |id: &Id| match moved.get(&id.uid) {
            Some(uid) => Outcome::Moved(Id { uid: *uid, validity, gmail: 0, folder: to.into() }.to_string()),
            None => Outcome::Done,
        };
        Ok(ids.iter().map(outcome).collect())
    }

    /// Finds Gmail messages by the number they keep when they move, which can take a moment.
    fn find_again(&mut self, ids: &[Id], folder: &str) -> Result<Vec<Outcome>> {
        let validity = self.enter(folder)?;
        let mut outcomes = Vec::new();
        for id in ids {
            let mut found = None;
            for attempt in 0..4 {
                if attempt > 0 {
                    std::thread::sleep(Duration::from_millis(400));
                }
                found = self.search(folder, &format!("X-GM-MSGID {}", id.gmail))?.pop();
                if found.is_some() {
                    break;
                }
            }
            outcomes.push(match found {
                Some(uid) => Outcome::Moved(Id { uid, validity, folder: folder.into(), ..id.clone() }.to_string()),
                None => Outcome::Done, // the next sync sorts it out
            });
        }
        Ok(outcomes)
    }

    /// Whether a message is among the newest of a folder. Not every server can search for its id.
    fn has_message(&mut self, folder: &str, message_id: &str) -> Result<bool> {
        Ok(self.newest_with(folder, message_id)?.is_some())
    }

    fn newest_with(&mut self, folder: &str, message_id: &str) -> Result<Option<Id>> {
        let State { count, validity, .. } = self.select(folder)?;
        if count == 0 {
            return Ok(None);
        }
        let first = count.saturating_sub(50).max(1);
        let answer = self.fetch_places(first, count, count, "BODY.PEEK[HEADER.FIELDS (MESSAGE-ID)]")?;
        let has_id = |header: &[u8]| MessageParser::default().parse_headers(header).is_some_and(|m| m.message_id() == Some(message_id));
        let found = answer.fetched().filter(|item| section(item.list(), "HEADER").is_some_and(has_id));
        let uid = found.filter_map(|item| item.get("UID").and_then(Item::number)).max();
        Ok(uid.map(|uid| Id { uid: uid as u32, validity, gmail: 0, folder: folder.into() }))
    }
}

fn same_places(a: &[String], b: &[String]) -> bool {
    a.iter().all(|m| b.contains(m)) && b.iter().all(|m| a.contains(m))
}

/// The messages that are older than this one.
fn older(than: Option<u32>) -> Option<String> {
    than.map(|uid| format!("1:{}", uid - 1))
}

/// Where to go on after the server stopped, as long as that leads further down.
fn goes_on(before: Option<u32>, stopped: Option<u32>) -> Option<u32> {
    stopped.filter(|stop| *stop > 1 && before.is_none_or(|before| *stop < before))
}

fn received_at(items: &[Item]) -> Option<i64> {
    // 17-Jul-1996 02:44:25 -0700, with a space before days of one digit
    let date = get(items, "INTERNALDATE")?.text();
    Some(jiff::Timestamp::strptime("%d-%b-%Y %H:%M:%S %z", date.trim()).ok()?.as_second())
}

// ---- The backend ----

pub struct ImapBackend {
    url: Url,
    smtp: Option<Url>,
    address: String,
    secret: Secret,
    trust: Trust,
    accounts: Vec<RemoteAccount>,
    session: Mutex<Option<Session>>,
    /// For searching, which can take long and must not hold up the rest.
    searching: Mutex<Option<Session>>,
    /// The person's name, as it is in mail they sent.
    name: Mutex<Option<String>>,
    /// Ids of messages that went out but are not in Sent yet.
    delivered: Mutex<HashSet<String>>,
}

fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

impl ImapBackend {
    /// Signs in at an address found by [`find_server`]. `address` is the email address, which is
    /// also the user name, unless the server address has a `login`.
    pub fn connect(server: &Url, address: &str, password: &str) -> Result<Self> {
        Self::connect_trusting(server, address, password, Vec::new())
    }

    /// Also trusts these certificates (DER), for tests.
    #[doc(hidden)]
    pub fn connect_trusting(server: &Url, address: &str, password: &str, certificates: Vec<Vec<u8>>) -> Result<Self> {
        let smtp = setting(server, "smtp").map(|s| Url::parse(&s)).transpose().map_err(protocol)?;
        // App passwords are shown in groups of four.
        let password = if find::wants_app_password(server) { password.split_whitespace().collect() } else { password.to_string() };
        let secret = Secret::read(&password);
        let backend = Self {
            url: server.clone(),
            smtp,
            address: address.into(),
            secret,
            trust: Trust(certificates),
            accounts: vec![RemoteAccount { id: "mail".into(), name: address.into(), personal: true, read_only: false }],
            session: Mutex::default(),
            searching: Mutex::default(),
            name: Mutex::default(),
            delivered: Mutex::default(),
        };
        *lock(&backend.session) = Some(backend.open()?);
        Ok(backend)
    }

    fn sign_in(&self) -> Result<Connection> {
        let login = setting(&self.url, "login").unwrap_or_else(|| self.address.clone());
        self.secret.sign_in(|proof| {
            let mut connection = Connection::open(&self.url, &self.trust)?;
            connection.sign_in(&login, &proof)?;
            Ok(connection)
        })
    }

    fn open(&self) -> Result<Session> {
        let mut connection = self.sign_in()?;
        let in_portions = connection.only_lasting_numbers()?;
        let mut session = Session { connection, used: Instant::now(), gmail: false, in_portions, folders: vec![], selected: None, dates: None };
        session.list_folders()?;
        Ok(session)
    }

    /// Works on the open connection, or on a new one. An error ends it, so that nothing
    /// half-read is left for the next command.
    fn with<T>(&self, work: impl FnOnce(&mut Session) -> Result<T>) -> Result<T> {
        self.on(&self.session, work)
    }

    fn on<T>(&self, session: &Mutex<Option<Session>>, work: impl FnOnce(&mut Session) -> Result<T>) -> Result<T> {
        let mut held = lock(session);
        let works = |s: &mut Session| s.used.elapsed() < Duration::from_secs(30) || s.connection.is_alive();
        let mut session = match held.take().and_then(|mut s| works(&mut s).then_some(s)) {
            Some(session) => session,
            None => self.open()?,
        };
        let result = work(&mut session);
        if matches!(result, Ok(_) | Err(Error::CursorExpired)) {
            session.used = Instant::now();
            *held = Some(session);
        }
        result
    }

    fn smtp(&self) -> Result<lettre::transport::smtp::client::SmtpConnection> {
        let url = self.smtp.as_ref().ok_or_else(|| Error::Protocol("this account has no server for sending".into()))?;
        let login = setting(url, "login").or_else(|| setting(&self.url, "login")).unwrap_or_else(|| self.address.clone());
        self.secret.sign_in(|proof| smtp::sign_in(url, &login, &proof, &self.trust))
    }
}

impl Backend for ImapBackend {
    fn mailboxes(&self, _: &str) -> Result<Vec<Mailbox>> {
        self.with(|s| {
            s.list_folders()?;
            let mailbox = |f: &Folder| Mailbox {
                id: f.id.clone(),
                name: f.name.clone(),
                parent: f.parent.clone(),
                role: f.role.map(|r| r.as_str().into()),
            };
            Ok(s.folders.iter().map(mailbox).collect())
        })
    }

    fn create_mailbox(&self, _: &str, name: &str, role: Role) -> Result<String> {
        self.with(|s| {
            let mut id = name.to_string();
            if s.connection.can("NAMESPACE") {
                // Some servers keep all folders below the inbox.
                let answer = s.connection.run("NAMESPACE")?;
                let prefix = answer.lines("NAMESPACE").next().and_then(|l| l.first()?.list().first()?.list().first()).map(Item::text);
                id.insert_str(0, &prefix.unwrap_or_default());
            }
            let mark = ROLES.iter().find(|(r, ..)| *r == role).filter(|_| s.connection.can("CREATE-SPECIAL-USE"));
            let mark = mark.map(|(_, mark, _)| format!(" (USE ({mark}))")).unwrap_or_default();
            s.connection.run(&format!("CREATE {}{mark}", quote(&id)?))?;
            let _ = s.connection.run(&format!("SUBSCRIBE {}", quote(&id)?));
            s.list_folders()?;
            Ok(id)
        })
    }

    fn page(&self, _: &str, mailbox: &str, until: Option<i64>, limit: usize) -> Result<Page> {
        self.with(|s| {
            // Later pages do not need the sync position.
            let cursor = if until.is_none() { s.cursor()? } else { Cursor::new() };
            if until.is_none() {
                s.dates = None; // Gmail does not say when only the labels change
            }
            let (folder, dates) = s.dates(mailbox)?;
            let uids: Vec<u32> = dates.iter().filter(|(at, _)| until.is_none_or(|until| *at <= until)).take(limit).map(|(_, uid)| *uid).collect();
            let emails = s.read(&folder, &uids, true)?.into_iter().map(|(_, email, _)| email).collect();
            Ok(Page { cursor: serde_json::to_string(&cursor).map_err(protocol)?, emails })
        })
    }

    fn changes(&self, _: &str, cursor: &str, known: &[Known], loaded_to: Option<i64>) -> Result<Change> {
        let before: Cursor = serde_json::from_str(cursor).map_err(|_| Error::CursorExpired)?;
        self.with(|s| {
            let mut change = Change { cursor: String::new(), changed: vec![], flags: vec![], removed: vec![] };
            let mut now = Cursor::new();
            let mut folders: HashMap<String, Vec<(Id, &Known)>> = HashMap::new();
            for k in known {
                if let Some(id) = Id::parse(&k.id) {
                    folders.entry(id.folder.clone()).or_default().push((id, k));
                }
            }
            for folder in s.watched() {
                let known = folders.remove(&folder).unwrap_or_default();
                now.insert(folder.clone(), s.changes_in(&folder, before.get(&folder), &known, loaded_to, &mut change)?);
            }
            change.cursor = serde_json::to_string(&now).map_err(protocol)?;
            Ok(change)
        })
    }

    fn conversation(&self, _: &str, thread: &str, known: &[String]) -> Result<Vec<(Email, Body)>> {
        self.with(|s| {
            // Not every server can search for what a message answers, so there is `known` too.
            let mut found: BTreeMap<String, Vec<Id>> = BTreeMap::new();
            for id in known.iter().filter_map(|id| Id::parse(id)) {
                found.entry(id.folder.clone()).or_default().push(id);
            }
            let (roles, what): (&[Role], _) = if s.gmail {
                (&[Role::Archive, Role::Junk, Role::Trash], format!("X-GM-THRID {thread}"))
            } else {
                let id = quote(thread)?;
                let what = format!("OR OR HEADER Message-ID {id} HEADER References {id} HEADER In-Reply-To {id}");
                (&[Role::Inbox, Role::Archive, Role::Sent, Role::Junk, Role::Trash], what)
            };
            let mut messages = Vec::new();
            let folders: BTreeSet<String> = roles.iter().filter_map(|r| s.folder(*r)).chain(found.keys().cloned()).collect();
            for folder in folders {
                let known = found.remove(&folder).unwrap_or_default();
                let validity = s.select(&folder)?.validity;
                let mut uids = if thread.starts_with(ALONE) { vec![] } else { s.search(&folder, &what)? };
                uids.extend(known.iter().filter(|id| id.validity == validity).map(|id| id.uid));
                uids.sort_unstable();
                uids.dedup();
                for (uid, email, parts) in s.read(&folder, &uids, true)? {
                    if email.thread == thread {
                        messages.push((email, s.body(&folder, uid, &parts)?));
                    }
                }
            }
            Ok(messages)
        })
    }

    fn attachment(&self, _: &str, email: &str, attachment: &Attachment) -> Result<Vec<u8>> {
        const PIECE: usize = 4_000_000;
        let gone = || Error::Protocol("this message is no longer there".into());
        let id = Id::parse(email).ok_or_else(gone)?;
        let (place, encoding) = attachment.place.split_once(' ').unwrap_or((&attachment.place, ""));
        if !place.chars().all(|c| c.is_ascii_digit() || c == '.') {
            return Err(gone());
        }
        let mut data = Vec::new();
        loop {
            // One piece at a time, so that a sync can go on in between.
            let piece = self.with(|s| {
                if s.enter(&id.folder)? != id.validity {
                    return Err(gone());
                }
                let got = s.fetch(&id.folder, &[id.uid], &format!("BODY.PEEK[{place}]<{}.{PIECE}>", data.len()))?;
                Ok(section(got.get(&id.uid).ok_or_else(gone)?, place).unwrap_or_default().to_vec())
            })?;
            data.extend_from_slice(&piece);
            if data.len() > MOST_ATTACHED {
                return Err(Error::Protocol("this file is too large".into()));
            }
            if piece.len() < PIECE {
                return Ok(mime::decode(encoding, &data));
            }
        }
    }

    fn emails(&self, _: &str, ids: &[String]) -> Result<Vec<Email>> {
        self.with(|s| {
            let mut folders: BTreeMap<(String, u32), Vec<u32>> = BTreeMap::new();
            for id in ids.iter().filter_map(|id| Id::parse(id)) {
                folders.entry((id.folder, id.validity)).or_default().push(id.uid);
            }
            let mut emails = Vec::new();
            for ((folder, validity), uids) in folders {
                if s.enter(&folder)? == validity {
                    emails.extend(s.read(&folder, &uids, true)?.into_iter().map(|(_, email, _)| email));
                }
            }
            Ok(emails)
        })
    }

    fn search(&self, _: &str, query: &Query, attached: bool, skip: &[String], limit: usize, wanted: &dyn Fn() -> bool) -> Result<Vec<Email>> {
        self.on(&self.searching, |s| {
            // Gmail keeps everything in one folder.
            let all_mail = s.folder(Role::Archive).filter(|_| s.gmail);
            let folders = match all_mail {
                Some(folder) => vec![folder],
                None => s.folders.iter().map(|f| f.id.clone()).filter(|id| !skip.contains(id)).collect(),
            };
            let look = attached && !s.gmail;
            let (mut found, mut refused, mut searched) = (Vec::new(), None, false);
            for folder in folders {
                if !wanted() {
                    return Ok(Vec::new());
                }
                let mut uids = match s.look_for(&folder, query, attached) {
                    Ok(uids) => uids,
                    Err(e @ Error::Protocol(_)) => {
                        refused = Some(e); // one folder that cannot be read does not matter
                        continue;
                    }
                    Err(e) => return Err(e),
                };
                searched = true;
                uids.sort_unstable_by(|a, b| b.cmp(a));
                uids.truncate(if look { limit * 5 } else { limit });
                let got = s.fetch(&folder, &uids, if look { "INTERNALDATE BODYSTRUCTURE" } else { "INTERNALDATE" })?;
                for (uid, items) in got {
                    let fits = !look || mime::parts(get(&items, "BODYSTRUCTURE").unwrap_or(&Item::Nil)).iter().any(|p| p.attached);
                    if let Some(at) = received_at(&items).filter(|_| fits) {
                        found.push((at, folder.clone(), uid));
                    }
                }
            }
            if let Some(refused) = refused.filter(|_| !searched) {
                return Err(refused);
            }
            found.sort_by(|a, b| b.cmp(a));
            found.truncate(limit);
            let mut places: BTreeMap<String, Vec<u32>> = BTreeMap::new();
            found.into_iter().for_each(|(_, folder, uid)| places.entry(folder).or_default().push(uid));
            let mut emails = Vec::new();
            for (folder, uids) in places {
                emails.extend(s.read(&folder, &uids, true)?.into_iter().map(|(_, email, _)| email));
            }
            Ok(emails)
        })
    }

    fn unwatched(&self, _: &str, ids: &[String]) -> Result<Vec<String>> {
        self.with(|s| {
            let watched = s.watched();
            Ok(ids.iter().filter(|id| Id::parse(id).is_some_and(|id| !watched.contains(&id.folder))).cloned().collect())
        })
    }

    fn written(&self, _: &str, sent: &str, limit: u32) -> Result<Vec<Written>> {
        self.with(|s| {
            let count = s.select(sent)?.count;
            let gmail = if s.gmail { "X-GM-THRID " } else { "" };
            let (mut written, mut last) = (Vec::new(), count);
            while last > count.saturating_sub(limit) {
                let first = last.saturating_sub(199).max(count.saturating_sub(limit) + 1);
                let answer = s.fetch_places(first, last, count, &format!("{gmail}{SENT_HEADERS}"))?;
                for items in answer.fetched().map(Item::list) {
                    let Some(message) = section(items, "HEADER").and_then(|h| MessageParser::default().parse_headers(h)) else { continue };
                    written.push(Written {
                        // Nobody can answer a message without an id, so its conversation does not matter.
                        thread: s.thread(items, &message).unwrap_or_default(),
                        to: [message.to(), message.cc(), message.bcc()].into_iter().flat_map(mime::addresses).map(|a| a.email).collect(),
                    });
                }
                last = first - 1;
            }
            Ok(written)
        })
    }

    fn update(&self, _: &str, updates: &[(String, EmailUpdate)]) -> Result<Vec<Outcome>> {
        let mut outcomes = Vec::with_capacity(updates.len());
        let result = self.with(|s| {
            // Where messages went that an earlier update moved.
            let mut moved: HashMap<&str, String> = HashMap::new();
            while outcomes.len() < updates.len() {
                // The same update to several messages of a folder takes only one command.
                let update = &updates[outcomes.len()].1;
                let mut ids: Vec<Id> = Vec::new();
                for (id, _) in updates[outcomes.len()..].iter().take_while(|(_, u)| u == update).take(300) {
                    let id = Id::parse(moved.get(id.as_str()).unwrap_or(id));
                    match id {
                        Some(id) if ids.iter().all(|i| *i != id && (&i.folder, i.validity) == (&id.folder, id.validity)) => ids.push(id),
                        _ => break,
                    }
                }
                if ids.is_empty() {
                    outcomes.push(Outcome::Rejected("unknown message".into()));
                    continue;
                }
                let done = match s.apply(&ids, update) {
                    Err(Error::Protocol(why)) => vec![Outcome::Rejected(why); ids.len()],
                    other => other?,
                };
                for outcome in done {
                    if let Outcome::Moved(to) = &outcome {
                        moved.insert(&updates[outcomes.len()].0, to.clone());
                    }
                    outcomes.push(outcome);
                }
            }
            Ok(())
        });
        match result {
            // What was done before the connection broke must not be forgotten.
            Err(_) if !outcomes.is_empty() => outcomes.resize(updates.len(), Outcome::Later),
            other => other?,
        }
        Ok(outcomes)
    }

    fn identities(&self, _: &str) -> Result<Vec<Identity>> {
        if self.smtp.is_none() {
            return Ok(Vec::new());
        }
        let mut name = lock(&self.name);
        if name.is_none() {
            *name = Some(self.with(|s| {
                let Some(sent) = s.folder(Role::Sent) else { return Ok(String::new()) };
                let count = s.select(&sent)?.count;
                if count == 0 {
                    return Ok(String::new());
                }
                let answer = s.fetch_places(count, count, count, "BODY.PEEK[HEADER.FIELDS (FROM)]")?;
                let newest = answer.fetched().find_map(|item| section(item.list(), "HEADER"));
                let newest = newest.and_then(|header| MessageParser::default().parse_headers(header));
                Ok(newest.and_then(|m| Some(m.from()?.first()?.name()?.to_string())).unwrap_or_default())
            })?);
        }
        Ok(vec![Identity { id: "1".into(), name: name.clone().unwrap_or_default(), email: self.address.clone() }])
    }

    fn send(&self, _: &str, mail: &Outgoing, _drafts: &str, sent: &str, retry: bool) -> Result<Outcome> {
        let delivered = lock(&self.delivered).contains(&mail.message_id);
        if retry && !delivered && self.with(|s| s.has_message(sent, &mail.message_id))? {
            return Ok(Outcome::Done);
        }
        let date = SystemTime::now();
        if !delivered {
            let message = match smtp::message(mail, date, false) {
                Ok(message) => message,
                Err(why) => return Ok(Outcome::Rejected(why)),
            };
            match smtp::send(self.smtp()?, &message)? {
                Outcome::Done => {}
                other => return Ok(other),
            }
            lock(&self.delivered).insert(mail.message_id.clone());
        }
        // From here on it must not be sent again, only put in Sent.
        self.with(|s| {
            // Gmail does this itself, and so do some others.
            if !s.gmail && !s.has_message(sent, &mail.message_id)? {
                let copy = smtp::message(mail, date, true).map_err(Error::Protocol)?.formatted();
                match s.connection.run_with(&format!("APPEND {} (\\Seen) {{{}}}", quote(sent)?, copy.len()), &copy) {
                    Ok(_) | Err(Error::Protocol(_)) => {} // it was sent all the same
                    Err(e) => return Err(e),
                }
            }
            if let Some(id) = mail.answers.as_deref().and_then(Id::parse)
                && s.enter(&id.folder).is_ok_and(|validity| validity == id.validity)
            {
                let _ = s.store(&id.uid.to_string(), "+FLAGS.SILENT (\\Answered)");
            }
            Ok(())
        })?;
        lock(&self.delivered).remove(&mail.message_id);
        Ok(Outcome::Done)
    }

    fn draft_ids(&self, _: &str, drafts: &str) -> Result<Vec<String>> {
        self.with(|s| {
            let mut uids = s.search(drafts, "UNDELETED")?;
            uids.sort_unstable_by(|a, b| b.cmp(a));
            uids.dedup();
            let validity = s.enter(drafts)?;
            Ok(uids.into_iter().map(|uid| Id { uid, validity, gmail: 0, folder: drafts.into() }.to_string()).collect())
        })
    }

    fn read_drafts(&self, _: &str, ids: &[String]) -> Result<Vec<StoredDraft>> {
        self.with(|s| {
            let ids: Vec<Id> = ids.iter().filter_map(|id| Id::parse(id)).collect();
            let Some(folder) = ids.first().map(|id| id.folder.clone()) else { return Ok(Vec::new()) };
            let validity = s.enter(&folder)?;
            let uids: Vec<u32> = ids.iter().filter(|id| id.folder == folder && id.validity == validity).map(|id| id.uid).collect();
            let mut drafts = Vec::new();
            for (uid, email, parts) in s.read(&folder, &uids, false)? {
                let body = s.body(&folder, uid, &parts)?;
                let got = s.fetch(&folder, &[uid], "BODY.PEEK[HEADER.FIELDS (FROM BCC IN-REPLY-TO)]")?;
                let header = got.get(&uid).and_then(|items| section(items, "HEADER")).unwrap_or_default();
                let header = MessageParser::default().parse_headers(header);
                let is_text = |p: &&Part| !p.attached && matches!(p.kind.as_str(), "text/plain" | "text/html");
                drafts.push(StoredDraft {
                    id: Id { uid, validity, gmail: 0, folder: folder.clone() }.to_string(),
                    message_id: body.envelope.message_id.first().cloned().unwrap_or_default(),
                    from: Address { name: email.from_name, email: email.from_address },
                    to: body.envelope.to,
                    cc: body.envelope.cc,
                    bcc: header.as_ref().map(|h| mime::addresses(h.bcc())).unwrap_or_default(),
                    subject: email.subject,
                    text: body.text,
                    html: body.html,
                    files: parts.iter().filter(|p| !is_text(p)).map(Part::attachment).collect(),
                    in_reply_to: header.iter().flat_map(|h| h.in_reply_to().iter().flat_map(|l| l.iter()).map(Into::into).collect::<Vec<String>>()).collect(),
                    references: body.envelope.references,
                    saved_at: email.received_at,
                    cut: parts.iter().filter(is_text).any(|p| p.size() >= MOST_TEXT as u64),
                });
            }
            Ok(drafts)
        })
    }

    fn store_draft(&self, _: &str, mail: &Outgoing, drafts: &str) -> Result<String> {
        let message = smtp::message(mail, SystemTime::now(), true).map_err(Error::Protocol)?.formatted();
        self.with(|s| {
            let answer = s.connection.run_with(&format!("APPEND {} (\\Draft \\Seen) {{{}}}", quote(drafts)?, message.len()), &message)?;
            let place = answer.code("APPENDUID").and_then(|code| code.split_once(' '));
            let id = match place.and_then(|(validity, uid)| Some((validity.parse().ok()?, uid.trim().parse().ok()?))) {
                Some((validity, uid)) => Some(Id { uid, validity, gmail: 0, folder: drafts.into() }),
                None => s.newest_with(drafts, &mail.message_id)?,
            };
            id.map(|id| id.to_string()).ok_or_else(|| Error::Protocol("the server did not keep the draft".into()))
        })
    }

    fn remove_drafts(&self, _: &str, ids: &[String]) -> Result<()> {
        let mut folders: BTreeMap<(String, u32), Vec<Id>> = BTreeMap::new();
        for id in ids.iter().filter_map(|id| Id::parse(id)) {
            folders.entry((id.folder.clone(), id.validity)).or_default().push(id);
        }
        self.with(|s| {
            for ((folder, validity), ids) in &folders {
                if s.enter(folder)? != *validity {
                    continue;
                }
                let set = |ids: &[Id]| sets(&ids.iter().map(|id| id.uid).collect::<Vec<_>>()).join(",");
                match s.folder(Role::Trash).filter(|trash| s.gmail && trash != folder) {
                    // Gmail only deletes for good what is in the trash. Elsewhere it can end up in the archive.
                    Some(trash) => {
                        let moved = s.move_to(ids, &set(ids), &trash)?;
                        let there: Vec<Id> = moved.iter().filter_map(|o| if let Outcome::Moved(id) = o { Id::parse(id) } else { None }).collect();
                        if there.first().is_some_and(|id| s.enter(&trash).is_ok_and(|validity| validity == id.validity)) {
                            s.expunge(&set(&there))?;
                        }
                    }
                    None => s.expunge(&set(ids))?,
                }
            }
            Ok(())
        })
    }
}

impl Session {
    fn body(&mut self, folder: &str, uid: u32, parts: &[Part]) -> Result<Body> {
        let shown: Vec<&Part> = parts.iter().filter(|p| !p.attached && matches!(p.kind.as_str(), "text/plain" | "text/html")).collect();
        let mut what = REPLY_HEADERS.to_string();
        for part in &shown {
            what.push_str(&format!(" BODY.PEEK[{}]<0.{MOST_TEXT}>", part.section));
        }
        let got = self.fetch(folder, &[uid], &what)?;
        let items = got.get(&uid).map(Vec::as_slice).unwrap_or_default();
        let text = |html: bool| {
            let parts = shown.iter().filter(|p| p.is_html() == html);
            let texts: Vec<_> = parts.filter_map(|p| Some(p.read(section(items, &p.section)?))).collect();
            (!texts.is_empty()).then(|| texts.join("\n"))
        };
        let message = section(items, "HEADER").and_then(|header| MessageParser::default().parse_headers(header));
        let envelope = message.map(|m| Envelope {
            reply_to: mime::addresses(m.reply_to()),
            to: mime::addresses(m.to()),
            cc: mime::addresses(m.cc()),
            message_id: m.message_id().map(Into::into).into_iter().collect(),
            references: m.references().iter().flat_map(|l| l.iter()).map(Into::into).collect(),
            unsubscribe: {
                let header = |name: &str| m.headers().all(name).next().map(|h| String::from_utf8_lossy(h.raw_value()).into_owned()).unwrap_or_default();
                unsubscribe::find(&header("List-Unsubscribe"), &header("List-Unsubscribe-Post"))
            },
            attachments: Vec::new(),
            calendar: None,
        });
        let attachments = parts.iter().filter(|p| p.attached).map(Part::attachment).collect();
        Ok(Body { text: text(false), html: text(true), envelope: Envelope { attachments, ..envelope.unwrap_or_default() } })
    }
}

impl Server for ImapBackend {
    fn accounts(&self) -> &[RemoteAccount] {
        &self.accounts
    }

    fn check_sending(&self) -> Result<()> {
        if self.smtp.is_some() {
            let _ = self.smtp()?.quit();
        }
        Ok(())
    }

    fn listen(&self) -> Result<Box<dyn Listen>> {
        let mut connection = self.sign_in()?;
        connection.run("SELECT \"INBOX\"")?;
        Ok(Box::new(Listener(connection)))
    }
}

/// A second connection, which only waits for changes in the inbox.
struct Listener(Connection);

impl Listen for Listener {
    fn next(&mut self) -> Result<()> {
        loop {
            let changed = if self.0.can("IDLE") {
                // Phones lose connections without noticing, so look now and then.
                self.0.idle(Duration::from_secs(300))?
            } else {
                std::thread::sleep(Duration::from_secs(120));
                self.0.poll()?
            };
            if changed {
                return Ok(());
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids_survive_any_folder_name() {
        let id = Id { uid: 7, validity: 9, gmail: 0, folder: "INBOX.a.b".into() };
        assert_eq!(Id::parse(&id.to_string()), Some(id));
        assert!(Id::parse("e1").is_none() && Id::parse("1.2.x.y").is_none());
    }

    fn folders(list: &[u8], gmail: bool) -> (Vec<(String, Option<Role>)>, bool) {
        let lines: Vec<_> = list.split(|b| *b == b'\n').map(wire::items).collect();
        let (folders, gmail) = read_folders(lines.iter().map(|l| &l[..]), gmail);
        (folders.into_iter().map(|f| (f.name, f.role)).collect(), gmail)
    }

    #[test]
    fn finds_the_special_folders() {
        let (german, _) = folders(
            b"() \".\" INBOX\n() \".\" INBOX.Entw&APw-rfe\n() \".\" INBOX.Papierkorb\n() \".\" INBOX.A.Spam\n(\\Noselect) \".\" Sent\n() \".\" \"R&-D\"",
            false,
        );
        assert_eq!(german, [
            ("INBOX".into(), Some(Role::Inbox)), ("Entwürfe".into(), Some(Role::Drafts)), ("Papierkorb".into(), Some(Role::Trash)),
            ("A / Spam".into(), None), ("R&D".into(), None),
        ]);
        // What the server says wins over the name.
        let (marked, _) = folders(b"() \"/\" Sent\n(\\Sent) \"/\" Verschickt\n(\\All) \"/\" Everything", false);
        assert_eq!(marked, [("Sent".into(), None), ("Verschickt".into(), Some(Role::Sent))]);
        let (google, gmail) = folders(b"() \"/\" INBOX\n(\\Noselect) \"/\" \"[Gmail]\"\n(\\All) \"/\" \"[Gmail]/Alle Nachrichten\"", true);
        assert!(gmail);
        assert_eq!(google[1], ("Alle Nachrichten".into(), Some(Role::Archive)));
        assert!(!folders(b"() \"/\" INBOX", true).1); // All Mail is hidden in Gmail's settings
        assert_eq!((decode_name("a&"), decode_name("&!!-"), decode_name("&U,BTFw-")), ("a&".into(), "&!!-".into(), "台北".into()));
    }
}
