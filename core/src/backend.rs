//! What the engine needs from a mail server. JMAP is the first implementation;
//! IMAP and others can be added behind the same trait.

use crate::unsubscribe::Unsubscribe;
use crate::Result;
use crate::text::{Address, Query};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Role {
    Inbox,
    Archive,
    Drafts,
    Sent,
    Trash,
    Junk,
}

impl Role {
    pub fn as_str(self) -> &'static str {
        match self {
            Role::Inbox => "inbox",
            Role::Archive => "archive",
            Role::Drafts => "drafts",
            Role::Sent => "sent",
            Role::Trash => "trash",
            Role::Junk => "junk",
        }
    }
}

/// An account one login can open. Shared mailboxes appear as extra, non-personal accounts.
#[derive(Debug, Clone, PartialEq)]
pub struct RemoteAccount {
    pub id: String,
    pub name: String,
    pub personal: bool,
    pub read_only: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Mailbox {
    pub id: String,
    pub name: String,
    pub parent: Option<String>,
    /// Kept as text, because servers may use roles we have no use for.
    pub role: Option<String>,
}

/// Mailboxes that only show mail that is kept elsewhere.
pub(crate) const VIEWS: [&str; 3] = ["all", "flagged", "important"];

/// A place to look at mail in, or to move it to.
#[derive(Debug, Clone, PartialEq)]
pub enum Folder {
    /// The mailbox with this purpose, of every account.
    Role(Role),
    /// A folder that the user made, in one account.
    Own { account: i64, mailbox: String },
}

/// How many recipients of a message a list needs to know.
pub(crate) const MOST_TO: usize = 5;

/// A group of the inbox. The most important one comes first.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Category {
    #[default]
    Primary,
    /// Receipts, deliveries, automatic notices, mailing lists and social networks.
    Updates,
    /// Newsletters and advertising.
    Promotions,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Email {
    pub id: String,
    pub thread: String,
    pub mailboxes: Vec<String>,
    pub from_name: String,
    pub from_address: String,
    /// The first of those it went to.
    pub to: Vec<Address>,
    pub subject: String,
    pub preview: String,
    /// Unix time in seconds.
    pub received_at: i64,
    pub seen: bool,
    pub flagged: bool,
    pub has_attachment: bool,
    /// The server left it in place, but its spam filter was not sure.
    pub possible_spam: bool,
    /// What the message itself says. What the user chose and whom they write to comes on top.
    pub category: Category,
}

/// What a message says. Either form can be missing.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Body {
    pub text: Option<String>,
    /// As the sender wrote it. Show it only with scripts and network access turned off.
    pub html: Option<String>,
    pub envelope: Envelope,
}

/// What a reply needs to know about a message.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Envelope {
    pub reply_to: Vec<Address>,
    pub to: Vec<Address>,
    pub cc: Vec<Address>,
    pub message_id: Vec<String>,
    pub references: Vec<String>,
    /// How to get no more of this mail. Missing in what earlier versions stored.
    #[serde(default)]
    pub unsubscribe: Option<Unsubscribe>,
    #[serde(default)]
    pub attachments: Vec<Attachment>,
    /// The calendar file of an invitation. The engine fetches it, as the attachment it is.
    #[serde(default)]
    pub calendar: Option<String>,
}

/// A file that came with a message.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Attachment {
    /// Where the server keeps it. Only the backend knows what it means.
    pub place: String,
    /// As the sender wrote it, which can be anything, or nothing.
    pub name: String,
    /// Such as `application/pdf`.
    pub kind: String,
    /// In bytes, and only roughly for some servers.
    pub size: u64,
}

/// No attachment is larger than this, once decoded.
pub(crate) const MOST_ATTACHED: usize = 200_000_000;

/// A message the user has sent.
#[derive(Debug, Clone, PartialEq)]
pub struct Written {
    pub thread: String,
    /// The addresses of everyone it went to.
    pub to: Vec<String>,
}

/// An address the account may send from.
#[derive(Debug, Clone, PartialEq)]
pub struct Identity {
    pub id: String,
    pub name: String,
    pub email: String,
}

/// A file that goes out with a message.
#[derive(Clone, PartialEq)]
pub struct OutgoingFile {
    pub name: String,
    pub kind: String,
    pub data: Vec<u8>,
}

impl std::fmt::Debug for OutgoingFile {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "OutgoingFile({:?}, {}, {} bytes)", self.name, self.kind, self.data.len())
    }
}

/// A message ready to be sent.
#[derive(Debug, Clone, PartialEq)]
pub struct Outgoing {
    /// Chosen here, so that a message can be recognized after a lost connection.
    pub message_id: String,
    pub identity: String,
    pub from: Address,
    pub to: Vec<Address>,
    pub cc: Vec<Address>,
    pub bcc: Vec<Address>,
    pub subject: String,
    pub text: String,
    /// The same with formatting, if it has any. Programs show one or the other.
    pub html: Option<String>,
    /// An answer to an invitation, for calendars.
    pub calendar: Option<String>,
    pub files: Vec<OutgoingFile>,
    pub in_reply_to: Vec<String>,
    pub references: Vec<String>,
    /// The message this answers, when it is in the same account.
    pub answers: Option<String>,
}

/// A message in the Drafts mailbox, as any program may have left it there.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct StoredDraft {
    /// It stands for this content: a draft that is edited gets another one.
    pub id: String,
    pub message_id: String,
    pub from: Address,
    pub to: Vec<Address>,
    pub cc: Vec<Address>,
    pub bcc: Vec<Address>,
    pub subject: String,
    pub text: Option<String>,
    pub html: Option<String>,
    /// Pictures in the text too, because only the text itself can be edited here.
    pub files: Vec<Attachment>,
    pub in_reply_to: Vec<String>,
    pub references: Vec<String>,
    pub saved_at: i64,
    /// The text is so long that some of it is missing here.
    pub cut: bool,
}

