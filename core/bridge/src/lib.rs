//! What the Kotlin and Swift apps see of the mail engine.
//! Calls that use the network block, so the apps make them on a background thread.

use hauspost_core as core;
use std::collections::HashMap;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

uniffi::setup_scaffolding!();

#[derive(Debug, thiserror::Error, uniffi::Error)]
pub enum MailError {
    #[error("no mail server found")]
    ServerNotFound,
    #[error("sign-in refused")]
    AuthFailed,
    #[error("connection is not encrypted")]
    Insecure,
    #[error("offline: {detail}")]
    Offline { detail: String },
    #[error("not an email address: {detail}")]
    BadAddress { detail: String },
    #[error("no recipient")]
    NoRecipient,
    #[error("too large")]
    TooLarge,
    /// The user said no on the page of the provider, or only allowed a part.
    #[error("access was not allowed")]
    NotAllowed,
    #[error("{detail}")]
    Other { detail: String },
}

impl From<core::Error> for MailError {
    fn from(e: core::Error) -> Self {
        match e {
            core::Error::ServerNotFound(_) => MailError::ServerNotFound,
            core::Error::AuthFailed => MailError::AuthFailed,
            core::Error::NotAllowed => MailError::NotAllowed,
            core::Error::Insecure(_) => MailError::Insecure,
            core::Error::BadAddress(detail) => MailError::BadAddress { detail },
            core::Error::NoRecipient => MailError::NoRecipient,
            core::Error::TooLarge(_) => MailError::TooLarge,
            core::Error::Offline(detail) => MailError::Offline { detail },
            e => MailError::Other { detail: e.to_string() },
        }
    }
}

type Result<T> = std::result::Result<T, MailError>;

#[derive(uniffi::Record)]
pub struct Account {
    pub id: i64,
    pub name: String,
    pub username: String,
    /// False for a shared mailbox.
    pub personal: bool,
    /// A position in the palette of the app.
    pub color: u8,
    pub in_unified: bool,
    /// Whether Updates and Promotions are kept apart.
    #[uniffi(default = true)]
    pub sorting: bool,
    /// Whether what matters is told apart from the rest.
    #[uniffi(default = true)]
    pub priority: bool,
    /// The name that recipients see. Empty for the one the server has.
    #[uniffi(default = "")]
    pub sender_name: String,
    #[uniffi(default = "")]
    pub signature: String,
}

/// A group of the inbox.
#[derive(Clone, Copy, uniffi::Enum)]
pub enum Category {
    Primary,
    Updates,
    Promotions,
}

impl From<core::Category> for Category {
    fn from(c: core::Category) -> Self {
        match c {
            core::Category::Primary => Category::Primary,
            core::Category::Updates => Category::Updates,
            core::Category::Promotions => Category::Promotions,
        }
    }
}

impl From<Category> for core::Category {
    fn from(c: Category) -> Self {
        match c {
            Category::Primary => core::Category::Primary,
            Category::Updates => core::Category::Updates,
            Category::Promotions => core::Category::Promotions,
        }
    }
}

/// The group of an open conversation.
#[derive(uniffi::Record)]
pub struct Sorting {
    pub category: Category,
    /// The address whose mail the user can put elsewhere.
    pub sender: String,
    /// Where they have put it. Null when that is left to the app.
    pub rule: Option<Category>,
}

/// An account found while signing in, which the user can choose to add.
#[derive(Clone, uniffi::Record)]
pub struct FoundAccount {
    pub remote_id: String,
    pub name: String,
    pub personal: bool,
}

#[derive(uniffi::Record)]
pub struct InboxRow {
    pub account: i64,
    pub thread: String,
    /// The sender's name, or their address when there is no name.
    pub sender: String,
    pub address: String,
    pub subject: String,
    pub preview: String,
    pub received_at: i64,
    pub flagged: bool,
    pub has_attachment: bool,
    pub messages: u32,
    /// The server's spam filter was not sure about it.
    pub possible_spam: bool,
}

impl From<core::InboxRow> for InboxRow {
    fn from(r: core::InboxRow) -> Self {
        InboxRow {
            account: r.account,
            thread: r.thread,
            sender: if r.from_name.is_empty() { r.from_address.clone() } else { r.from_name },
            address: r.from_address,
            subject: r.subject,
            preview: r.preview,
            received_at: r.received_at,
            flagged: r.flagged,
            has_attachment: r.has_attachment,
            messages: r.messages,
            possible_spam: r.possible_spam,
        }
    }
}

#[derive(uniffi::Record)]
pub struct Message {
    pub id: String,
    pub sender: String,
    pub address: String,
    /// Written from an address of this account.
    pub mine: bool,
    /// Names of the people it was sent to. Empty until it has been downloaded.
    pub recipients: String,
    /// Whether anyone else would get an answer to all.
    pub to_others: bool,
    pub possible_spam: bool,
    pub subject: String,
    pub preview: String,
    pub received_at: i64,
    pub loaded: bool,
    pub text: Option<String>,
    pub html: Option<String>,
    /// How to get no more of this mail.
    #[uniffi(default = None)]
    pub unsubscribe: Option<Unsubscribe>,
    #[uniffi(default = false)]
    pub has_attachment: bool,
    /// Empty until it has been downloaded.
    #[uniffi(default = [])]
    pub attachments: Vec<Attachment>,
    /// Pictures from this sender are always loaded. Never set for what may be spam.
    #[uniffi(default = false)]
    pub show_images: bool,
    /// Never set for what may be spam.
    #[uniffi(default = None)]
    pub invitation: Option<Invitation>,
}

/// What the user says to an invitation.
#[derive(Clone, Copy, uniffi::Enum)]
pub enum Answer {
    Yes,
    Maybe,
    No,
}

impl From<core::Answer> for Answer {
    fn from(a: core::Answer) -> Self {
        match a {
            core::Answer::Yes => Answer::Yes,
            core::Answer::Maybe => Answer::Maybe,
            core::Answer::No => Answer::No,
        }
    }
}

impl From<Answer> for core::Answer {
    fn from(a: Answer) -> Self {
        match a {
            Answer::Yes => core::Answer::Yes,
            Answer::Maybe => core::Answer::Maybe,
            Answer::No => core::Answer::No,
        }
    }
}

/// What a message about an event is for.
#[derive(Clone, Copy, uniffi::Enum)]
pub enum Purpose {
    /// Asks whether the user comes.
    Request,
    /// Tells of an event without asking, such as a booking.
    Notice,
    Cancelled,
    /// Somebody answers an invitation. `answer` is theirs.
    Answer,
    /// Somebody would like another time.
    Counter,
}

