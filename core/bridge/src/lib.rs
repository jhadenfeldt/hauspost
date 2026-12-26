//! What the Kotlin and Swift apps see of the mail engine.
//! Calls that use the network block, so the apps make them on a background thread.

use hauspost_core as core;
use std::collections::HashMap;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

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
    #[error("{detail}")]
    Other { detail: String },
}

impl From<core::Error> for MailError {
    fn from(e: core::Error) -> Self {
        match e {
            core::Error::ServerNotFound(_) => MailError::ServerNotFound,
            core::Error::AuthFailed => MailError::AuthFailed,
            core::Error::Insecure(_) => MailError::Insecure,
            core::Error::BadAddress(detail) => MailError::BadAddress { detail },
            core::Error::NoRecipient => MailError::NoRecipient,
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
}

/// An address the user can write from.
#[derive(uniffi::Record)]
pub struct Sender {
    pub account: i64,
    pub identity: String,
    pub email: String,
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
    pub updated_at: i64,
    pub waiting: bool,
    /// Why the server refused it.
    pub error: Option<String>,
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
            updated_at: d.updated_at,
            waiting: d.state == core::DraftState::Waiting,
            error: d.error,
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
            updated_at: d.updated_at,
            state: if d.waiting { core::DraftState::Waiting } else { core::DraftState::Writing },
            error: d.error,
        }
    }
}

/// Writes the line above a quoted message in the user's language.
#[uniffi::export(with_foreign)]
pub trait QuoteIntro: Send + Sync {
    fn line(&self, name: String, at: i64) -> String;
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
    pub fn accounts(&self) -> Vec<FoundAccount> {
        let found = |a: &core::RemoteAccount| FoundAccount {
            remote_id: a.id.clone(),
            name: a.name.clone(),
            personal: a.personal,
        };
        self.backend.accounts().iter().map(found).collect()
    }
}

/// A trial of telling what matters from the rest, on the phone. It shows how it would sort the
/// mail that is there, and changes nothing in the inbox.
#[derive(uniffi::Object)]
pub struct Trial {
    mail: Arc<Mail>,
    folder: std::path::PathBuf,
    model: Mutex<Option<core::priority::Priority>>,
}

#[derive(uniffi::Record)]
pub struct TrialRow {
    pub row: InboxRow,
    pub priority: bool,
    /// The user decided it.
    pub chosen: bool,
}

/// What one run took.
#[derive(uniffi::Record)]
pub struct TrialRun {
    pub rows: Vec<TrialRow>,
    /// Milliseconds.
    pub opening: u32,
    pub sorting: u32,
}

fn no_model(e: std::io::Error) -> MailError {
    MailError::Other { detail: e.to_string() }
}

#[uniffi::export]
impl Trial {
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
        self.unload();
        core::priority::remove(&self.folder).map_err(no_model)
    }

    /// Gives back the memory. It opens again when needed.
    pub fn unload(&self) {
        *self.open_model() = None;
    }

    /// Sorts the newest mail of Primary, up to `limit` conversations. What was read before is quick.
    pub fn sort(&self, limit: u32) -> Result<TrialRun> {
        let mut rows = self.mail.engine.inbox(None, core::Section::New, 0, limit)?;
        rows.extend(self.mail.engine.inbox(None, core::Section::Seen, 0, limit - rows.len() as u32)?);
        let mail = rows.iter().map(|r| self.message(r)).collect::<Result<Vec<_>>>()?;
        let mut model = self.open_model();
        let start = Instant::now();
        let opened = match &mut *model {
            Some(opened) => opened,
            none => none.insert(core::priority::Priority::open(&self.folder).map_err(no_model)?),
        };
        let opening = start.elapsed().as_millis() as u32;
        let start = Instant::now();
        let sorted = opened.sort(&mail).map_err(no_model)?;
        let row = |(r, s): (core::InboxRow, core::priority::Sorted)| TrialRow { row: r.into(), priority: s.priority, chosen: s.chosen };
        let sorting = start.elapsed().as_millis() as u32;
        core::log::write(&format!("priority: {} conversations, opened in {opening} ms, sorted in {sorting} ms", mail.len()));
        Ok(TrialRun { rows: rows.into_iter().zip(sorted).map(row).collect(), opening, sorting })
    }

    /// Learns where the user wants a conversation.
    pub fn choose(&self, account: i64, thread: String, priority: bool) -> Result<()> {
        let mut shown = Vec::new();
        for section in [core::Section::New, core::Section::Seen] {
            shown.extend(self.mail.engine.inbox([account], section, 0, 1000)?);
        }
        // Archived or read elsewhere in the meantime: nothing to learn.
        let Some(row) = shown.iter().find(|r| r.thread == thread) else { return Ok(()) };
        let message = self.message(row)?;
        match &mut *self.open_model() {
            Some(model) => model.choose(&message, priority).map_err(no_model),
            None => Ok(()),
        }
    }
}