/// A page of a mailbox, newest first.
pub struct Page {
    /// Sync position from *before* the page was read, so mail arriving meanwhile is not missed.
    pub cursor: String,
    pub emails: Vec<Email>,
}

/// A message in local storage.
#[derive(Debug, Clone, PartialEq)]
pub struct Known {
    pub id: String,
    pub seen: bool,
    pub flagged: bool,
    pub mailboxes: Vec<String>,
}

pub struct Change {
    pub cursor: String,
    pub changed: Vec<Email>,
    /// Messages where only this is different: id, seen and flagged.
    pub flags: Vec<(String, bool, bool)>,
    pub removed: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EmailUpdate {
    Seen(bool),
    Flagged(bool),
    /// The full set of mailboxes the message is in afterwards.
    Mailboxes(Vec<String>),
    /// Changes only these, and leaves it in any others.
    Move { add: Vec<String>, remove: Vec<String> },
    /// Says whether it is spam, from which the server learns, and moves it to these mailboxes.
    Spam { spam: bool, to: Vec<String> },
}

#[derive(Debug, Clone, PartialEq)]
pub enum Outcome {
    Done,
    /// Done, and the message has this id from now on.
    Moved(String),
    /// The server refused for good; trying again will not help.
    Rejected(String),
    /// Try again at the next sync.
    Later,
}

pub trait Backend: Send + Sync {
    fn mailboxes(&self, account: &str) -> Result<Vec<Mailbox>>;
    fn create_mailbox(&self, account: &str, name: &str, role: Role) -> Result<String>;
    /// Messages received at or before `until`, newest first.
    fn page(&self, account: &str, mailbox: &str, until: Option<i64>, limit: usize) -> Result<Page>;
    /// Everything that changed since `cursor`, or `Error::CursorExpired`. Servers that do not
    /// remember what they deleted need the messages that are `known` here.
    fn changes(&self, account: &str, cursor: &str, known: &[Known], loaded_to: Option<i64>) -> Result<Change>;
    /// Every message of a conversation, including replies in other mailboxes. The ones that are
    /// `known` here help servers that cannot search for them.
    fn conversation(&self, account: &str, thread: &str, known: &[String]) -> Result<Vec<(Email, Body)>>;
    /// The content of a file that came with this message.
    fn attachment(&self, account: &str, email: &str, attachment: &Attachment) -> Result<Vec<u8>>;
    /// Messages that no longer exist are left out.
    fn emails(&self, account: &str, ids: &[String]) -> Result<Vec<Email>>;
    /// The newest messages, `limit` at most, that have what is searched for, and
    /// with `attached` also an attachment. Those that are only in the mailboxes to `skip` are left out.
    /// It can stop early once `wanted` says no.
    fn search(&self, account: &str, query: &Query, attached: bool, skip: &[String], limit: usize, wanted: &dyn Fn() -> bool) -> Result<Vec<Email>>;
    /// Which of these messages are in places where [`Backend::changes`] does not look, so what is stored of
    /// them can be out of date.
    fn unwatched(&self, _account: &str, _ids: &[String]) -> Result<Vec<String>> {
        Ok(Vec::new())
    }
    /// The newest messages in the `sent` mailbox, `limit` at most. Mail from the people they went to is
    /// never sorted out of the inbox. A backend that cannot tell leaves this as it is.
    fn written(&self, _account: &str, _sent: &str, _limit: u32) -> Result<Vec<Written>> {
        Ok(Vec::new())
    }
    /// Applies updates in order and returns one outcome for each.
    fn update(&self, account: &str, updates: &[(String, EmailUpdate)]) -> Result<Vec<Outcome>>;
    /// Empty when the account cannot send.
    fn identities(&self, account: &str) -> Result<Vec<Identity>>;
    /// Sends a message by way of the `drafts` mailbox and keeps it in `sent`. With `retry`, an
    /// earlier attempt ended without an answer, so look for the message before sending it again.
    fn send(&self, account: &str, mail: &Outgoing, drafts: &str, sent: &str, retry: bool) -> Result<Outcome>;
    /// The ids of everything in the `drafts` mailbox, newest first.
    fn draft_ids(&self, account: &str, drafts: &str) -> Result<Vec<String>>;
    /// Those that no longer exist are left out.
    fn read_drafts(&self, account: &str, ids: &[String]) -> Result<Vec<StoredDraft>>;
    /// Keeps a message, which need not be complete, in the `drafts` mailbox. Returns its id there.
    fn store_draft(&self, account: &str, mail: &Outgoing, drafts: &str) -> Result<String>;
    /// Deletes drafts for good. Those that no longer exist do not matter.
    fn remove_drafts(&self, account: &str, ids: &[String]) -> Result<()>;
}

/// A mail server the user is signed in to.
pub trait Server: Backend {
    fn accounts(&self) -> &[RemoteAccount];
    /// Finds out whether this login can also send, when another server does that.
    fn check_sending(&self) -> Result<()>;
    /// Opens a connection on which the server reports changes in any account of this login.
    fn listen(&self) -> Result<Box<dyn Listen>>;
}

/// An open connection to the server that tells when something changed.
pub trait Listen: Send {
    /// Waits for the next change, however long that takes. Any error ends the connection.
    fn next(&mut self) -> Result<()>;
}