/// An event that a message tells of.
#[derive(uniffi::Record)]
pub struct Invitation {
    pub purpose: Purpose,
    pub title: String,
    pub place: String,
    pub notes: String,
    /// In milliseconds since 1970. For whole days, the first moment in UTC.
    pub start: i64,
    /// The moment after its end.
    pub end: i64,
    pub all_day: bool,
    /// How it repeats, as calendars write it, such as `FREQ=WEEKLY`. Empty if it does not.
    pub rule: String,
    /// The name of who invited, or the address.
    pub organizer: String,
    /// The user is the one.
    pub organized: bool,
    pub invited: u32,
    pub answer: Option<Answer>,
    /// It asks for an answer, and it is not too late.
    pub can_answer: bool,
    /// Another message of the conversation changed it.
    pub outdated: bool,
}

impl From<core::Invitation> for Invitation {
    fn from(i: core::Invitation) -> Self {
        let e = i.event;
        let theirs = e.people.first().and_then(|p| p.answer);
        Invitation {
            purpose: match e.purpose {
                core::Purpose::Request => Purpose::Request,
                core::Purpose::Notice => Purpose::Notice,
                core::Purpose::Cancelled => Purpose::Cancelled,
                core::Purpose::Answer => Purpose::Answer,
                core::Purpose::Counter => Purpose::Counter,
            },
            answer: if e.purpose == core::Purpose::Answer { theirs } else { i.answer }.map(Into::into),
            title: e.title,
            place: e.place,
            notes: e.notes,
            start: e.start,
            end: e.end,
            all_day: e.all_day,
            rule: e.rule,
            organizer: e.organizer.map(|o| if o.name.is_empty() { o.email } else { o.name }).unwrap_or_default(),
            organized: i.organized,
            invited: e.people.len() as u32,
            can_answer: i.can_answer,
            outdated: i.outdated,
        }
    }
}

#[derive(uniffi::Record)]
pub struct Attachment {
    /// Safe to use for a file.
    pub name: String,
    /// Such as `application/pdf`.
    pub kind: String,
    /// In bytes, and only roughly for some servers.
    pub size: u64,
}

/// How many conversations of each account a search shows. The app has the same number, to say so.
const MOST_FOUND: u32 = 200;

/// A place to look at mail in, or to move it to. All but `Own` are of every account.
#[derive(Clone, uniffi::Enum)]
pub enum Folder {
    Inbox,
    Sent,
    Archive,
    Trash,
    Spam,
    /// One that the user made.
    Own { account: i64, mailbox: String },
}

impl From<Folder> for core::Folder {
    fn from(f: Folder) -> Self {
        let role = match f {
            Folder::Own { account, mailbox } => return core::Folder::Own { account, mailbox },
            Folder::Inbox => core::Role::Inbox,
            Folder::Sent => core::Role::Sent,
            Folder::Archive => core::Role::Archive,
            Folder::Trash => core::Role::Trash,
            Folder::Spam => core::Role::Junk,
        };
        core::Folder::Role(role)
    }
}

/// A folder that the user made.
#[derive(uniffi::Record)]
pub struct OwnFolder {
    pub account: i64,
    pub mailbox: String,
    pub name: String,
    /// How many of the folders before it this one is in.
    pub depth: u32,
}

/// A conversation with mail that was searched for or is in a folder.
#[derive(uniffi::Record)]
pub struct Found {
    pub row: InboxRow,
    pub seen: bool,
}

/// A conversation that is not in the inbox until a time, in milliseconds since 1970.
#[derive(uniffi::Record)]
pub struct Snoozed {
    pub row: InboxRow,
    pub seen: bool,
    pub until: i64,
}

#[derive(uniffi::Enum)]
pub enum Unsubscribe {
    /// `unsubscribe` does it. `to` is the server or the address that will hear of it, and `page` a web page to try
    /// when that fails.
    Ask { to: String, page: Option<String> },
    /// The user has to do it on a web page.
    Page { to: String, page: String },
}

impl From<core::Unsubscribe> for Unsubscribe {
    fn from(u: core::Unsubscribe) -> Self {
        let host = |page: &str| url::Url::parse(page).ok().and_then(|u| u.host_str().map(Into::into)).unwrap_or_default();
        match u {
            core::Unsubscribe::OneClick { url } => Unsubscribe::Ask { to: host(&url), page: Some(url) },
            core::Unsubscribe::Mail { to, .. } => Unsubscribe::Ask { to, page: None },
            core::Unsubscribe::Page { url } => Unsubscribe::Page { to: host(&url), page: url },
        }
    }
}

/// An address the user can write from.
#[derive(uniffi::Record)]
pub struct Sender {
    pub account: i64,
    pub identity: String,
    pub email: String,
    /// The name of the person that the server has.
    #[uniffi(default = "")]
    pub name: String,
}

/// A file attached to a draft.
#[derive(uniffi::Record)]
pub struct DraftFile {
    pub id: i64,
    pub name: String,
    pub kind: String,
    pub size: u64,
}

impl From<core::DraftFile> for DraftFile {
    fn from(f: core::DraftFile) -> Self {
        DraftFile { id: f.id, name: f.name, kind: f.kind, size: f.size }
    }
}

/// A way that text looks.
#[derive(Clone, uniffi::Enum)]
pub enum Style {
    /// To this address: http, https or mailto.
    Link { to: String },
    Bold,
    Italic,
    Underline,
    Strike,
}

/// The formatting of a part of a text. Positions count UTF-16 units, as strings do in Kotlin and in `NSString`.
#[derive(Clone, uniffi::Record)]
pub struct Span {
    pub start: u32,
    pub end: u32,
    pub style: Style,
}

impl From<core::Span> for Span {
    fn from(s: core::Span) -> Self {
        let style = match s.style {
            core::Style::Link(to) => Style::Link { to },
            core::Style::Bold => Style::Bold,
            core::Style::Italic => Style::Italic,
            core::Style::Underline => Style::Underline,
            core::Style::Strike => Style::Strike,
        };
        Span { start: s.start, end: s.end, style }
    }
}

impl From<Span> for core::Span {
    fn from(s: Span) -> Self {
        let style = match s.style {
            Style::Link { to } => core::Style::Link(to),
            Style::Bold => core::Style::Bold,
            Style::Italic => core::Style::Italic,
            Style::Underline => core::Style::Underline,
            Style::Strike => core::Style::Strike,
        };
        core::Span { start: s.start, end: s.end, style }
    }
}