impl Trial {
    fn open_model(&self) -> std::sync::MutexGuard<'_, Option<core::priority::Priority>> {
        self.model.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn message(&self, r: &core::InboxRow) -> Result<core::priority::Mail> {
        Ok(core::priority::Mail {
            account: r.account,
            thread: r.thread.clone(),
            sender: if r.from_name.is_empty() { r.from_address.clone() } else { r.from_name.clone() },
            subject: r.subject.clone(),
            preview: r.preview.clone(),
            known: self.mail.engine.has_written_to(&r.from_address)?,
        })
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

    /// Changes how an account appears. The server keeps its own name for it.
    pub fn update_account(&self, id: i64, name: String, color: u8, in_unified: bool) -> Result<()> {
        Ok(self.engine.update_account(id, &name, color, in_unified)?)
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
        };
        Ok(self.engine.accounts()?.into_iter().map(account).collect())
    }

    /// Conversations of these accounts, or of the unified inbox when there are none. New ones are
    /// those in Primary; for the other groups there is `new_in`.
    pub fn inbox(&self, accounts: Vec<i64>, seen: bool, offset: u32, limit: u32) -> Result<Vec<InboxRow>> {
        let section = if seen { core::Section::Seen } else { core::Section::New };
        Ok(self.engine.inbox(accounts, section, offset, limit)?.into_iter().map(Into::into).collect())
    }

    /// Everything new in one group.
    pub fn new_in(&self, accounts: Vec<i64>, category: Category) -> Result<Vec<InboxRow>> {
        let section = match category {
            Category::Primary => core::Section::New,
            Category::Updates => core::Section::Updates,
            Category::Promotions => core::Section::Promotions,
        };
        Ok(self.engine.inbox(accounts, section, 0, u32::MAX)?.into_iter().map(Into::into).collect())
    }

    /// How many conversations are new in Primary.
    pub fn new_count(&self, accounts: Vec<i64>) -> Result<u32> {
        Ok(self.engine.new_count(accounts)?)
    }

    pub fn new_count_in(&self, accounts: Vec<i64>, category: Category) -> Result<u32> {
        Ok(self.engine.new_count_in(accounts, category.into())?)
    }

    /// What is stored of a conversation, oldest message first. Works offline.
    /// With `spam`, only the messages that are in Junk, and otherwise all but those.
    pub fn conversation(&self, account: i64, thread: String, spam: bool) -> Result<Vec<Message>> {
        let senders = self.engine.senders()?;
        let is_mine = |email: &str| senders.iter().any(|s| s.email.eq_ignore_ascii_case(email));
        let message = |m: core::Message| {
            let loaded = m.body.is_some();
            let body = m.body.unwrap_or_default();
            let everyone = || body.envelope.to.iter().chain(&body.envelope.cc);
            let name = |a: &core::Address| if a.name.is_empty() { a.email.clone() } else { a.name.clone() };
            let mine = senders.iter().any(|s| s.account == account && s.email.eq_ignore_ascii_case(&m.from_address));
            let other = |a: &core::Address| !is_mine(&a.email) && !a.email.eq_ignore_ascii_case(&m.from_address);
            // An answer to one's own message goes to its recipients anyway.
            let to_others = body.envelope.cc.iter().any(other) || (!mine && body.envelope.to.iter().any(other));
            Message {
                id: m.id,
                sender: if m.from_name.is_empty() { m.from_address.clone() } else { m.from_name },
                address: m.from_address,
                mine,
                recipients: everyone().map(name).collect::<Vec<_>>().join(", "),
                to_others,
                possible_spam: m.possible_spam,
                subject: m.subject,
                preview: m.preview,
                received_at: m.received_at,
                loaded,
                text: body.text,
                html: body.html,
            }
        };
        let stored = if spam { self.engine.spam_conversation(account, &thread)? } else { self.engine.conversation(account, &thread)? };
        Ok(stored.into_iter().map(message).collect())
    }

