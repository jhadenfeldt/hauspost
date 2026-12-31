//! The mail engine shared by the Mac and Android apps.
//!
//! The apps read from local storage through [`Engine`], so every screen works offline.
//! [`Engine::sync`] talks to the server and is meant to run on a background thread.

mod backend;
mod category;
mod drafts;
mod engine;
mod imap;
mod invitation;
mod jmap;
pub mod oauth;
pub mod log;
pub mod priority;
pub mod profile;
mod rich;
mod store;
mod text;
mod unsubscribe;

pub use backend::{Attachment, Backend, Body, Category, Change, Email, EmailUpdate, Envelope, Folder, Identity, Known, Listen, Mailbox, Outcome, Outgoing, OutgoingFile, Page, RemoteAccount, Role, Server, StoredDraft, Written};
pub use engine::{Engine, Invitation, OwnFolder, Undo, file_name};
pub use imap::{ImapBackend, find_server, with_login};
pub use invitation::{Answer, Event, Person, Purpose};
pub use jmap::{Credentials, JmapBackend, discover};
pub use rich::{Span, Style};
pub use store::{Account, Draft, DraftFile, DraftState, Found, InboxRow, Message, NewMail, Notice, Section, Sender, Snoozed, Sorting};
pub use text::{Address, Query, parse_addresses};
pub use unsubscribe::Unsubscribe;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("no mail server was found for {0}")]
    ServerNotFound(String),
    #[error("the user name or password was not accepted")]
    AuthFailed,
    /// The user said no on the page of the provider, or only allowed a part.
    #[error("access to the mail was not allowed")]
    NotAllowed,
    #[error("this server would send your password without encryption: {0}")]
    Insecure(String),
    /// Worth trying again later: no connection, server busy, and so on.
    #[error("the server could not be reached: {0}")]
    Offline(String),
    #[error("the server sent an unexpected answer: {0}")]
    Protocol(String),
    /// The server can no longer say what changed since our last sync.
    #[error("the sync position is too old")]
    CursorExpired,
    #[error("storage: {0}")]
    Storage(#[from] rusqlite::Error),
    #[error("not an email address: {0}")]
    BadAddress(String),
    #[error("the message has no recipient")]
    NoRecipient,
    /// The files of one message together.
    #[error("more than {0} bytes")]
    TooLarge(u64),
    #[error("unknown account {0}")]
    UnknownAccount(i64),
}

pub type Result<T> = std::result::Result<T, Error>;