/// A message being written, or waiting to be sent.
#[derive(uniffi::Record)]
pub struct Draft {
    pub id: i64,
    pub account: i64,
    pub identity: String,
    pub to: String,
    pub cc: String,
    pub bcc: String,
    pub subject: String,
    pub body: String,
    /// The line above the quoted message.
    pub quote_intro: String,
    pub quote: String,
    /// The quote is a message passed on, not one being answered.
    pub forwarded: bool,
    /// Changed by `attach` and `detach`, never by saving the draft.
    pub files: Vec<DraftFile>,
    /// Other mail programs show it too. Saving the draft does not change this, nor the next.
    pub on_server: bool,
    /// Another program wrote it with more formatting than is here. The rest is lost when it is changed.
    pub formatted: bool,
    pub updated_at: i64,
    pub waiting: bool,
    /// Why it was not sent.
    pub error: Option<String>,
    /// When it goes out, in milliseconds since 1970, while it is waiting for that. Saving the draft does not change this.
    #[uniffi(default = None)]
    pub send_at: Option<i64>,
    /// The formatting of the body. Lists are lines that begin with `• ` or `1. `.
    #[uniffi(default = [])]
    pub styles: Vec<Span>,
    /// The quote is sent with its layout, of which `quote` is only the text. Saving the draft does not change this.
    #[uniffi(default = false)]
    pub quote_formatted: bool,
}

impl From<core::Draft> for Draft {
    fn from(d: core::Draft) -> Self {
        Draft {
            id: d.id,
            account: d.account,
            identity: d.identity,
            to: d.to,
            cc: d.cc,
            bcc: d.bcc,
            subject: d.subject,
            body: d.body,
            quote_intro: d.quote_intro,
            quote: d.quote,
            forwarded: d.forwarded,
            files: d.files.into_iter().map(Into::into).collect(),
            on_server: d.on_server,
            formatted: d.formatted,
            updated_at: d.updated_at,
            waiting: d.state == core::DraftState::Waiting,
            send_at: d.send_at,
            error: d.error,
            styles: d.styles.into_iter().map(Into::into).collect(),
            quote_formatted: d.quote_formatted,
        }
    }
}

impl From<Draft> for core::Draft {
    fn from(d: Draft) -> Self {
        core::Draft {
            id: d.id,
            account: d.account,
            identity: d.identity,
            to: d.to,
            cc: d.cc,
            bcc: d.bcc,
            subject: d.subject,
            body: d.body,
            quote_intro: d.quote_intro,
            quote: d.quote,
            forwarded: d.forwarded,
            files: Vec::new(), // saving does not look at them
            on_server: d.on_server,
            formatted: d.formatted,
            updated_at: d.updated_at,
            state: if d.waiting { core::DraftState::Waiting } else { core::DraftState::Writing },
            send_at: d.send_at,
            error: d.error,
            styles: d.styles.into_iter().map(Into::into).collect(),
            quote_formatted: d.quote_formatted,
        }
    }
}

/// Writes the line above a quoted message in the user's language.
#[uniffi::export(with_foreign)]
pub trait QuoteIntro: Send + Sync {
    fn line(&self, name: String, at: i64) -> String;
    /// What stands above a message that is passed on, in several lines.
    fn forwarded(&self, from: String, at: i64, subject: String, to: String) -> String;
}

/// Passwords, kept by the app in the Android Keystore or the Mac Keychain.
#[uniffi::export(with_foreign)]
pub trait Secrets: Send + Sync {
    fn load(&self, key: String) -> Option<String>;
    fn save(&self, key: String, secret: String);
    fn remove(&self, key: String);
}

#[derive(uniffi::Object)]
pub struct Undo(core::Undo);

#[uniffi::export]
impl Undo {
    /// Nothing was done.
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

/// New mail in one conversation, to notify the user of.
#[derive(uniffi::Record)]
pub struct Notice {
    pub account: i64,
    pub thread: String,
    pub sender: String,
    pub address: String,
    pub subject: String,
    pub preview: String,
    /// Seconds since 1970.
    pub received_at: i64,
    pub possible_spam: bool,
    /// How many of its messages are new.
    pub messages: u32,
    /// Something arrived since `notices` was last called.
    pub alert: bool,
    pub category: Category,
    /// Whether it matters. Null until the model has read it.
    pub priority: Option<bool>,
    /// The user had snoozed it, so it is back rather than new.
    pub is_back: bool,
}

/// An open connection on which the server reports changes.
#[derive(uniffi::Object)]
pub struct Listener(i64, Mutex<Box<dyn core::Listen>>);

#[uniffi::export]
impl Listener {
    /// Returns when something changed, which can take hours. After an error, listen anew.
    pub fn next(&self) -> Result<()> {
        let result = self.1.lock().unwrap_or_else(PoisonError::into_inner).next();
        let what = result.as_ref().map_or_else(ToString::to_string, |()| "the server reports a change".into());
        core::log::write(&format!("listening for account {}: {what}", self.0));
        Ok(result?)
    }
}

/// A successful sign-in that has not been added to the app yet.
#[derive(uniffi::Object)]
pub struct SignIn {
    server: String,
    username: String,
    password: String,
    backend: Arc<dyn core::Server>,
}

#[uniffi::export]
impl SignIn {
    /// The name that was signed in with.
    pub fn username(&self) -> String {
        self.username.clone()
    }

    pub fn accounts(&self) -> Vec<FoundAccount> {
        let found = |a: &core::RemoteAccount| FoundAccount {
            remote_id: a.id.clone(),
            name: a.name.clone(),
            personal: a.personal,
        };
        self.backend.accounts().iter().map(found).collect()
    }
}

/// Tells what matters from the rest, with a model that runs on the phone.
#[derive(uniffi::Object)]
pub struct Priority {
    mail: Arc<Mail>,
    folder: std::path::PathBuf,
    model: Mutex<Option<core::priority::Priority>>,
}

#[uniffi::export]
impl Priority {
    #[uniffi::constructor]
    pub fn new(mail: Arc<Mail>, folder: String) -> Arc<Self> {
        Arc::new(Self { mail, folder: folder.into(), model: Mutex::default() })
    }

    /// In bytes.
    pub fn size(&self) -> u64 {
        core::priority::DOWNLOAD_SIZE
    }

    pub fn downloaded(&self) -> u64 {
        core::priority::downloaded(&self.folder)
    }

    /// Uses the network, for as long as it takes.
    pub fn download(&self) -> Result<()> {
        Ok(core::priority::download(&self.folder)?)
    }

    /// Also forgets what it learned.
    pub fn remove(&self) -> Result<()> {
        let mut model = self.model(); // nobody sorts meanwhile
        *model = None;
        core::priority::remove(&self.folder).map_err(|e| MailError::Other { detail: e.to_string() })?;
        Ok(self.mail.engine.forget_priority()?)
    }

    /// Gives back the memory. It opens again when needed.
    pub fn unload(&self) {
        *self.model() = None;
    }

    /// Whether `sort` has anything to do.
    pub fn waiting(&self) -> Result<bool> {
        self.mail.engine.take_old_choices(&self.folder)?;
        Ok(self.mail.engine.needs_priority()?)
    }