    /// Downloads a conversation. Uses the network.
    pub fn load_conversation(&self, account: i64, thread: String) -> Result<()> {
        let backend = self.backend(account)?;
        Ok(self.engine.load_conversation(account, &thread, &*backend)?)
    }

    pub fn mark_seen(&self, account: i64, thread: String, seen: bool) -> Result<()> {
        Ok(self.engine.mark_seen(account, &thread, seen)?)
    }

    /// Marks everything under New as seen.
    pub fn mark_all_seen(&self, accounts: Vec<i64>) -> Result<Arc<Undo>> {
        Ok(Arc::new(Undo(self.engine.mark_all_seen(accounts)?)))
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

    pub fn delete(&self, account: i64, thread: String) -> Result<Arc<Undo>> {
        Ok(Arc::new(Undo(self.engine.delete(account, &thread)?)))
    }

    /// Moves a conversation to Junk, from which the server learns.
    pub fn mark_spam(&self, account: i64, thread: String) -> Result<Arc<Undo>> {
        Ok(Arc::new(Undo(self.engine.mark_spam(account, &thread)?)))
    }

    /// Moves a conversation back to the inbox, or clears the suspicion when it is there.
    pub fn mark_not_spam(&self, account: i64, thread: String) -> Result<Arc<Undo>> {
        Ok(Arc::new(Undo(self.engine.mark_not_spam(account, &thread)?)))
    }

    /// What is stored of the Junk mailboxes of all accounts, newest first.
    pub fn spam(&self) -> Result<Vec<InboxRow>> {
        Ok(self.engine.spam(None)?.into_iter().map(Into::into).collect())
    }

    /// Downloads the newest messages in Junk. Uses the network.
    pub fn load_spam(&self, account: i64) -> Result<()> {
        self.with_backend(account, |backend| self.engine.load_spam(account, backend))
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
        let sender = |s: core::Sender| Sender { account: s.account, identity: s.identity, email: s.email };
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

    /// Newest first, with the messages that wait to be sent.
    pub fn drafts(&self) -> Result<Vec<Draft>> {
        Ok(self.engine.drafts()?.into_iter().map(Into::into).collect())
    }

    pub fn save_draft(&self, draft: Draft) -> Result<()> {
        Ok(self.engine.save_draft(&draft.into())?)
    }

    pub fn discard_draft(&self, id: i64) -> Result<()> {
        Ok(self.engine.discard_draft(id)?)
    }

    /// Lets a message go out after a delay, in which `take_back` can still stop it.
    pub fn send_later(&self, draft: Draft, delay_ms: u64) -> Result<()> {
        Ok(self.engine.send_later(&draft.into(), Duration::from_millis(delay_ms))?)
    }

    /// Opens a draft for writing. Returns null when it has already been sent.
    pub fn take_back(&self, id: i64) -> Result<Option<Draft>> {
        Ok(self.engine.take_back(id)?.map(Into::into))
    }

    /// Sends the messages that are due, for every account. Uses the network.
    /// Returns true while there are more to send later.
    pub fn send_waiting(&self) -> Result<bool> {
        for (account, wait) in self.engine.waiting_to_send()? {
            if wait.is_zero() {
                // A problem with one account must not hold up the others. Its mail stays queued.
                let _ = self.with_backend(account, |backend| self.engine.send_waiting(account, backend));
            }
        }
        Ok(!self.engine.waiting_to_send()?.is_empty())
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