    /// Reads up to `limit` new messages, and puts what is unread where it belongs. Returns true while there is more to read.
    pub fn sort(&self, limit: u32) -> Result<bool> {
        let mut model = self.model();
        let opened = match &mut *model {
            Some(opened) => opened,
            none => none.insert(core::priority::Priority::open(&self.folder).map_err(|e| MailError::Other { detail: e.to_string() })?),
        };
        Ok(self.mail.engine.sort_by_priority(opened, limit)?)
    }
}

impl Priority {
    fn model(&self) -> std::sync::MutexGuard<'_, Option<core::priority::Priority>> {
        self.model.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// Starts the log for finding faults. Before this, nothing is written.
#[uniffi::export]
pub fn start_log(path: String) {
    let _ = core::log::start(path.as_ref()); // the app works without
}

#[uniffi::export]
pub fn write_log(text: String) {
    core::log::write(&text);
}

#[uniffi::export]
pub fn read_log() -> String {
    core::log::read()
}

#[uniffi::export]
pub fn clear_log() {
    core::log::clear();
    core::profile::clear();
}

/// Whether to measure how long things take. Off until this is called.
#[uniffi::export]
pub fn measure(on: bool) {
    core::profile::turn(on);
}

/// Adds something the app has measured itself. The name must not say anything about the mail.
#[uniffi::export]
pub fn measured(what: String, milliseconds: u32) {
    core::profile::record(&what, std::time::Duration::from_millis(milliseconds.into()));
}

/// A table of how long things took.
#[uniffi::export]
pub fn measurements() -> String {
    core::profile::report()
}

/// Writes someone the way an address field reads it: `Nora <nora@example.org>`.
#[uniffi::export]
pub fn format_address(name: String, address: String) -> String {
    core::Address { name, email: address }.to_string()
}

/// Finds the mail server for an address, or checks the server the user typed.
#[uniffi::export]
pub fn find_server(address: String, server: Option<String>) -> Result<String> {
    Ok(core::find_server(&address, server.as_deref())?.to_string())
}

/// Signs in, and makes sure that sending works too.
#[uniffi::export]
pub fn sign_in(address: String, server: String, username: String, password: String) -> Result<Arc<SignIn>> {
    let mut url = parse(&server)?;
    let mut username = username;
    // With IMAP, only the user knows the address. So that is the name, and the login goes along.
    if is_imap(&url) {
        url = core::with_login(&url, &address, &username);
        username = address;
    }
    let backend = connect(&url, &username, &password)?;
    backend.check_sending()?;
    Ok(Arc::new(SignIn { server: url.to_string(), username, password, backend }))
}

/// A sign-in that goes on in the browser. The app keeps it until the browser comes back.
#[derive(Clone, uniffi::Record)]
pub struct BrowserSignIn {
    /// The page to open.
    pub page: String,
    pub state: String,
    pub verifier: String,
    pub client: String,
    pub redirect: String,
    pub tokens: String,
}

/// Begins to sign in at Google. `client` is the name Google knows the app by, and `redirect` opens the app again.
#[uniffi::export]
pub fn start_google(client: String, redirect: String, address: String) -> Result<BrowserSignIn> {
    let s = core::oauth::start_google(&client, &redirect, &address)?;
    Ok(BrowserSignIn { page: s.page, state: s.state, verifier: s.verifier, client: s.client, redirect: s.redirect, tokens: s.tokens })
}

/// Signs in with what the browser came back with, `answer`. The account is the one that was chosen there.
#[uniffi::export]
pub fn finish_in_browser(started: BrowserSignIn, answer: String, server: String) -> Result<Arc<SignIn>> {
    let s = started;
    let started = core::oauth::Started { page: s.page, state: s.state, verifier: s.verifier, client: s.client, redirect: s.redirect, tokens: s.tokens };
    let granted = core::oauth::finish(&started, &answer)?;
    sign_in(granted.address.clone(), server, granted.address, granted.secret)
}

fn parse(server: &str) -> Result<url::Url> {
    url::Url::parse(server).map_err(|e| MailError::Other { detail: e.to_string() })
}

fn is_imap(server: &url::Url) -> bool {
    server.scheme().starts_with("imap")
}

fn connect(server: &url::Url, username: &str, password: &str) -> Result<Arc<dyn core::Server>> {
    if is_imap(server) {
        return Ok(Arc::new(core::ImapBackend::connect(server, username, password)?));
    }
    let login = core::Credentials::Basic { username: username.into(), password: password.into() };
    Ok(Arc::new(core::JmapBackend::connect(server, &login)?))
}

/// What is new, in the lists it belongs to.
#[derive(Default, uniffi::Record)]
pub struct NewMail {
    /// Primary, or only what matters in it.
    pub rows: Vec<InboxRow>,
    pub count: u32,
    /// The rest of Primary.
    pub other: Vec<InboxRow>,
    pub other_count: u32,
    pub updates: u32,
    pub promotions: u32,
    /// The newest few who wrote there.
    pub updates_from: Vec<String>,
    pub promotions_from: Vec<String>,
    pub group: Vec<InboxRow>,
}

fn half(priority: bool) -> core::Section {
    if priority { core::Section::Priority } else { core::Section::Other }
}

fn key(server: &str, username: &str) -> String {
    format!("{username} {server}")
}

#[derive(uniffi::Object)]
pub struct Mail {
    engine: core::Engine,
    secrets: Arc<dyn Secrets>,
    /// Open connections, by login.
    connections: Mutex<HashMap<String, Arc<dyn core::Server>>>,
}

impl Mail {
    fn backend(&self, account: i64) -> Result<Arc<dyn core::Server>> {
        let account = self.engine.accounts()?.into_iter().find(|a| a.id == account);
        let account = account.ok_or_else(|| MailError::Other { detail: "unknown account".into() })?;
        let key = key(&account.session_url, &account.username);
        if let Some(open) = self.connections().get(&key) {
            return Ok(open.clone());
        }
        let password = self.secrets.load(key.clone()).ok_or(MailError::AuthFailed)?;
        let backend = connect(&parse(&account.session_url)?, &account.username, &password)?;
        self.connections().insert(key, backend.clone());
        Ok(backend)
    }

    fn with_backend<T>(&self, account: i64, work: impl FnOnce(&dyn core::Backend) -> core::Result<T>) -> Result<T> {
        let backend = self.backend(account)?;
        let result = work(&*backend);
        if matches!(result, Err(core::Error::AuthFailed)) {
            self.connections().clear(); // sign in afresh next time
        }
        Ok(result?)
    }

    fn connections(&self) -> std::sync::MutexGuard<'_, HashMap<String, Arc<dyn core::Server>>> {
        self.connections.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

#[uniffi::export]
impl Mail {
    #[uniffi::constructor]
    pub fn open(path: String, secrets: Arc<dyn Secrets>) -> Result<Arc<Self>> {
        let engine = core::Engine::open(path.as_ref())?;
        Ok(Arc::new(Self { engine, secrets, connections: Mutex::default() }))
    }

    /// Adds one of the accounts a sign-in found and returns its id.
    pub fn add_account(
        &self,
        sign_in: &SignIn,
        remote_id: String,
        name: String,
        color: u8,
        in_unified: bool,
    ) -> Result<i64> {
        let remote = sign_in.backend.accounts().iter().find(|a| a.id == remote_id);
        let remote = remote.ok_or_else(|| MailError::Other { detail: "unknown account".into() })?;
        let key = key(&sign_in.server, &sign_in.username);
        self.secrets.save(key.clone(), sign_in.password.clone());
        self.connections().insert(key, sign_in.backend.clone());
        let id = self.engine.add_account(&sign_in.server, &sign_in.username, remote)?;
        self.engine.update_account(id, &name, color, in_unified)?;
        Ok(id)
    }

    /// Uses a new sign-in for an account that is here already, and returns its id. Null when there is none for this login.
    pub fn renew(&self, sign_in: &SignIn) -> Result<Option<i64>> {
        let key = key(&sign_in.server, &sign_in.username).to_lowercase();
        let same = |a: &core::Account| self::key(&a.session_url, &a.username).to_lowercase() == key;
        let Some(account) = self.engine.accounts()?.into_iter().find(same) else { return Ok(None) };
        let key = self::key(&account.session_url, &account.username);
        self.secrets.save(key.clone(), sign_in.password.clone());
        self.connections().insert(key, sign_in.backend.clone());
        Ok(Some(account.id))
    }

    /// Changes how an account appears. The server keeps its own name for it.
    pub fn update_account(&self, id: i64, name: String, color: u8, in_unified: bool) -> Result<()> {
        Ok(self.engine.update_account(id, &name, color, in_unified)?)
    }

    /// The name that recipients see, or an empty one for that of the server, and what stands below new messages.
    pub fn set_writing(&self, account: i64, sender_name: String, signature: String) -> Result<()> {
        Ok(self.engine.set_writing(account, &sender_name, &signature)?)
    }

    /// Whether Updates and Promotions are kept apart from the other new mail of an account.
    pub fn set_sorting(&self, account: i64, on: bool) -> Result<()> {
        Ok(self.engine.set_sorting(account, on)?)
    }

    /// The groups that are kept apart from Primary.
    pub fn categories(&self) -> Result<Vec<Category>> {
        Ok(self.engine.categories()?.into_iter().map(Into::into).collect())
    }

    /// Keeps a group apart or not. When not, its mail is in Primary.
    pub fn show_category(&self, category: Category, on: bool) -> Result<()> {
        Ok(self.engine.show_category(category.into(), on)?)
    }

    /// Always puts mail from an address in one group. Null leaves it to the app again.
    pub fn sort_sender(&self, address: String, category: Option<Category>) -> Result<()> {
        Ok(self.engine.sort_sender(&address, category.map(Into::into))?)
    }

    /// Null when the account is not sorted, or when there is nobody but the user in the conversation.
    pub fn sorting(&self, account: i64, thread: String) -> Result<Option<Sorting>> {
        let sorting = |s: core::Sorting| Sorting { category: s.category.into(), sender: s.sender, rule: s.rule.map(Into::into) };
        Ok(self.engine.sorting(account, &thread)?.map(sorting))
    }

    /// Removes an account from this device, and its password once no account needs it.
    pub fn remove_account(&self, id: i64) -> Result<()> {
        let accounts = self.engine.accounts()?;
        self.engine.remove_account(id)?;
        let key_of = |a: &core::Account| key(&a.session_url, &a.username);
        if let Some(gone) = accounts.iter().find(|a| a.id == id).map(key_of)
            && !accounts.iter().any(|a| a.id != id && key_of(a) == gone)
        {
            self.connections().remove(&gone);
            self.secrets.remove(gone);
        }
        Ok(())
    }

    pub fn accounts(&self) -> Result<Vec<Account>> {
        let account = |a: core::Account| Account {
            id: a.id,
            name: a.name,
            username: a.username,
            personal: a.personal,
            color: a.color,
            in_unified: a.in_unified,
            sorting: a.sorting,
            priority: a.priority,
            sender_name: a.sender_name,
            signature: a.signature,
        };
        Ok(self.engine.accounts()?.into_iter().map(account).collect())
    }

    /// Conversations of these accounts, or of the unified inbox when there are none. New ones are
    /// those in Primary; for the other groups there is `new_mail`.
    pub fn inbox(&self, accounts: Vec<i64>, seen: bool, offset: u32, limit: u32) -> Result<Vec<InboxRow>> {
        let section = if seen { core::Section::Seen } else { core::Section::New };
        Ok(self.engine.inbox(accounts, section, offset, limit)?.into_iter().map(Into::into).collect())
    }

    /// When each conversation that `inbox` or `seen_by` lists as read was received, in seconds since 1970, in the same
    /// order. `priority` is null when mail is not sorted that way.
    pub fn seen_times(&self, accounts: Vec<i64>, priority: Option<bool>) -> Result<Vec<i64>> {
        Ok(self.engine.seen_times(&accounts, priority)?)
    }

    /// What has been read in Priority, or everything else that has been read.
    pub fn seen_by(&self, accounts: Vec<i64>, priority: bool, limit: u32) -> Result<Vec<InboxRow>> {
        let section = if priority { core::Section::SeenPriority } else { core::Section::SeenOther };
        Ok(self.engine.inbox(accounts, section, 0, limit)?.into_iter().map(Into::into).collect())
    }

    /// Conversations of every account with mail that has all these words, newest first, from what is on this device.
    /// `from:` in front of a word means the sender, and so does `from:"two words"`.
    /// `found` is what `search_server` returned, for each account. `names` is what the user calls people, by address
    /// in lower case.
    pub fn search(&self, words: String, attached: bool, found: HashMap<i64, Vec<String>>, names: HashMap<String, String>) -> Result<Vec<Found>> {
        let found = self.engine.search(&words, attached, &found, &names, MOST_FOUND)?;
        Ok(found.into_iter().map(|f| Found { row: f.row.into(), seen: f.seen }).collect())
    }

    /// Lets the server search all mail of an account. Returns what to pass to `search`. Uses the network.
    pub fn search_server(&self, account: i64, words: String, attached: bool) -> Result<Vec<String>> {
        self.with_backend(account, |backend| self.engine.search_server(account, &words, attached, MOST_FOUND / 2, backend))
    }

    /// Lets searches on the servers end early, because the user looks for something else now.
    pub fn stop_searching(&self) {
        self.engine.stop_searching();
    }

    /// Whether any of a conversation is in the inbox.
    pub fn in_inbox(&self, account: i64, thread: String) -> Result<bool> {
        Ok(self.engine.in_inbox(account, &thread)?)
    }

    /// Completes the sender in a search, from mail received in this account or in any. The addresses in `named`,
    /// in lower case, belong to people the user calls that.
    pub fn authors(&self, start: String, account: Option<i64>, named: Vec<String>) -> Result<Vec<String>> {
        Ok(self.engine.authors(&start, account, &named)?.iter().map(ToString::to_string).collect())
    }

    /// How much is stored, to understand how long things take.
    pub fn sizes(&self) -> Result<String> {
        Ok(self.engine.sizes()?)
    }

    /// Everything new at once, at most `limit` conversations in each list. With `halves`, Primary is
    /// split into Priority and Other. `group` is the group the user has open.
    pub fn new_mail(&self, accounts: Vec<i64>, halves: bool, group: Option<Category>, limit: u32) -> Result<NewMail> {
        let group = group.map(core::Category::from);
        let mut new = NewMail::default();
        for n in self.engine.new_mail(&accounts)? {
            if group == Some(n.category) {
                new.group.push(n.row.clone().into());
            }
            let from = match n.category {
                core::Category::Updates => Some(&mut new.updates_from),
                core::Category::Promotions => Some(&mut new.promotions_from),
                core::Category::Primary => None,
            };
            if let Some(from) = from.filter(|f| f.len() < 4) {
                let sender = InboxRow::from(n.row.clone()).sender;
                if !from.contains(&sender) {
                    from.push(sender);
                }
            }
            let (count, rows) = match n.category {
                core::Category::Updates => (&mut new.updates, None),
                core::Category::Promotions => (&mut new.promotions, None),
                core::Category::Primary if halves && !n.priority => (&mut new.other_count, Some(&mut new.other)),
                core::Category::Primary => (&mut new.count, Some(&mut new.rows)),
            };
            *count += 1;
            if let Some(rows) = rows.filter(|r| r.len() < limit as usize) {
                rows.push(n.row.into());
            }
        }
        Ok(new)
    }

    /// How much is new in Primary, or in Priority, for each account that has any.
    pub fn new_counts(&self, priority: bool) -> Result<HashMap<i64, u32>> {
        Ok(self.engine.new_counts(priority.then_some(true))?)
    }

    /// How much is new in Priority, or in Other.
    pub fn new_count_by(&self, accounts: Vec<i64>, priority: bool) -> Result<u32> {
        Ok(self.engine.new_count_by(accounts, priority)?)
    }

    /// Whether what matters is told apart in this account.
    pub fn set_priority(&self, account: i64, on: bool) -> Result<()> {
        Ok(self.engine.set_priority(account, on)?)
    }

    /// Whether a conversation in the inbox matters. Null when it is not sorted that way.
    pub fn priority(&self, account: i64, thread: String) -> Result<Option<bool>> {
        Ok(self.engine.priority(account, &thread)?)
    }

    /// Puts a conversation in Priority or Other at once. `Priority.sort` learns from it.
    /// Null leaves it to the model again. Returns what the user had chosen before.
    pub fn choose_priority(&self, account: i64, thread: String, priority: Option<bool>) -> Result<Option<bool>> {
        Ok(self.engine.choose_priority(account, &thread, priority)?)
    }

    /// Asks the sender of a message to send no more. A sync should follow, in case that takes a message. Uses the network.
    pub fn unsubscribe(&self, account: i64, thread: String, message: String) -> Result<()> {
        Ok(self.engine.unsubscribe(account, &thread, &message)?)
    }

    /// How many conversations are new in Primary.
    pub fn new_count(&self, accounts: Vec<i64>) -> Result<u32> {
        Ok(self.engine.new_count(accounts)?)
    }

    pub fn new_count_in(&self, accounts: Vec<i64>, category: Category) -> Result<u32> {
        Ok(self.engine.new_count_in(accounts, category.into())?)
    }

    /// What is stored of a conversation, oldest message first. Works offline.
    /// Opened from Spam or Trash, only the messages that are there, and otherwise all but those.
    pub fn conversation(&self, account: i64, thread: String, from: Option<Folder>) -> Result<Vec<Message>> {
        let set_aside = match from {
            Some(Folder::Spam) => Some(core::Role::Junk),
            Some(Folder::Trash) => Some(core::Role::Trash),
            _ => None,
        };
        let senders = self.engine.senders()?;
        let is_mine = |email: &str| senders.iter().any(|s| s.email.eq_ignore_ascii_case(email));
        let message = |(m, invitation): (core::Message, Option<core::Invitation>)| {
            let loaded = m.body.is_some();
            let body = m.body.unwrap_or_default();
            let everyone = || body.envelope.to.iter().chain(&body.envelope.cc);
            let name = |a: &core::Address| if a.name.is_empty() { a.email.clone() } else { a.name.clone() };
            let mine = senders.iter().any(|s| s.account == account && s.email.eq_ignore_ascii_case(&m.from_address));
            let other = |a: &core::Address| !is_mine(&a.email) && !a.email.eq_ignore_ascii_case(&m.from_address);
            // An answer to one's own message goes to its recipients anyway.
            let to_others = body.envelope.cc.iter().any(other) || (!mine && body.envelope.to.iter().any(other));
            // Anyone can write any address into a mail, so none that may be spam is trusted.
            let trusted = !m.possible_spam && set_aside != Some(core::Role::Junk);
            let show_images = trusted && self.engine.shows_images(&m.from_address)?;
            Ok(Message {
                id: m.id,
                show_images,
                invitation: invitation.filter(|_| trusted && set_aside.is_none()).map(Into::into),
                sender: if m.from_name.is_empty() { m.from_address.clone() } else { m.from_name },
                address: m.from_address,
                mine,
                recipients: everyone().map(name).collect::<Vec<_>>().join(", "),
                to_others,
                possible_spam: m.possible_spam,
                has_attachment: m.has_attachment,
                attachments: body.envelope.attachments.iter().map(|a| Attachment { name: core::file_name(&a.name), kind: a.kind.clone(), size: a.size }).collect(),
                subject: m.subject,
                preview: m.preview,
                received_at: m.received_at,
                loaded,
                text: body.text,
                html: body.html,
                // An answer to spam only tells the sender that somebody reads this address.
                unsubscribe: body.envelope.unsubscribe.filter(|_| set_aside.is_none() && !mine && !m.possible_spam).map(Into::into),
            })
        };
        let stored = match set_aside {
            Some(role) => self.engine.conversation_in(account, &thread, role)?,
            None => self.engine.conversation(account, &thread)?,
        };
        let invitations = self.engine.invitations(account, &stored)?;
        stored.into_iter().zip(invitations).map(message).collect()
    }

    /// Answers an invitation. The next sync sends the message, which has this subject and text.
    pub fn answer_invitation(&self, account: i64, thread: String, message: String, answer: Answer, subject: String, text: String) -> Result<()> {
        Ok(self.engine.answer_invitation(account, &thread, &message, answer.into(), &subject, &text)?)
    }

    /// Always loads the pictures in mail from this address, or no longer.
    pub fn show_images(&self, address: String, always: bool) -> Result<()> {
        Ok(self.engine.show_images(&address, always)?)
    }

    /// Downloads a conversation. Uses the network.
    pub fn load_conversation(&self, account: i64, thread: String) -> Result<()> {
        let backend = self.backend(account)?;
        Ok(self.engine.load_conversation(account, &thread, &*backend)?)
    }

    /// Downloads a file that came with a message and writes it to `path`. Uses the network.
    pub fn save_attachment(&self, account: i64, thread: String, message: String, index: u32, path: String) -> Result<()> {
        let data = self.with_backend(account, |backend| self.engine.attachment(account, &thread, &message, index as usize, backend))?;
        // So that a file that is there is always complete.
        let part = format!("{path}.part");
        let written = std::fs::write(&part, data).and_then(|()| std::fs::rename(&part, &path));
        written.map_err(|e| MailError::Other { detail: e.to_string() })
    }

    pub fn mark_seen(&self, account: i64, thread: String, seen: bool) -> Result<()> {
        Ok(self.engine.mark_seen(account, &thread, seen)?)
    }

    /// Marks everything new in Primary as seen, or only one half of it.
    pub fn mark_all_seen(&self, accounts: Vec<i64>, priority: Option<bool>) -> Result<Arc<Undo>> {
        Ok(Arc::new(Undo(self.engine.mark_all_seen(accounts, priority.map_or(core::Section::New, half))?)))
    }

    pub fn mark_these_seen(&self, rows: Vec<InboxRow>) -> Result<Arc<Undo>> {
        let conversations: Vec<_> = rows.into_iter().map(|r| (r.account, r.thread)).collect();
        Ok(Arc::new(Undo(self.engine.mark_these_seen(&conversations)?)))
    }

    pub fn archive(&self, account: i64, thread: String) -> Result<Arc<Undo>> {
        Ok(Arc::new(Undo(self.engine.archive(account, &thread)?)))
    }

    /// Archives several conversations, which one undo brings back.
    pub fn archive_all(&self, rows: Vec<InboxRow>) -> Result<Arc<Undo>> {
        let conversations: Vec<_> = rows.into_iter().map(|r| (r.account, r.thread)).collect();
        Ok(Arc::new(Undo(self.engine.archive_all(&conversations)?)))
    }

    /// Moves a conversation to Trash. When it was opened `from` a folder, that is only what is in this folder.
    pub fn delete(&self, account: i64, thread: String, from: Option<Folder>) -> Result<Arc<Undo>> {
        Ok(Arc::new(Undo(self.engine.delete(account, &thread, from.map(Into::into).as_ref())?)))
    }

    /// Moves a conversation to another folder, in the same way.
    pub fn move_to(&self, account: i64, thread: String, from: Option<Folder>, to: Folder) -> Result<Arc<Undo>> {
        Ok(Arc::new(Undo(self.engine.move_to(account, &thread, from.map(Into::into).as_ref(), &to.into())?)))
    }

    /// Moves a conversation to Junk, in the same way. The server learns from it.
    pub fn mark_spam(&self, account: i64, thread: String, from: Option<Folder>) -> Result<Arc<Undo>> {
        Ok(Arc::new(Undo(self.engine.mark_spam(account, &thread, from.map(Into::into).as_ref())?)))
    }

    /// Moves a conversation back to the inbox, or clears the suspicion when it is there.
    pub fn mark_not_spam(&self, account: i64, thread: String) -> Result<Arc<Undo>> {
        Ok(Arc::new(Undo(self.engine.mark_not_spam(account, &thread)?)))
    }

    /// The folders the user made, in the order of a tree for each account.
    pub fn folders(&self) -> Result<Vec<OwnFolder>> {
        let folder = |f: core::OwnFolder| OwnFolder { account: f.account, mailbox: f.mailbox, name: f.name, depth: f.depth };
        Ok(self.engine.folders()?.into_iter().map(folder).collect())
    }

    /// What is stored of a folder, newest first. `reached` is what `load_folder` returned last for each of `accounts`,
    /// or with none given for all.
    pub fn folder(&self, folder: Folder, accounts: Vec<i64>, reached: HashMap<i64, i64>, limit: u32) -> Result<Vec<Found>> {
        let found = self.engine.folder(&folder.into(), &accounts, &reached, limit)?;
        Ok(found.into_iter().map(|f| Found { row: f.row.into(), seen: f.seen }).collect())
    }

    /// Downloads the newest mail in a folder, or the next page. Returns the `until` for the page after it, or null
    /// when that was all. Uses the network.
    pub fn load_folder(&self, account: i64, folder: Folder, until: Option<i64>) -> Result<Option<i64>> {
        self.with_backend(account, |backend| self.engine.load_folder(account, &folder.into(), until, backend))
    }

    /// New mail of every group. Take down notifications for anything that is not in it.
    pub fn notices(&self) -> Result<Vec<Notice>> {
        let notice = |n: core::Notice| Notice {
            account: n.account,
            thread: n.thread,
            sender: if n.from_name.is_empty() { n.from_address.clone() } else { n.from_name },
            address: n.from_address,
            subject: n.subject,
            preview: n.preview,
            received_at: n.received_at,
            possible_spam: n.possible_spam,
            messages: n.messages,
            alert: n.alert,
            category: n.category.into(),
            priority: n.priority,
            is_back: n.is_back,
        };
        Ok(self.engine.notices()?.into_iter().map(notice).collect())
    }

    /// The user has seen the new mail of one conversation.
    pub fn clear_notice(&self, account: i64, thread: String) -> Result<()> {
        Ok(self.engine.clear_notices(Some((account, &thread)))?)
    }

    /// The user has seen all new mail.
    pub fn clear_notices(&self) -> Result<()> {
        Ok(self.engine.clear_notices(None)?)
    }

    /// The accounts, grouped by login. One listener serves a whole group.
    pub fn logins(&self) -> Result<Vec<Vec<i64>>> {
        let mut logins: Vec<(String, Vec<i64>)> = Vec::new();
        for a in self.engine.accounts()? {
            let key = key(&a.session_url, &a.username);
            match logins.iter_mut().find(|(known, _)| *known == key) {
                Some((_, accounts)) => accounts.push(a.id),
                None => logins.push((key, vec![a.id])),
            }
        }
        Ok(logins.into_iter().map(|(_, accounts)| accounts).collect())
    }

    /// Connects to the server of an account, which then reports changes. Uses the network.
    pub fn listen(&self, account: i64) -> Result<Arc<Listener>> {
        let listener = self.backend(account)?.listen();
        if matches!(listener, Err(core::Error::AuthFailed)) {
            self.connections().clear(); // sign in afresh next time
        }
        let what = listener.as_ref().map_or_else(ToString::to_string, |_| "connected".into());
        core::log::write(&format!("listening for account {account}: {what}"));
        Ok(Arc::new(Listener(account, Mutex::new(listener?))))
    }

    pub fn undo(&self, undo: &Undo) -> Result<()> {
        Ok(self.engine.undo(&undo.0)?)
    }

    /// Every address to write from. The first one of an account is its own.
    pub fn senders(&self) -> Result<Vec<Sender>> {
        let sender = |s: core::Sender| Sender { account: s.account, identity: s.identity, name: s.name, email: s.email };
        Ok(self.engine.senders()?.into_iter().map(sender).collect())
    }

    /// Starts an empty message from `account`, or from the first one that can send.
    pub fn new_draft(&self, account: Option<i64>) -> Result<Draft> {
        Ok(self.engine.new_draft(account)?.into())
    }

    /// Starts an answer to the newest message, or returns the one already begun.
    pub fn reply(&self, account: i64, thread: String, all: bool, intro: Arc<dyn QuoteIntro>) -> Result<Draft> {
        Ok(self.engine.reply(account, &thread, all, |name, at| intro.line(name.into(), at))?.into())
    }

    /// Starts a message that passes on this one. Its files have to be added with `attach`.
    pub fn forward(&self, account: i64, thread: String, message: String, intro: Arc<dyn QuoteIntro>) -> Result<Draft> {
        let above = |m: &core::Message, to: &str| {
            let from = core::Address { name: m.from_name.clone(), email: m.from_address.clone() };
            intro.forwarded(from.to_string(), m.received_at, m.subject.clone(), to.into())
        };
        Ok(self.engine.forward(account, &thread, &message, above)?.into())
    }

    /// Newest first, with the messages that wait to be sent.
    pub fn drafts(&self) -> Result<Vec<Draft>> {
        Ok(self.engine.drafts()?.into_iter().map(Into::into).collect())
    }

    pub fn save_draft(&self, draft: Draft) -> Result<()> {
        Ok(self.engine.save_draft(&draft.into())?)
    }

    /// Copies the file at `path` into a draft.
    pub fn attach(&self, draft: i64, name: String, kind: String, path: String) -> Result<DraftFile> {
        let unreadable = |e: std::io::Error| MailError::Other { detail: e.to_string() };
        if std::fs::metadata(&path).map_err(unreadable)?.len() > core::Engine::MOST_SENT {
            return Err(MailError::TooLarge);
        }
        let data = std::fs::read(&path).map_err(unreadable)?;
        Ok(self.engine.attach(draft, &name, &kind, &data)?.into())
    }

    pub fn detach(&self, file: i64) -> Result<()> {
        Ok(self.engine.detach(file)?)
    }

    pub fn discard_draft(&self, id: i64) -> Result<()> {
        Ok(self.engine.discard_draft(id)?)
    }

    /// The draft is no longer on screen. Until this is said, a sync neither replaces nor removes it.
    pub fn close_draft(&self, id: i64) {
        self.engine.close_draft(id);
    }

    /// Accounts with drafts that a sync or `send_waiting` would put on the server, or delete there.
    pub fn accounts_with_changed_drafts(&self) -> Result<Vec<i64>> {
        Ok(self.engine.accounts_with_changed_drafts()?)
    }

    /// Lets a message go out after a delay, in which `take_back` can still stop it.
    pub fn send_later(&self, draft: Draft, delay_ms: u64) -> Result<()> {
        Ok(self.engine.send_later(&draft.into(), Duration::from_millis(delay_ms))?)
    }

    /// Changes when a waiting message goes out, in milliseconds since 1970. False when it is gone, or may be on its way.
    pub fn reschedule(&self, id: i64, at: i64) -> Result<bool> {
        Ok(self.engine.reschedule(id, at)?)
    }

    /// When `wake` or `send_waiting` has something to do next, in milliseconds since 1970. Leaves out
    /// messages that are due already, which may have to wait for a connection.
    pub fn next_due(&self) -> Result<Option<i64>> {
        Ok(self.engine.next_due()?)
    }

    /// Takes a conversation out of the inbox until then, in milliseconds since 1970, or with null puts it back as it was.
    /// The server knows nothing of it. New mail in the conversation brings it back early.
    pub fn snooze(&self, account: i64, thread: String, until: Option<i64>) -> Result<()> {
        Ok(self.engine.snooze(account, &thread, until)?)
    }

    pub fn snoozed_until(&self, account: i64, thread: String) -> Result<Option<i64>> {
        Ok(self.engine.snoozed_until(account, &thread)?)
    }

    /// The next to come back is first.
    pub fn snoozed(&self) -> Result<Vec<Snoozed>> {
        Ok(self.engine.snoozed()?.into_iter().map(|s| Snoozed { row: s.row.into(), seen: s.seen, until: s.until }).collect())
    }

    /// Brings back snoozed conversations whose time has come, as new mail. True when there were any.
    pub fn wake(&self) -> Result<bool> {
        Ok(self.engine.wake()?)
    }

    /// Opens a draft for writing. Returns null when it has already been sent.
    pub fn take_back(&self, id: i64) -> Result<Option<Draft>> {
        Ok(self.engine.take_back(id)?.map(Into::into))
    }

    /// Sends the messages that are due, for every account, and puts changed drafts on the server. Uses the network.
    /// Returns true while there is more to do soon. For messages that wait longer than a minute, there is `next_due`.
    pub fn send_waiting(&self) -> Result<bool> {
        let due = self.engine.waiting_to_send()?.into_iter().filter(|(_, wait)| wait.is_zero()).map(|(account, _)| account);
        let accounts: std::collections::BTreeSet<i64> = due.chain(self.engine.accounts_with_changed_drafts()?).collect();
        for account in accounts {
            // A problem with one account must not hold up the others. Its mail stays queued.
            let _ = self.with_backend(account, |backend| self.engine.send_waiting(account, backend));
        }
        let soon = self.engine.waiting_to_send()?.iter().any(|(_, wait)| wait.as_secs() < 60);
        Ok(soon || !self.engine.accounts_with_changed_drafts()?.is_empty())
    }

    /// Completes a name or an address from mail received.
    pub fn people(&self, start: String) -> Result<Vec<String>> {
        Ok(self.engine.people(&start)?.iter().map(ToString::to_string).collect())
    }

    /// Sends waiting actions and fetches changes. Uses the network.
    /// Returns true while there is older mail left: call again for the next page.
    pub fn sync(&self, account: i64) -> Result<bool> {
        self.with_backend(account, |backend| self.engine.sync(account, backend))
    }
}

/// How many bytes the files of one message can have together.
#[uniffi::export]
pub fn most_sent() -> u64 {
    core::Engine::MOST_SENT
}
